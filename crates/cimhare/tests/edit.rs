// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Edits of published models survive writing and reading. Skipped if not fetched.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare::io::{Input, NewModel, ReadOptions, WriteOptions, add_model, read, write_instance};
use cimhare::meta::*;
use cimhare::names;
use cimhare::store::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// What can be compared between two datasets, sorted.
fn facts(ds: &Dataset) -> Vec<String> {
    let mut facts = vec![];
    for o in ds.objects() {
        let iri = o.iri();
        for f in o.fragments() {
            let at = f.instance().id();
            facts.push(format!("{iri} {at:?} {}", f.class_iri()));
            facts.extend(f.attributes().map(|(a, v)| match v {
                Value::Literal(l) => format!("{iri} {at:?} {a:?} {l:?}"),
                v => format!("{iri} {at:?} {a:?} {v:?}"),
            }));
            let iri_of = |o| ds.object_by_id(o).iri();
            let links = f.references();
            facts.extend(links.map(|(e, o)| format!("{iri} {at:?} {e:?} {}", iri_of(o))));
        }
        let by = o.referrers();
        facts.extend(by.map(|(e, o)| format!("{iri} by {e:?} {}", o.iri())));
    }
    facts.extend(ds.unresolved().map(|o| format!("{} unresolved", o.iri())));
    facts.sort_unstable();
    facts
}

/// Saves an edited dataset in the binary format and reads it back: same objects, same files, same
/// headers to renew, and deleted objects stay deleted.
#[cfg(feature = "arrow")]
fn binary_after_edits(ds: &Dataset, deleted: &str) {
    use cimhare::io::plan;
    let start = Instant::now();
    let mut data = vec![];
    ds.write_binary(&mut data).unwrap();
    println!("binary: {} bytes in {:?}", data.len(), start.elapsed());
    let start = Instant::now();
    let set = Arc::clone(ds.profile_set());
    let back = Dataset::read_binary(set, &data).unwrap();
    println!("binary read: {:?}", start.elapsed());
    assert!(facts(&back) == facts(ds));
    assert!(ds.object(deleted).is_none() && back.object(deleted).is_none());
    for (a, b) in ds.instances().zip(back.instances()) {
        let write = |d: &Dataset, i| {
            let mut out = vec![];
            write_instance(d, i, &mut out, &WriteOptions::default()).unwrap();
            out
        };
        assert!(
            write(ds, a.id()) == write(&back, b.id()),
            "{}",
            a.info().name
        );
    }
    let renewed = |d: &Dataset| {
        let report = plan(d, &WriteOptions::default()).unwrap();
        report
            .files
            .iter()
            .map(|f| f.new_header)
            .collect::<Vec<_>>()
    };
    assert_eq!(renewed(ds), renewed(&back));
    assert!(renewed(ds).contains(&true));
}

fn check(profiles: &str, model: &str) {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let model = root.join(model);
    if !model.exists() {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return;
    }
    let mut registry = Registry::new();
    let rdfs = root.join("profiles").join(profiles);
    let (set, _) = registry.load("set", &[Source::dir(rdfs)]).unwrap();
    let options = ReadOptions::default();
    let mut ds = read(&registry, &[Input::path(model)], &options)
        .unwrap()
        .dataset;
    let class = |n: &str| names::class(&set, n).unwrap().id();
    let end = |n: &str| match names::property(
        set.class(class(n.split('.').next().unwrap())),
        n.split('.').nth(1).unwrap(),
    ) {
        Ok(PropertyId::End(e)) => e,
        x => panic!("{n}: {x:?}"),
    };
    let before = facts(&ds);
    let lines: Vec<_> = ds
        .objects_of(class("ACLineSegment"))
        .map(|o| o.id())
        .collect();
    let time = |what: &str, start: Instant| println!("{what}: {:?}", start.elapsed());

    let start = Instant::now();
    let d = ds.deletion(&lines, DeleteMode::Cascade);
    time("dry run", start);
    println!(
        "{} lines: {} objects, {} links",
        lines.len(),
        d.objects.len(),
        d.unlinked.len()
    );
    assert!(d.objects.len() >= 3 * lines.len() && d.needed_by.is_empty());
    let refused = ds.deletion(&lines, DeleteMode::Refuse);
    assert!(refused.needed_by.len() >= 2 * lines.len());

    // undone
    let start = Instant::now();
    let mut t = ds.edit();
    t.delete(&lines, DeleteMode::Cascade);
    t.dataset();
    time("delete", start);
    let start = Instant::now();
    drop(t);
    time("undo", start);
    assert!(facts(&ds) == before);

    // every other line goes, and a new one comes
    let some: Vec<_> = lines.iter().copied().step_by(2).collect();
    let deleted = ds.object_by_id(some[0]).iri();
    let kept = lines[1];
    let of_line = ds.object_by_id(kept);
    let file = of_line.fragments().next().unwrap().instance().id();
    let nodes = end("Terminal.TopologicalNode");
    let pins = end("ConductingEquipment.Terminals");
    let node = ds.objects_of(class("TopologicalNode")).next().unwrap().id();
    let tp = ds
        .instances()
        .find(|i| i.profiles().any(|p| p.keyword() == Some("TP")))
        .unwrap()
        .id();
    let mut t = ds.edit();
    t.delete(&some, DeleteMode::Cascade);
    let line = t.create_in(file, class("ACLineSegment"), None).unwrap();
    for _ in 0..2 {
        let terminal = t.create_in(file, class("Terminal"), None).unwrap();
        t.link(line, pins, terminal).unwrap();
        t.link_in(tp, terminal, nodes, node).unwrap();
    }
    let start = Instant::now();
    t.commit().unwrap();
    time("commit", start);
    let iri = ds.object_by_id(line).iri();
    assert_eq!(ds.object_by_id(line).targets(pins).count(), 2);

    let mut files = vec![];
    for i in ds.instances() {
        let mut data = vec![];
        write_instance(&ds, i.id(), &mut data, &WriteOptions::default()).unwrap();
        let name = format!("{:03}.xml", i.id().index());
        files.push(Input::Bytes { name, data });
    }
    let again = read(&registry, &files, &options).unwrap();
    assert!(again.dataset.object(&iri).is_some());
    let (a, b) = (facts(&ds), facts(&again.dataset));
    if a != b {
        let other = |x: &[String], y: &[String]| {
            let y: std::collections::HashSet<_> = y.iter().cloned().collect();
            let only = x.iter().filter(|f| !y.contains(*f)).take(5);
            only.cloned().collect::<Vec<_>>()
        };
        panic!(
            "only before {:#?}, only after {:#?}",
            other(&a, &b),
            other(&b, &a)
        );
    }

    #[cfg(feature = "arrow")]
    binary_after_edits(&ds, &deleted);
    let _ = deleted;

    // one by one
    let start = Instant::now();
    let left: Vec<_> = ds
        .objects_of(class("ACLineSegment"))
        .map(|o| o.id())
        .take(200)
        .collect();
    for l in &left {
        let mut t = ds.edit();
        t.delete(&[*l], DeleteMode::Cascade);
        t.commit().unwrap();
    }
    println!("{} single deletions: {:?}", left.len(), start.elapsed());
    let before = facts(&ds);
    let mut ds = Loader::extend(ds).finish().0;
    assert!(before == facts(&ds));

    // recorded: all lines with their cascade, undone and redone through the journal
    let all: Vec<_> = ds
        .objects_of(class("ACLineSegment"))
        .map(|o| o.id())
        .collect();
    let cp = ds.checkpoint(None);
    let start = Instant::now();
    let mut t = ds.edit();
    t.delete(&all, DeleteMode::Cascade);
    t.commit().unwrap();
    time("delete and commit, recorded", start);
    let after = facts(&ds);
    let start = Instant::now();
    assert!(ds.undo().unwrap().is_some());
    time("undo of the commit", start);
    assert!(facts(&ds) == before);
    let start = Instant::now();
    assert!(ds.redo().unwrap().is_some());
    time("redo", start);
    assert!(facts(&ds) == after);
    assert!(ds.undo().unwrap().is_some());
    ds.release(cp);
    assert!(facts(&ds) == before);
    // the same without a checkpoint, on lists built afresh as above
    let mut ds = Loader::extend(ds).finish().0;
    let start = Instant::now();
    let mut t = ds.edit();
    t.delete(&all, DeleteMode::Cascade);
    t.commit().unwrap();
    time("delete and commit, not recorded", start);
    assert!(facts(&ds) == after);
}

#[test]
fn micro_grid_2_4_15() {
    check(
        "cgmes-2.4.15/CGMES/Original/RDFS",
        "conformity/2.4.15/casv2/MicroGrid/Type4_T4/CGMES_v2.4.15_MicroGridTestConfiguration_T4_Assembled_NB_Complete_v2.zip",
    );
}
#[test]
#[ignore = "large"]
fn real_grid_2_4_15() {
    check(
        "cgmes-2.4.15/CGMES/Original/RDFS",
        "conformity/2.4.15/casv2/RealGrid/CGMES_v2.4.15_RealGridTestConfiguration_v2.zip",
    );
}

/// An SSH file made without its EQ, then read with it.
#[test]
fn ssh_without_eq() {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let dir = root.join("conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/MicroGrid/MicroGid-BaseCase/MicroGrid-BE-MAS");
    if !dir.exists() {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return;
    }
    let (eq, ssh) = (
        dir.join("20210325T1530Z_1D_BE_EQ_001.xml"),
        dir.join("20210325T1530Z_1D_BE_SSH_001.xml"),
    );
    let mut registry = Registry::new();
    let rdfs = root.join("profiles/cgmes-3.0/CGMES/RDFS");
    let (set, _) = registry.load("set", &[Source::dir(rdfs)]).unwrap();
    let options = ReadOptions::default();
    let class = |n: &str| names::class(&set, n).unwrap().id();
    let attr = |c: &str, n: &str| match names::property(set.class(class(c)), n) {
        Ok(PropertyId::Attribute(a)) => a,
        x => panic!("{n}: {x:?}"),
    };
    let (p, q) = (attr("EnergyConsumer", "p"), attr("EnergyConsumer", "q"));

    // what the published SSH says about loads
    let published = read(&registry, &[Input::path(&ssh)], &options)
        .unwrap()
        .dataset;
    let mut loads = vec![];
    for o in published.objects_of(class("EnergyConsumer")) {
        let value = |a| match o.get(a) {
            Some(Value::Float(x)) => x,
            x => panic!("{x:?}"),
        };
        loads.push((o.iri(), o.class().unwrap().id(), value(p), value(q)));
    }
    assert!(loads.len() > 2);
    let header = cimhare::io::Header::of(published.instances().next().unwrap()).unwrap();
    let eq_model = header.dependent_on.iter().map(|s| s.to_string()).collect();

    // made again from nothing
    let mut ds = Loader::new(Arc::clone(&set)).finish().0;
    let mut t = ds.edit();
    let ssh_profiles = set.profiles_by_keyword("SSH").map(|p| p.id()).collect();
    let model = NewModel {
        name: "SSH.xml".into(),
        profiles: ssh_profiles,
        scenario_time: header.scenario_time.map(str::to_owned),
        dependent_on: eq_model,
        ..NewModel::default()
    };
    let file = add_model(&mut t, &model).unwrap();
    for (iri, class, x, y) in &loads {
        let o = t.describe_in(file, iri, *class).unwrap();
        assert_eq!(t.describe_in(file, iri, *class).unwrap(), o);
        t.set(o, p, Value::Float(*x)).unwrap();
        t.set(o, q, Value::Float(*y)).unwrap();
        // EQ is not here
        let name = attr("EnergyConsumer", "name");
        assert!(matches!(
            t.set(o, name, Value::Text("x")),
            Err(EditError::NotDefined(_) | EditError::ChooseInstance { .. })
        ));
    }
    let machine = class("SynchronousMachine");
    assert!(matches!(
        t.describe_in(file, &loads[0].0, machine),
        Err(EditError::WrongClass { .. })
    ));
    let sv = set.profiles_by_keyword("SV").map(|p| p.id()).collect();
    let other = NewModel {
        profiles: sv,
        ..NewModel::default()
    };
    let sv = add_model(&mut t, &other).unwrap();
    assert!(matches!(
        t.describe_in(sv, "_x", class("EnergyConsumer")),
        Err(EditError::NotInProfile { .. })
    ));
    t.commit().unwrap();
    assert_eq!(ds.undefined().count(), loads.len());

    let mut data = vec![];
    write_instance(&ds, file, &mut data, &WriteOptions::default()).unwrap();
    let text = String::from_utf8(data.clone()).unwrap();
    assert!(text.contains("rdf:about=\"#_") && !text.contains("rdf:ID"));
    assert!(text.contains("SteadyStateHypothesis") && text.contains("Model.DependentOn"));
    let new = Input::Bytes {
        name: "new.xml".into(),
        data,
    };
    let both = read(&registry, &[Input::path(&eq), new], &options).unwrap();
    assert!(both.problems.is_empty(), "{:?}", both.problems);
    let ds = both.dataset;
    for (iri, _, x, y) in &loads {
        let o = ds.object(iri).unwrap();
        assert!(o.is_defined());
        assert_eq!(
            (o.get(p), o.get(q)),
            (Some(Value::Float(*x)), Some(Value::Float(*y)))
        );
    }
}

/// Write only SSH, or only SV, of an edited model; the headers follow.
#[test]
fn write_by_profile() {
    use cimhare::io::{Check, Header, Headers, plan, write_dir};
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let base = root.join("conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/MicroGrid/MicroGid-BaseCase");
    let be = base.join("MicroGrid-BE-MAS");
    if !be.exists() {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return;
    }
    let mut registry = Registry::new();
    let rdfs = root.join("profiles/cgmes-3.0/CGMES/RDFS");
    let (set, _) = registry.load("set", &[Source::dir(rdfs)]).unwrap();
    let files: Vec<_> = std::fs::read_dir(&be)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| !p.to_string_lossy().contains("_DY_"))
        .chain([base.join("MicroGrid-BD-MAS/20171002T0930Z_ENTSO-E_EQ_BD_2.xml")])
        .collect();
    let inputs: Vec<_> = files.iter().map(Input::path).collect();
    let mut ds = read(&registry, &inputs, &ReadOptions::default())
        .unwrap()
        .dataset;
    let keyword = |ds: &Dataset, k: &str| {
        let has = |i: &Instance<'_>| i.profiles().any(|p| p.keyword() == Some(k));
        ds.instances().find(has).unwrap().id()
    };
    // here TP depends on SSH, and SV on TP
    let (ssh, tp, sv) = (keyword(&ds, "SSH"), keyword(&ds, "TP"), keyword(&ds, "SV"));
    let header = |ds: &Dataset, i| {
        let h = Header::of(ds.instance(i)).unwrap();
        (
            h.id.to_owned(),
            h.version.map(str::to_owned),
            h.created.map(str::to_owned),
            h.dependent_on
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
            h.supersedes
                .iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
        )
    };
    let old_ssh = header(&ds, ssh);
    let old_sv = header(&ds, sv);
    assert!(ds.instances().all(|i| !i.is_changed()));

    // an SSH value changes
    let class = |n: &str| names::class(&set, n).unwrap().id();
    let p = match names::property(set.class(class("EnergyConsumer")), "p") {
        Ok(PropertyId::Attribute(a)) => a,
        x => panic!("{x:?}"),
    };
    let load = ds.objects_of(class("EnergyConsumer")).next().unwrap().id();
    let mut t = ds.edit();
    t.set_in(ssh, load, p, Value::Float(123.0)).unwrap();
    t.commit().unwrap();
    assert!(ds.instance(ssh).is_changed() && !ds.instance(sv).is_changed());

    let ssh_only = WriteOptions {
        profiles: Some(set.profiles_by_keyword("SSH").map(|p| p.id()).collect()),
        check: Check::Fail,
        ..WriteOptions::default()
    };
    let planned = plan(&ds, &ssh_only).unwrap();
    let dir = std::env::temp_dir().join(format!("cimhare-by-profile-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let report = write_dir(&mut ds, dir.join("ssh"), &ssh_only).unwrap();
    assert_eq!(report.files.len(), 1);
    assert_eq!(planned.stale, report.stale);
    assert!(
        report.missing.is_empty() && report.not_loaded.is_empty(),
        "{report:?}"
    );
    // TP depends on SSH, and still names its old id
    assert_eq!(report.stale, [tp]);
    let new_ssh = header(&ds, ssh);
    assert_ne!(new_ssh.0, old_ssh.0);
    assert!(new_ssh.0.starts_with("urn:uuid:"));
    assert_eq!(new_ssh.4, std::slice::from_ref(&old_ssh.0));
    assert_eq!(new_ssh.3, old_ssh.3);
    assert_ne!(new_ssh.2, old_ssh.2);
    assert_eq!(old_ssh.1.as_deref(), Some("001"));
    assert_eq!(new_ssh.1.as_deref(), Some("002"));
    assert!(!ds.instance(ssh).is_changed());
    // writing again keeps it
    let again = write_dir(&mut ds, dir.join("again"), &ssh_only).unwrap();
    assert_eq!(again.files[0].id.as_deref(), Some(new_ssh.0.as_str()));
    assert!(!again.files[0].new_header);

    // SV alone, with a new header though unchanged
    let sv_only = WriteOptions {
        profiles: Some(set.profiles_by_keyword("SV").map(|p| p.id()).collect()),
        headers: Headers::New,
        check: Check::Fail,
        ..WriteOptions::default()
    };
    let report = write_dir(&mut ds, dir.join("sv"), &sv_only).unwrap();
    assert!(report.missing.is_empty(), "{report:?}");
    assert_eq!(report.stale, [tp]); // still, from the SSH write
    let new_sv = header(&ds, sv);
    assert_eq!(new_sv.4, std::slice::from_ref(&old_sv.0));
    assert_eq!(new_sv.3, old_sv.3);

    // SSH, TP and SV together: TP names the new SSH, and SV the new TP
    let both = WriteOptions {
        profiles: Some(
            ["SSH", "TP", "SV"]
                .iter()
                .flat_map(|k| set.profiles_by_keyword(k))
                .map(|p| p.id())
                .collect(),
        ),
        headers: Headers::New,
        check: Check::Fail,
        ..WriteOptions::default()
    };
    let report = write_dir(&mut ds, dir.join("both"), &both).unwrap();
    let id = |i| {
        report
            .files
            .iter()
            .find(|f| f.instance == i)
            .unwrap()
            .id
            .clone()
            .unwrap()
    };
    let ssh_id = id(ssh);
    assert!(header(&ds, tp).3.contains(&ssh_id));
    assert!(header(&ds, sv).3.contains(&id(tp)));
    assert!(report.stale.is_empty());

    // the written files read with the others; the journal can take the headers back
    let mut inputs: Vec<_> = files
        .iter()
        .filter(|p| {
            let p = p.to_string_lossy();
            !["_SSH_", "_TP_", "_SV_"].iter().any(|k| p.contains(k))
        })
        .map(Input::path)
        .collect();
    inputs.push(Input::path(dir.join("both")));
    let back = read(&registry, &inputs, &ReadOptions::default()).unwrap();
    assert!(back.problems.is_empty(), "{:?}", back.problems);
    assert_eq!(back.dataset.instances().count(), ds.instances().count());
    let cp = ds.checkpoint(None);
    let mut t = ds.edit();
    t.set_in(ssh, load, p, Value::Float(5.0)).unwrap();
    t.commit().unwrap();
    write_dir(&mut ds, dir.join("undone"), &ssh_only).unwrap();
    let written = header(&ds, ssh).0;
    ds.undo().unwrap();
    assert_eq!(header(&ds, ssh).0, ssh_id);
    assert!(ds.instance(ssh).is_changed());
    ds.redo().unwrap();
    assert_eq!(header(&ds, ssh).0, written);
    ds.release(cp);

    // without the boundary set, what EQ refers to in it cannot be checked, and is not reported
    let no_bd: Vec<_> = files[..files.len() - 1].iter().map(Input::path).collect();
    let alone = read(&registry, &no_bd, &ReadOptions::default())
        .unwrap()
        .dataset;
    let eq_only = WriteOptions {
        profiles: Some(set.profiles_by_keyword("EQ").map(|p| p.id()).collect()),
        check: Check::Fail,
        ..WriteOptions::default()
    };
    let report = plan(&alone, &eq_only).unwrap();
    assert!(
        report.missing.is_empty() && report.not_loaded.len() == 1,
        "{report:?}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The mRID goes to the file that defines the object, although SSH must have one too and is first.
#[test]
fn mrid_where_defined() {
    use cimhare::binding::{Change, Model};
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let rdfs = root.join("profiles/cgmes-3.0/CGMES/RDFS");
    if !rdfs.exists() {
        eprintln!("SKIPPED: {} not found, run ENTSOE/fetch", rdfs.display());
        return;
    }
    let (set, _) = Registry::new().load("set", &[Source::dir(rdfs)]).unwrap();
    let class = names::class(&set, "EnergyConsumer").unwrap();
    let Ok(PropertyId::Attribute(attribute)) = names::property(class, "mRID") else {
        panic!("mRID")
    };
    let empty = Input::Bytes {
        name: "empty.xml".into(),
        data: br#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/>"#.to_vec(),
    };
    let model = Model::read(&[Arc::clone(&set)], &[empty], &ReadOptions::default()).unwrap();
    let file = |k: &str| {
        let profiles = set.profiles_by_keyword(k).map(|p| p.id()).collect();
        let new = NewModel {
            profiles,
            ..NewModel::default()
        };
        model.add_model(&new).unwrap()
    };
    let (ssh, eq) = (file("SSH"), file("EQ"));
    let class = class.id();
    let object = model.reserve(None).unwrap();
    let describe = Change::Describe {
        object,
        class,
        instance: ssh,
    };
    let create = Change::Create {
        object,
        class,
        instance: Some(eq),
    };
    let mrid = Change::Mrid { object, attribute };
    model.apply(&[create, describe, mrid]).unwrap();
    model
        .with(|ds, _| {
            for f in ds.object_by_id(object).fragments() {
                let has = f.attributes().any(|(a, _)| a == attribute);
                assert_eq!(has, f.instance().id() == eq);
            }
        })
        .unwrap();

    // created in SSH, which does not define the class: no file defines it, and SSH still needs the mRID
    let object = model.reserve(None).unwrap();
    let create = Change::Create {
        object,
        class,
        instance: Some(ssh),
    };
    let mrid = Change::Mrid { object, attribute };
    model.apply(&[create, mrid]).unwrap();
    let written = model.with(|ds, _| ds.object_by_id(object).get(attribute).is_some());
    assert!(written.unwrap());
}
