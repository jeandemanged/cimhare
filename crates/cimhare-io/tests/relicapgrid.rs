// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! ReliCapGrid: namespace aliases and DCAT headers. Skipped without test data.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use cimhare_io::*;
use cimhare_meta::{Registry, Source};
use cimhare_store::{Dataset, InstanceId};
use common::Triples;
use common::*;
use std::path::PathBuf;

const CIM: (&str, &str) = ("http://iec.ch/TC57/CIM100#", "https://cim.ucaiug.io/ns#");
const EU: (&str, &str) = (
    "http://iec.ch/TC57/CIM100-European#",
    "https://cim.ucaiug.io/ns/eu#",
);

/// CGMES 3.0 alone, and NC with the CGMES 3.0 classes its files use: RDFS and PROF.
fn registry() -> Option<Registry> {
    let profiles = root().join("profiles");
    let mut r = Registry::new();
    let cgmes = "cgmes-3.0/CGMES/RDFS";
    let nc = [cgmes, "ncp-2.5.0/NCP/RDFS", "ncp-2.5.0/NCP/PROF"];
    for (n, dirs) in [("3.0", &[cgmes][..]), ("nc", &nc[..])] {
        if dirs.iter().any(|d| !profiles.join(d).is_dir()) {
            return None;
        }
        let sources: Vec<_> = dirs.iter().map(|d| Source::dir(profiles.join(d))).collect();
        r.load(n, &sources).unwrap();
    }
    Some(r)
}
fn instance_dir(path: &str) -> Option<(Registry, Vec<PathBuf>)> {
    let dir = root().join("models/relicapgrid/Instance").join(path);
    let (Some(r), Ok(d)) = (registry(), std::fs::read_dir(&dir)) else {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return None;
    };
    let mut files: Vec<_> = d.map(|e| e.unwrap().path()).collect();
    files.retain(|p| p.extension().is_some_and(|e| e == "xml"));
    files.sort();
    Some((r, files))
}
fn write(ds: &Dataset, i: InstanceId, style: Style) -> String {
    let mut out = vec![];
    let o = WriteOptions {
        style,
        ..WriteOptions::default()
    };
    write_instance(ds, i, &mut out, &o).unwrap();
    String::from_utf8(out).unwrap()
}
fn ids(ds: &Dataset) -> Vec<InstanceId> {
    ds.instances().map(|i| i.id()).collect()
}

/// Svedala's grid with the namespaces that its TriG files use reads as the CIM/XML files do, and is
/// written back with them.
#[test]
fn cim_namespace_aliases() {
    let Some((r, files)) = instance_dir("Svedala/Grid/cimxml") else {
        return;
    };
    // CGMES 3.0 files fit both sets
    let o = ReadOptions {
        profile_set: Some("3.0".into()),
        ..ReadOptions::default()
    };
    let plain = read(&r, &files.iter().map(Input::path).collect::<Vec<_>>(), &o).unwrap();
    let swap = |s: &str| s.replace(CIM.0, CIM.1).replace(EU.0, EU.1);
    let renamed: Vec<_> = files
        .iter()
        .map(|p| Input::Bytes {
            name: p.file_name().unwrap().to_string_lossy().into(),
            data: swap(&std::fs::read_to_string(p).unwrap()).into_bytes(),
        })
        .collect();
    let aliased = read(&r, &renamed, &o).unwrap();
    assert_eq!(aliased.dataset.profile_set().name(), "3.0");
    let alias = aliased
        .warnings
        .iter()
        .filter(|w| w.kind == WarningKind::NamespaceAlias);
    // one per file and namespace, counted
    assert!(alias.clone().count() >= files.len());
    assert_eq!(loaded(&plain.dataset), loaded(&aliased.dataset));
    for (a, b) in ids(&plain.dataset).into_iter().zip(ids(&aliased.dataset)) {
        let (pa, pb) = (&plain.dataset, &aliased.dataset);
        assert_eq!(
            swap(&write(pa, a, Style::Source)),
            write(pb, b, Style::Source)
        );
        assert_eq!(
            write(pa, a, Style::Canonical),
            write(pb, b, Style::Canonical)
        );
        assert!(!pb.instance(b).info().aliases.is_empty());
    }
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("cimhare-relicapgrid-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// NC files have `dcat:Dataset` headers: read as typed headers, renewed in their own vocabulary.
#[test]
fn dcat_headers() {
    let Some((r, files)) = instance_dir("Svedala/NetworkCode/cimxml") else {
        return;
    };
    let keep = ["_ER.", "_RA.", "_SIS.", "_SSI."];
    let files = files
        .iter()
        .filter(|p| keep.iter().any(|k| p.to_string_lossy().contains(k)));
    let inputs: Vec<_> = files.map(Input::path).collect();
    assert_eq!(inputs.len(), keep.len());
    // the headers name the NC profiles, which only the "nc" set has
    let nc = ReadOptions::default();
    let mut l = read(&r, &inputs, &nc).unwrap();
    assert_eq!(l.dataset.profile_set().name(), "nc");
    assert!(
        l.warnings
            .iter()
            .all(|w| w.kind != WarningKind::UnknownProfile),
        "{:#?}",
        l.warnings
    );
    for i in l.dataset.instances() {
        let h = Header::of(i).unwrap();
        let name = &i.info().name;
        assert!(h.id.starts_with("urn:uuid:"), "{name}");
        assert!(!h.profiles.is_empty(), "{name}");
        assert!(h.profiles.iter().all(|p| !p.ends_with('#')), "{name}");
        assert!(
            h.version.is_some() && h.scenario_time.is_some(),
            "{name}: {h:#?}"
        );
    }
    let first = ids(&l.dataset)[0];
    let old = l.dataset.instance(first).info().model.clone().unwrap();
    assert!(write(&l.dataset, first, Style::Source).contains("<dcat:Dataset rdf:about="));
    let mut t = l.dataset.edit();
    set_header_field(&mut t, first, HeaderField::Description, &["changed"]).unwrap();
    t.commit().unwrap();
    let dir = temp("dcat");
    let only = WriteOptions {
        instances: Some(vec![first]),
        ..WriteOptions::default()
    };
    let report = write_dir(&mut l.dataset, &dir, &only).unwrap();
    let w = &report.files[0];
    let new = w.id.clone().unwrap();
    assert!(w.new_header && new != old && w.supersedes.as_deref() == Some(&*old));
    let text = std::fs::read_to_string(dir.join(&w.name)).unwrap();
    let uuid = new.strip_prefix("urn:uuid:").unwrap();
    for part in [
        format!("<dcat:Dataset rdf:about=\"{new}\">"),
        format!("<dcterms:replaces rdf:resource=\"{old}\"/>"),
        format!("<dcterms:identifier>{uuid}</dcterms:identifier>"),
        "<dcterms:description>changed</dcterms:description>".into(),
    ] {
        assert!(
            text.contains(&part),
            "{part} not in\n{}",
            &text[..2000.min(text.len())]
        );
    }
    assert!(!text.contains("md:"), "{}", &text[..2000.min(text.len())]);
    // read back: the same typed header
    let again = read(&r, &[Input::path(dir.join(&w.name))], &nc).unwrap();
    let h = Header::of(again.dataset.instances().next().unwrap()).unwrap();
    assert_eq!(h.id, new);
    assert_eq!(h.supersedes, [old.as_str()]);
    assert_eq!(h.description, Some("changed"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Files of one format in a directory.
fn files(dir: &std::path::Path, extension: &str) -> Vec<PathBuf> {
    let Ok(d) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut all: Vec<_> = d.map(|e| e.unwrap().path()).collect();
    all.retain(|p| p.extension().is_some_and(|e| e == extension));
    all.sort();
    all
}
/// The datasets of ReliCapGrid that are published in both formats: directory, profile set.
fn published() -> Vec<(PathBuf, Option<&'static str>)> {
    let root = root().join("models/relicapgrid/Instance");
    let Ok(d) = std::fs::read_dir(&root) else {
        return vec![];
    };
    let mut areas: Vec<_> = d
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    areas.sort();
    let mut out = vec![];
    for a in areas {
        // grid files fit both sets; some NC files name versions that NC 2.5 does not have (see nc_files)
        for (kind, set) in [("Grid", Some("3.0")), ("NetworkCode", Some("nc"))] {
            let d = a.join(kind);
            if d.join("cimxml").is_dir() && d.join("trig").is_dir() {
                out.push((d, set));
            }
        }
    }
    out
}
/// Reads the files together, leaving out those that are not valid in their format, which are listed
/// in `broken`.
fn read_all(
    r: &Registry,
    files: &[PathBuf],
    set: Option<&str>,
    broken: &mut Vec<String>,
) -> Option<Loaded> {
    let o = ReadOptions {
        profile_set: set.map(str::to_owned),
        ..ReadOptions::default()
    };
    let mut inputs = vec![];
    for f in files {
        match read(r, &[Input::path(f)], &o) {
            Err(e @ ReadError::Syntax { .. }) => broken.push(e.to_string()),
            _ => inputs.push(Input::path(f)),
        }
    }
    (!inputs.is_empty()).then(|| read(r, &inputs, &o).unwrap_or_else(|e| panic!("{e}")))
}
/// Triples of an instance without those of its header, which the vocabularies write differently.
fn objects(ds: &Dataset, all: &[Triples], i: InstanceId) -> Triples {
    let mut t = all[i.index()].clone();
    if let Some(m) = &ds.instance(i).info().model {
        let m = m.strip_prefix("urn:uuid:").unwrap_or(m).to_owned();
        t.retain(|(s, _, _), _| *s != m && !s.starts_with(&format!("{m} ")));
    }
    // an IRI value that names an object, in either spelling, as a plain parser sees it
    t.into_iter()
        .map(|((s, p, o), n)| {
            let id = o.strip_prefix("#_").or_else(|| o.strip_prefix("urn:uuid:"));
            ((s, p, id.map_or(o.clone(), |id| format!("<{id}"))), n)
        })
        .fold(Triples::new(), |mut all, (k, n)| {
            *all.entry(k).or_default() += n;
            all
        })
}
fn header_fields(h: &Header<'_>) -> Vec<String> {
    let sorted = |v: &[&str]| {
        let mut v = v.to_vec();
        v.sort_unstable();
        v.join(" ")
    };
    vec![
        h.id.into(),
        sorted(&h.profiles),
        sorted(&h.dependent_on),
        sorted(&h.supersedes),
        format!("{:?}", h.created),
        format!("{:?}", h.scenario_time),
        format!("{:?}", h.version),
        format!("{:?}", h.description),
        format!("{:?}", h.modeling_authority_set),
    ]
}

/// Each model published as CIM/XML and as TriG gives the same dataset.
#[test]
fn cimxml_and_trig_give_the_same_dataset() {
    let Some(r) = registry() else {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return;
    };
    let (mut compared, mut alone, mut header_differences) = (0, 0, vec![]);
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    let (mut broken, mut identical) = (vec![], 0);
    for (dir, set) in published() {
        let xml = read_all(&r, &files(&dir.join("cimxml"), "xml"), set, &mut broken);
        let trig = read_all(&r, &files(&dir.join("trig"), "trig"), set, &mut broken);
        let (Some(xml), Some(trig)) = (xml, trig) else {
            continue;
        };
        let (tx, tt) = (loaded(&xml.dataset), loaded(&trig.dataset));
        for i in xml.dataset.instances() {
            let Some(m) = &i.info().model else {
                alone += 1;
                continue;
            };
            let Some(j) = trig
                .dataset
                .instances()
                .find(|j| j.info().model.as_ref() == Some(m))
            else {
                alone += 1;
                continue;
            };
            let name = format!("{}: {}", dir.display(), i.info().name);
            let (want, got) = (
                objects(&xml.dataset, &tx, i.id()),
                objects(&trig.dataset, &tt, j.id()),
            );
            for (k, n) in &want {
                if got.get(k) != Some(n) {
                    *kinds
                        .entry(format!("only in CIM/XML: {}", k.1))
                        .or_insert(0) += 1;
                }
            }
            for (k, n) in &got {
                if want.get(k) != Some(n) {
                    *kinds.entry(format!("only in TriG: {}", k.1)).or_insert(0) += 1;
                }
            }
            // a plain RDF parser finds the same differences in the files
            let set = xml.dataset.profile_set();
            let mut trig_text = std::fs::read_to_string(&j.info().name).unwrap();
            if set.name() == "3.0" {
                trig_text = trig_text.replace(EU.1, EU.0).replace(CIM.1, CIM.0);
            }
            let model = |t: Triples| {
                let m = m.strip_prefix("urn:uuid:").unwrap_or(m).to_owned();
                let mut t = t;
                t.retain(|(s, _, _), _| *s != m && !s.starts_with(&format!("{m} ")));
                // cimhare reads `http://…#_x` as `#_x`, with a warning
                t.into_iter()
                    .map(|((s, p, o), n)| {
                        let id = o.strip_prefix('<').and_then(|o| o.split_once("#_"));
                        ((s, p, id.map_or(o.clone(), |(_, id)| format!("<{id}"))), n)
                    })
                    .fold(Triples::new(), |mut all, (k, n)| {
                        *all.entry(k).or_default() += n;
                        all
                    })
            };
            let xml_text = std::fs::read(&i.info().name).unwrap();
            let (ox, ot) = (
                model(expected(set, &xml_text)),
                model(expected_trig(set, trig_text.as_bytes())),
            );
            let diff = |a: &Triples, b: &Triples| {
                let one = a
                    .iter()
                    .filter(|(k, n)| b.get(*k) != Some(*n))
                    .map(|(k, n)| (1, k.clone(), *n));
                let two = b
                    .iter()
                    .filter(|(k, n)| a.get(*k) != Some(*n))
                    .map(|(k, n)| (2, k.clone(), *n));
                one.chain(two).collect::<std::collections::BTreeSet<_>>()
            };
            let (mine, plain) = (diff(&want, &got), diff(&ox, &ot));
            identical += usize::from(mine.is_empty());
            if mine != plain {
                let only_mine: Vec<_> = mine.difference(&plain).take(5).collect();
                let only_plain: Vec<_> = plain.difference(&mine).take(5).collect();
                panic!(
                    "{name}: cimhare finds other differences than a plain parser\n{only_mine:#?}\n{only_plain:#?}"
                );
            }
            let (a, b) = (Header::of(i).unwrap(), Header::of(j).unwrap());
            if header_fields(&a) != header_fields(&b) {
                header_differences.push(format!(
                    "{name}\n  {:?}\n  {:?}",
                    header_fields(&a),
                    header_fields(&b)
                ));
            }
            compared += 1;
        }
        let matched = xml.dataset.instances().filter(|i| {
            let m = &i.info().model;
            m.is_some() && trig.dataset.instances().any(|j| j.info().model == *m)
        });
        alone += trig
            .dataset
            .instances()
            .count()
            .saturating_sub(matched.count());
    }
    println!(
        "{compared} models compared, {identical} with the same objects, {alone} in one format only; broken files {broken:#?}; differences {kinds:#?}; header differences: {header_differences:#?}"
    );
    assert!(compared > 0);
}

/// TriG read and written again keeps its triples, and writing what was written gives the same
/// bytes; a model read from CIM/XML and written as TriG and Turtle reads back the same.
#[test]
fn trig_round_trip() {
    let Some(r) = registry() else {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return;
    };
    let mut done = 0;
    for (dir, set) in published() {
        let mut broken = vec![];
        let mut sources = files(&dir.join("trig"), "trig");
        let Some(l) = read_all(&r, &sources, set, &mut broken) else {
            continue;
        };
        sources.retain(|f| !broken.iter().any(|b| b.starts_with(&*f.to_string_lossy())));
        let o = ReadOptions {
            profile_set: Some(l.dataset.profile_set().name().into()),
            ..ReadOptions::default()
        };
        let want = loaded(&l.dataset);
        for (i, source) in l.dataset.instances().zip(&sources) {
            let p = l.dataset.profile_set();
            let name = &i.info().name;
            let options = |format, style| WriteOptions {
                format,
                style,
                ..WriteOptions::default()
            };
            let text = |ds: &Dataset, i, o: &WriteOptions| {
                let mut out = vec![];
                write_instance(ds, i, &mut out, o).unwrap();
                out
            };
            let plain = text(&l.dataset, i.id(), &options(Format::TriG, Style::Source));
            // floats compare by value only in namespaces of the profile set
            let swap = |b: &[u8]| {
                let t = String::from_utf8_lossy(b);
                match p.name() {
                    "3.0" => t.replace(EU.1, EU.0).replace(CIM.1, CIM.0),
                    _ => t.into_owned(),
                }
            };
            let data = swap(&std::fs::read(source).unwrap());
            let written = swap(&plain);
            // a repaired identifier is written repaired
            let odd = l
                .warnings
                .iter()
                .any(|w| w.location.source == *name && w.kind == WarningKind::OddIdentifier);
            if !odd {
                let want = expected_trig(p, data.as_bytes());
                compare(name, &want, &expected_trig(p, written.as_bytes()));
            }
            for format in [Format::TriG, Format::Turtle, Format::CimXml] {
                for style in [Style::Source, Style::Canonical] {
                    let o2 = options(format, style);
                    let bytes = text(&l.dataset, i.id(), &o2);
                    let ext = format.extensions()[0];
                    let input = Input::Bytes {
                        name: format!("x.{ext}"),
                        data: bytes.clone(),
                    };
                    let again = read(&r, &[input], &o).unwrap_or_else(|e| {
                        panic!(
                            "{name} {format:?} {style:?}: {e}\n{}",
                            String::from_utf8_lossy(&bytes[..bytes.len().min(3000)])
                        )
                    });
                    let j = again.dataset.instances().next().unwrap().id();
                    compare(
                        &format!("{name} {format:?} {style:?}"),
                        &want[i.id().index()],
                        &loaded(&again.dataset)[0],
                    );
                    let second = text(&again.dataset, j, &o2);
                    if second != bytes {
                        let dir = std::env::var("CIMHARE_DUMP").unwrap_or_default();
                        if !dir.is_empty() {
                            std::fs::write(format!("{dir}/first.{ext}"), &bytes).unwrap();
                            std::fs::write(format!("{dir}/second.{ext}"), &second).unwrap();
                        }
                    }
                    assert!(
                        second == bytes,
                        "{name} {format:?} {style:?}: written again differs"
                    );
                }
            }
            done += 1;
        }
    }
    println!("{done} TriG files");
    assert!(done > 0);
}

/// Every NC file of ReliCapGrid, in CIM/XML and TriG, reads alone: the profile set is found from its
/// header, and what remains are the problems of the data.
#[test]
fn nc_files() {
    let Some(r) = registry() else {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return;
    };
    let mut all = vec![];
    let mut stack = vec![root().join("models/relicapgrid/Instance")];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.to_string_lossy().contains("NetworkCode")
                && p.extension().is_some_and(|e| e == "xml" || e == "trig")
            {
                all.push(p);
            }
        }
    }
    all.sort();
    if all.is_empty() {
        return;
    }
    let (mut read_files, mut broken, mut no_profile, mut other_version) = (0, vec![], 0, vec![]);
    let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
    for f in &all {
        let detected = read(&r, &[Input::path(f)], &ReadOptions::default());
        let l = match detected {
            Ok(l) => l,
            Err(e @ ReadError::Syntax { .. }) => {
                broken.push(e.to_string());
                continue;
            }
            // reference data without profiles in its header: only a named set can read it
            Err(ReadError::ProfileSet { profiles, .. }) if profiles.is_empty() => {
                no_profile += 1;
                let nc = ReadOptions {
                    profile_set: Some("nc".into()),
                    ..ReadOptions::default()
                };
                read(&r, &[Input::path(f)], &nc).unwrap_or_else(|e| panic!("{e}"))
            }
            // a version that NC 2.5 does not have: read with the set named, with a warning
            Err(ReadError::ProfileSet { profiles, .. }) => {
                other_version.push(format!("{}: {profiles:?}", f.display()));
                let nc = ReadOptions {
                    profile_set: Some("nc".into()),
                    ..ReadOptions::default()
                };
                read(&r, &[Input::path(f)], &nc).unwrap_or_else(|e| panic!("{e}"))
            }
            Err(e) => panic!("{}: {e}", f.display()),
        };
        assert_eq!(l.dataset.profile_set().name(), "nc", "{}", f.display());
        read_files += 1;
        for w in &l.warnings {
            *kinds.entry(format!("{:?}", w.kind)).or_default() += 1;
        }
    }
    eprintln!("{read_files} NC files read, {no_profile} without profiles, broken: {broken:#?}");
    eprintln!("profiles that NC 2.5 does not have: {other_version:#?}");
    eprintln!("warnings: {kinds:#?}");
    assert!(read_files >= 120, "{read_files}");
    // in CIM/XML, only the Provenance prototype and reference data listing namespaces; the TriG files
    // are older and name the 2.4 versions, which NC 2.5 does not have
    let xml: Vec<_> = other_version
        .iter()
        .filter(|f| f.contains(".xml:"))
        .collect();
    assert_eq!(xml.len(), 2, "{xml:#?}");
    assert!(
        xml.iter()
            .all(|f| f.contains("Provenance") || f.contains("ReferenceData"))
    );
    // the problems of the data, nothing that the profiles should know
    let expected = [
        "UnknownProfile",
        "UnknownClass",
        "UndeclaredProperty",
        "InvalidValue",
        "OddIdentifier",
        "WrongClass",
        "NamespaceAlias",
        "NoHeader",
        "NoIdentifier",
        "WrongEnd",
        // a trigger with two stages
        "TooManyValues",
    ];
    for k in kinds.keys() {
        assert!(expected.contains(&k.as_str()), "{k}");
    }
}
