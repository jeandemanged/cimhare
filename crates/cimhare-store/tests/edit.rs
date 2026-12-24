// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Links, creation and deletion.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_meta::*;
use cimhare_store::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::sync::Arc;

const NS: &str = "http://example.org/cim#";

/// Associations: exchanged end, its multiplicity, inverse end, its multiplicity.
type Ends = [(&'static str, &'static str, &'static str, &'static str)];
const EQ: &Ends = &[
    ("Room.Site", "1", "Site.Rooms", "0..n"),
    ("Machine.Room", "0..1", "Room.Machines", "0..n"),
    ("Pin.Machine", "1", "Machine.Pins", "0..n"),
    ("Machine.Groups", "0..n", "Group.Machines", "0..n"),
    ("Key.Machine", "0..1", "Machine.Key", "0..1"),
];
const SV: &Ends = &[("Flow.Pin", "1", "Pin.Flow", "0..1")];

/// Profiles with classes named like the first part of the ends.
fn rdfs(keyword: &str, concrete: &[&str], extended: &[&str], ends: &Ends, attr: &str) -> Source {
    let mut s = format!(
        r#"<rdf:RDF xml:base="http://example.org/cim"
 xmlns:cims="http://iec.ch/TC57/1999/rdf-schema-extensions-19990926#"
 xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#"
 xmlns:owl="http://www.w3.org/2002/07/owl#" xmlns:dcat="http://www.w3.org/ns/dcat#">
<rdf:Description rdf:about="http://example.org/{keyword}#Ontology"><rdf:type rdf:resource="http://www.w3.org/2002/07/owl#Ontology"/>
<dcat:keyword>{keyword}</dcat:keyword><owl:versionIRI rdf:resource="http://example.org/{keyword}/1"/></rdf:Description>
"#
    );
    let class = "<rdf:type rdf:resource=\"http://www.w3.org/2000/01/rdf-schema#Class\"/>";
    let concrete_mark =
        "<cims:stereotype rdf:resource=\"http://iec.ch/TC57/NonStandard/UML#concrete\"/>";
    let mut add = |name: &str, more: &str| {
        writeln!(
            s,
            "<rdf:Description rdf:about=\"#{name}\">{class}{more}</rdf:Description>"
        )
        .unwrap()
    };
    let sub = "<rdfs:subClassOf rdf:resource=\"#Thing\"/>";
    add("Thing", "");
    add("Float", "<cims:stereotype>Primitive</cims:stereotype>");
    for c in concrete {
        add(c, &format!("{sub}{concrete_mark}"));
    }
    for c in extended {
        add(
            c,
            &format!("{sub}{concrete_mark}<cims:stereotype>Description</cims:stereotype>"),
        );
    }
    let mut property = |name: &str, kind: &str, m: &str, more: &str| {
        let domain = name.split('.').next().unwrap();
        writeln!(s, "<rdf:Description rdf:about=\"#{name}\"><rdf:type rdf:resource=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#Property\"/><rdfs:domain rdf:resource=\"#{domain}\"/>{kind}<cims:multiplicity rdf:resource=\"http://iec.ch/TC57/1999/rdf-schema-extensions-19990926#M:{m}\"/>{more}</rdf:Description>").unwrap();
    };
    property(attr, "<cims:dataType rdf:resource=\"#Float\"/>", "0..1", "");
    for (end, m, inverse, n) in ends {
        for (a, b, m, used) in [(end, inverse, m, "Yes"), (inverse, end, n, "No")] {
            let range = b.split('.').next().unwrap();
            let kind = format!(
                "<rdfs:range rdf:resource=\"#{range}\"/><cims:inverseRoleName rdf:resource=\"#{b}\"/>"
            );
            let used = format!("<cims:AssociationUsed>{used}</cims:AssociationUsed>");
            property(a, &kind, m, &used);
        }
    }
    s += "</rdf:RDF>";
    Source::Bytes {
        name: keyword.into(),
        data: s.into_bytes(),
    }
}

struct Names(Arc<ProfileSet>);
impl Names {
    fn new() -> Names {
        let eq = ["Site", "Room", "Machine", "Pin", "Group", "Key"];
        let files = [
            rdfs("EQ", &eq, &[], EQ, "Machine.r"),
            rdfs("SSH", &[], &["Machine"], &[], "Machine.p"),
            rdfs("SV", &["Flow"], &["Pin"], SV, "Flow.x"),
        ];
        let (set, diagnostics) = Registry::new().load("test", &files).unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        Names(set)
    }
    fn class(&self, n: &str) -> ClassId {
        self.0.class_by_iri(&format!("{NS}{n}")).unwrap().id()
    }
    fn end(&self, n: &str) -> EndId {
        match self.0.property_by_iri(&format!("{NS}{n}")) {
            Some(PropertyId::End(e)) => e,
            x => panic!("{n}: {x:?}"),
        }
    }
    fn attr(&self, n: &str) -> AttrId {
        match self.0.property_by_iri(&format!("{NS}{n}")) {
            Some(PropertyId::Attribute(a)) => a,
            x => panic!("{n}: {x:?}"),
        }
    }
    fn builder(&self, profile: &str) -> InstanceBuilder {
        let profiles = self.0.profiles_by_keyword(profile).map(|p| p.id());
        let info = InstanceInfo {
            name: profile.into(),
            profiles: profiles.collect(),
            ..InstanceInfo::default()
        };
        InstanceBuilder::new(Arc::clone(&self.0), info)
    }
    /// `instances` are empty files; then a transaction fills them.
    fn dataset(&self, instances: &[&str]) -> Dataset {
        let mut l = Loader::new(Arc::clone(&self.0));
        for i in instances {
            l.add(self.builder(i));
        }
        l.finish().0
    }
    /// A site with a room and a machine with two pins, one with a flow.
    fn plant(&self) -> Dataset {
        let mut ds = self.dataset(&["EQ", "SSH", "SV"]);
        let mut t = ds.edit();
        for (class, iri) in [
            ("Site", "_site"),
            ("Room", "_room"),
            ("Machine", "_m"),
            ("Pin", "_p1"),
            ("Pin", "_p2"),
            ("Flow", "_f"),
        ] {
            t.create(self.class(class), Some(iri)).unwrap();
        }
        for (a, e, b) in [
            ("_site", "Site.Rooms", "_room"),
            ("_room", "Room.Machines", "_m"),
            ("_m", "Machine.Pins", "_p1"),
            ("_p2", "Pin.Machine", "_m"),
            ("_f", "Flow.Pin", "_p1"),
        ] {
            let (a, b) = (id(t.dataset(), a), id(t.dataset(), b));
            t.link(a, self.end(e), b).unwrap();
        }
        let m = id(t.dataset(), "_m");
        t.set(m, self.attr("Machine.p"), Value::Float(5.0)).unwrap();
        t.commit().unwrap();
        ds
    }
}
fn id(ds: &Dataset, iri: &str) -> ObjectId {
    ds.object(iri).unwrap().id()
}
fn iris<'a>(i: impl Iterator<Item = Object<'a>>) -> Vec<String> {
    let mut v: Vec<_> = i.map(|o| o.iri()).collect();
    v.sort();
    v
}
fn names(ds: &Dataset, v: &[ObjectId]) -> Vec<String> {
    v.iter().map(|o| ds.object_by_id(*o).iri()).collect()
}

/// Everything that can be read, through all ways of reading. The order of rows and fragments counts.
fn dump(ds: &Dataset) -> String {
    let mut s = String::new();
    let set = ds.profile_set();
    for t in ds.tables() {
        writeln!(s, "{:?} {:?}", t.instance(), names(ds, t.objects())).unwrap();
        for c in t.columns() {
            for row in 0..t.objects().len() {
                let valid = c.validity()[row / 64] >> (row % 64) & 1 == 1;
                let value = match c.data() {
                    _ if !valid => "-".into(),
                    ColumnData::Float(v) => v[row].to_string(),
                    ColumnData::Object(v) => ds.object_by_id(v[row]).iri(),
                    x => panic!("{x:?}"),
                };
                write!(s, " {value}").unwrap();
            }
            let extra = c.extra_references();
            let extra: Vec<_> = extra.map(|(r, o)| (r, ds.object_by_id(o).iri())).collect();
            writeln!(s, " {:?} {extra:?}", c.property()).unwrap();
        }
    }
    let mut all: Vec<_> = ds.objects().chain(ds.unresolved()).collect();
    all.sort_by_key(|o| o.iri());
    for o in all {
        let class = o.class().map(|c| c.local_name().to_owned());
        writeln!(s, "{} {class:?}", o.iri()).unwrap();
        for f in o.fragments() {
            assert_eq!(f.object().id(), o.id());
            let undeclared: Vec<_> = f.undeclared().map(|u| format!("{u:?}")).collect();
            writeln!(s, "  {:?} {:?} {undeclared:?}", f.instance(), f.spelling()).unwrap();
        }
        for e in set.ends() {
            let to = iris(o.targets(e.id()));
            if !to.is_empty() {
                writeln!(s, "  {} {to:?}", e.local_name()).unwrap();
            }
        }
        let mut by: Vec<_> = o.referrers().map(|(e, o)| (e, o.iri())).collect();
        by.sort();
        writeln!(s, "  by {by:?}").unwrap();
    }
    s
}
/// The objects with their classes, files, links and referrers, without the order of rows.
fn objects_part(ds: &Dataset) -> String {
    let d = dump(ds);
    let at = d
        .lines()
        .position(|l| !l.starts_with(' ') && !l.starts_with("Instance("));
    d.lines()
        .skip(at.unwrap_or(0))
        .collect::<Vec<_>>()
        .join("\n")
}
/// Applies changes, as `changes_since` gives them, of another state of the same dataset, or of a dataset
/// with the same instances.
///
/// `iri` names the objects of the changes; `values` is the dataset they come from, if they set values.
fn replay(
    t: &mut Transaction<'_>,
    ops: &[Op],
    iri: &dyn Fn(ObjectId) -> String,
    values: Option<&Dataset>,
) {
    let id = |t: &mut Transaction<'_>, o: ObjectId| {
        let iri = iri(o);
        t.dataset().object(&iri).map(|o| o.id())
    };
    for op in ops {
        match op {
            Op::Create {
                object,
                class,
                instance,
                ..
            } => {
                t.create_in(*instance, class.unwrap(), Some(&iri(*object)))
                    .unwrap();
            }
            Op::Delete { object, .. } => {
                let o = id(t, *object).unwrap();
                t.delete(&[o], DeleteMode::Refuse);
            }
            Op::Set {
                object,
                attribute,
                instance,
                new,
                ..
            } => {
                let o = id(t, *object).unwrap();
                match new.get(values.unwrap()).next() {
                    Some(v) => t.set_in(*instance, o, *attribute, v).unwrap(),
                    None => {
                        t.unset(o, *attribute);
                    }
                }
            }
            Op::Link {
                object,
                end,
                target,
                instance,
            } => {
                let (o, to) = (id(t, *object).unwrap(), id(t, *target).unwrap());
                t.link_in(*instance, o, *end, to).unwrap();
            }
            Op::Unlink {
                object,
                end,
                target,
                ..
            } => {
                let (o, to) = (id(t, *object).unwrap(), id(t, *target).unwrap());
                t.unlink(o, *end, to).unwrap();
            }
            x => panic!("{x:?}"),
        }
    }
}
/// Checks the lists that edits maintain against freshly built ones.
fn rebuilt(ds: Dataset) -> Dataset {
    let before = dump(&ds);
    let ds = Loader::extend(ds).finish().0;
    assert_eq!(before, dump(&ds));
    ds
}

#[test]
fn created_objects_go_to_the_right_instance() {
    let n = Names::new();
    let ds = rebuilt(n.plant());
    let at = |iri: &str| {
        let o = ds.object(iri).unwrap();
        let f = o.fragments();
        f.map(|f| (f.instance().info().name.clone(), f.spelling()))
            .collect::<Vec<_>>()
    };
    let (id, about) = (Spelling::Id, Spelling::AboutFragment);
    assert_eq!(at("_m"), [("EQ".into(), id), ("SSH".into(), about)]);
    assert_eq!(at("_f"), [("SV".into(), id)]);
    let m = ds.object("_m").unwrap();
    assert_eq!(m.get(n.attr("Machine.p")), Some(Value::Float(5.0)));
    assert_eq!(iris(m.targets(n.end("Machine.Pins"))), ["_p1", "_p2"]);
}

#[test]
fn creation_is_refused() {
    let n = Names::new();
    let mut ds = n.dataset(&["EQ", "EQ", "SSH"]);
    let before = dump(&ds);
    let (eq, ssh) = (
        ds.instances().next().unwrap().id(),
        ds.instances().nth(2).unwrap().id(),
    );
    let mut t = ds.edit();
    let site = n.class("Site");
    assert!(
        matches!(t.create(site, None), Err(EditError::ChooseInstance { candidates, .. }) if candidates.len() == 2)
    );
    assert!(
        matches!(t.create(n.class("Flow"), None), Err(EditError::ChooseInstance { candidates, .. }) if candidates.is_empty())
    );
    assert!(matches!(
        t.create_in(eq, n.class("Thing"), None),
        Err(EditError::NotConcrete(_))
    ));
    for bad in ["", "_", "#_", "a b", "_a\"", "<x>"] {
        assert!(
            matches!(t.create_in(eq, site, Some(bad)), Err(EditError::BadIri(_))),
            "{bad}"
        );
    }
    let s = t.create_in(eq, site, Some("_s")).unwrap();
    assert!(matches!(
        t.create_in(eq, site, Some("#_s")),
        Err(EditError::AlreadyExists(_))
    ));
    let (a, b) = (
        t.create_in(eq, site, None).unwrap(),
        t.create_in(eq, site, None).unwrap(),
    );
    let iri = t.dataset().object_by_id(a).iri();
    assert!(
        a != b && iri.len() == 45 && iri.as_bytes()[23] == b'4',
        "{iri}"
    );
    // not the place for it, but the caller says so
    let m = t.create_in(ssh, n.class("Machine"), Some("_m")).unwrap();
    assert!(t.dataset().object_by_id(m).is_resolved() && s != m);
    drop(t);
    assert_eq!(before, dump(&ds));
    // the ids exist, the objects do not
    assert!(ds.object("_s").is_none());
    assert_eq!((ds.objects().count(), ds.unresolved().count()), (0, 0));
    rebuilt(ds);
}

#[test]
fn a_value_never_defines_an_object() {
    let n = Names::new();
    let mut l = Loader::new(Arc::clone(&n.0));
    let mut b = n.builder("SSH");
    b.object("_m", Spelling::AboutFragment, n.class("Machine"));
    l.add(b);
    l.add(n.builder("EQ"));
    let mut ds = l.finish().0;
    let m = id(&ds, "_m");
    let mut t = ds.edit();
    t.set(m, n.attr("Machine.p"), Value::Float(1.0)).unwrap();
    assert!(matches!(
        t.set(m, n.attr("Machine.r"), Value::Float(1.0)),
        Err(EditError::NotDefined(_))
    ));
    let g = t.create(n.class("Group"), None).unwrap();
    assert!(matches!(
        t.link(m, n.end("Machine.Groups"), g),
        Err(EditError::NotDefined(_))
    ));
    t.commit().unwrap();
}

#[test]
fn a_new_instance_describes_what_no_loaded_one_defines() {
    let n = Names::new();
    let mut ds = n.plant();
    let before = dump(&ds);
    let info = |model: Option<&str>| InstanceInfo {
        name: "new".into(),
        model: model.map(str::to_owned),
        profiles: n.0.profiles_by_keyword("SSH").map(|p| p.id()).collect(),
        ..InstanceInfo::default()
    };
    let objects = ds.objects().count();
    // dropped: nothing is left
    let mut t = ds.edit();
    let ssh = t.add_instance(info(None), &[]).unwrap();
    let far = t.describe_in(ssh, "_far", n.class("Machine")).unwrap();
    t.set(far, n.attr("Machine.p"), Value::Float(2.0)).unwrap();
    drop(t);
    assert_eq!(ds.instances().len(), 3);
    assert_eq!(ds.objects().count(), objects);
    assert!(ds.object("_far").is_none());
    assert_eq!(dump(&ds), before);
    // committed
    let mut t = ds.edit();
    let ssh = t.add_instance(info(Some("urn:uuid:x")), &[]).unwrap();
    let machine = n.class("Machine");
    let far = t.describe_in(ssh, "_far", machine).unwrap();
    assert_eq!(t.describe_in(ssh, "_far", machine).unwrap(), far);
    assert!(matches!(
        t.describe_in(ssh, "_far2", n.class("Site")),
        Err(EditError::NotInProfile { .. })
    ));
    assert!(matches!(
        t.describe_in(ssh, "_m", n.class("Pin")),
        Err(EditError::NotInProfile { .. } | EditError::WrongClass { .. })
    ));
    assert!(matches!(
        t.describe_in(ssh, "a b", machine),
        Err(EditError::BadIri(_))
    ));
    t.set(far, n.attr("Machine.p"), Value::Float(2.0)).unwrap();
    assert!(matches!(
        t.set(far, n.attr("Machine.r"), Value::Float(1.0)),
        Err(EditError::NotDefined(_))
    ));
    // `_m` is defined in EQ; the new file adds to it
    let m = t.describe_in(ssh, "_m", machine).unwrap();
    assert_eq!(m, id(t.dataset(), "_m"));
    t.commit().unwrap();
    assert_eq!(ds.instances().len(), 4);
    assert_eq!(ds.instance(ssh).info().model.as_deref(), Some("urn:uuid:x"));
    assert_eq!(iris(ds.undefined()), ["_far"]);
    let ds = rebuilt(ds);
    assert_eq!(iris(ds.undefined()), ["_far"]);
}

#[test]
fn remove_an_instance() {
    let n = Names::new();
    let mut ds = n.plant();
    let [eq, ssh, sv] = [0, 1, 2].map(InstanceId::from_index);
    let names = |ds: &Dataset| -> Vec<String> {
        let all = ds.instances().map(|i| i.info().name.clone());
        all.collect()
    };
    let before = dump(&ds);
    let (m, p1) = (id(&ds, "_m"), id(&ds, "_p1"));
    let p = n.attr("Machine.p");

    // dropped: nothing happened
    let mut t = ds.edit();
    t.remove_instance(eq).unwrap();
    assert!(t.dataset().is_removed(eq));
    drop(t);
    assert_eq!(dump(&ds), before);

    let start = ds.checkpoint(None);
    let mut t = ds.edit();
    t.remove_instance(ssh).unwrap();
    // it can no longer be used
    let removed = |r: Result<(), EditError>| matches!(r, Err(EditError::Removed(x)) if x == "SSH");
    assert!(removed(t.remove_instance(ssh)));
    assert!(removed(t.set_in(ssh, m, p, Value::Float(1.0))));
    let machine = n.class("Machine");
    assert!(removed(t.describe_in(ssh, "_m", machine).map(|_| ())));
    assert!(removed(t.create_in(ssh, machine, None).map(|_| ())));
    assert!(removed(t.link_in(ssh, m, n.end("Machine.Pins"), p1)));
    // and no instance takes the value now
    assert!(t.set(m, p, Value::Float(1.0)).is_err());
    t.commit().unwrap();
    assert_eq!(names(&ds), ["EQ", "SV"]);
    assert_eq!(ds.next_instance().index(), 3);
    assert!(ds.object_by_id(m).get(p).is_none());
    assert_eq!(ds.instance(ssh).info().name, "SSH");
    assert_eq!(ds.instance(ssh).fragments().count(), 0);
    let ops = ds.journal().commits().last().unwrap().ops.to_vec();
    let sets =
        |o: &Op| matches!(o, Op::Set { object, attribute, .. } if (*object, *attribute) == (m, p));
    assert!(ops.iter().any(sets));
    let gone = |o: &Op| matches!(o, Op::Delete { alone, defines, .. } if !alone && !defines);
    assert!(ops.iter().any(gone));
    assert!(matches!(ops.last(), Some(Op::RemoveInstance { instance }) if instance == &ssh));
    let without_ssh = dump(&ds);

    // what others say stays, also a mandatory link to what is gone
    let mut t = ds.edit();
    t.remove_instance(eq).unwrap();
    t.commit().unwrap();
    assert_eq!(names(&ds), ["SV"]);
    assert_eq!(iris(ds.unresolved()), ["_p1"]);
    assert_eq!(iris(ds.objects()), ["_f"]);
    let last = dump(&ds);

    assert!(ds.undo().unwrap().is_some());
    assert_eq!(dump(&ds), without_ssh);
    assert!(ds.undo().unwrap().is_some());
    assert_eq!(dump(&ds), before);
    assert_eq!(names(&ds), ["EQ", "SSH", "SV"]);
    ds.redo().unwrap();
    ds.redo().unwrap();
    assert_eq!(dump(&ds), last);
    ds.undo().unwrap();
    ds.undo().unwrap();

    // in one transaction with other changes
    let mut t = ds.edit();
    t.set(m, p, Value::Float(9.0)).unwrap();
    let p2 = id(t.dataset(), "_p2");
    // a mandatory link, but the pin goes too
    t.unlink(p2, n.end("Pin.Machine"), m).unwrap();
    t.remove_instance(eq).unwrap();
    t.remove_instance(sv).unwrap();
    t.commit().unwrap();
    assert_eq!(iris(ds.objects()), ["_m"]);
    assert_eq!(iris(ds.unresolved()), Vec::<String>::new());
    ds.undo().unwrap();
    assert_eq!(dump(&ds), before);

    // a new instance does not take the number, and adding then removing gives nothing
    let mut t = ds.edit();
    t.remove_instance(sv).unwrap();
    t.commit().unwrap();
    let mut t = ds.edit();
    let info = InstanceInfo {
        name: "new".into(),
        profiles: n.0.profiles_by_keyword("SSH").map(|p| p.id()).collect(),
        ..InstanceInfo::default()
    };
    let new = t.add_instance(info, &[]).unwrap();
    assert_eq!(new.index(), 3);
    t.set_in(new, m, p, Value::Float(3.0)).unwrap();
    t.set_header(new, Some("urn:uuid:new"), &[]);
    t.commit().unwrap();
    let mut t = ds.edit();
    t.remove_instance(new).unwrap();
    t.commit().unwrap();
    let net = ds.changes_since(start).unwrap();
    let about = |o: &Op| matches!(o, Op::AddInstance { .. } | Op::Header { .. });
    assert!(!net.iter().any(about));
    let of = |o: &&Op| matches!(o, Op::RemoveInstance { .. });
    assert_eq!(net.iter().filter(of).count(), 1);
    assert!(matches!(net.last(), Some(Op::RemoveInstance { instance }) if instance == &sv));
    while ds.undo().unwrap().is_some() {}
    assert_eq!(dump(&ds), before);

    // files read later get the next numbers
    let mut t = ds.edit();
    t.remove_instance(ssh).unwrap();
    t.commit().unwrap();
    let mut l = Loader::extend(ds);
    l.add(n.builder("SSH"));
    let ds = l.finish().0;
    let ids: Vec<_> = ds.instances().map(|i| i.id().index()).collect();
    assert_eq!(ids, [0, 2, 3]);
    rebuilt(ds);
}

#[test]
fn journal() {
    let n = Names::new();
    let mut ds = n.plant();
    let (m, p) = (id(&ds, "_m"), n.attr("Machine.p"));
    let value = |ds: &Dataset| match ds.object_by_id(m).get(p) {
        Some(Value::Float(x)) => Some(x),
        _ => None,
    };
    // nothing is recorded without a checkpoint
    let mut t = ds.edit();
    t.set(m, p, Value::Float(6.0)).unwrap();
    t.commit().unwrap();
    assert!(ds.journal().commits().is_empty() && ds.journal().latest().is_none());
    assert_eq!(ds.undo().unwrap(), None);
    let first = ds.journal().next_number();

    let start = ds.checkpoint(Some("start"));
    for (x, message) in [(7.0, "seven"), (8.0, "eight"), (9.0, "nine")] {
        let mut t = ds.edit();
        t.set(m, p, Value::Float(x)).unwrap();
        t.commit_with(message).unwrap();
    }
    // a dropped transaction leaves nothing
    let mut t = ds.edit();
    t.set(m, p, Value::Float(0.0)).unwrap();
    drop(t);
    let history: Vec<_> = ds.history(start).unwrap().collect();
    let messages: Vec<_> = history.iter().map(|c| c.message.as_deref()).collect();
    assert_eq!(messages, [Some("seven"), Some("eight"), Some("nine")]);
    assert_eq!(history[0].number, first);
    assert!(matches!(&history[1].ops[..], [Op::Set { old, new, .. }]
        if old.get(&ds).eq([Value::Float(7.0)]) && new.get(&ds).eq([Value::Float(8.0)])));
    // set three times: one change, from the first old value to the last new one
    let net = ds.changes_since(start).unwrap();
    assert!(matches!(&net[..], [Op::Set { old, new, .. }]
        if old.get(&ds).eq([Value::Float(6.0)]) && new.get(&ds).eq([Value::Float(9.0)])));

    // undo moves back; a checkpoint there, then a new change drops what was undone
    let at_nine = ds.checkpoint(Some("nine"));
    assert_eq!(ds.undo().unwrap(), Some(first + 2));
    assert_eq!(ds.undo().unwrap(), Some(first + 1));
    assert_eq!(value(&ds), Some(7.0));
    assert_eq!(ds.history(start).unwrap().count(), 1);
    assert_eq!(ds.journal().undone().count(), 2);
    let net = ds.changes_since(at_nine).unwrap();
    assert!(matches!(&net[..], [Op::Set { old, new, .. }]
        if old.get(&ds).eq([Value::Float(9.0)]) && new.get(&ds).eq([Value::Float(7.0)])));
    assert_eq!(ds.redo().unwrap(), Some(first + 1));
    assert_eq!(value(&ds), Some(8.0));
    let mut t = ds.edit();
    t.set(m, p, Value::Float(10.0)).unwrap();
    t.commit().unwrap();
    assert_eq!(ds.redo().unwrap(), None);
    assert!(
        matches!(ds.changes_since(at_nine), Err(EditError::InvalidCheckpoint(Some(l))) if l == "nine")
    );
    let numbers: Vec<_> = ds.history(start).unwrap().map(|c| c.number).collect();
    assert_eq!(numbers, [first, first + 1, first + 3]);
    let held: Vec<_> = ds
        .checkpoints()
        .map(|(_, label, valid)| (label, valid))
        .collect();
    assert_eq!(held, [(Some("start"), true), (Some("nine"), false)]);
    ds.release(at_nine);
    assert!(matches!(ds.undo_to(at_nine), Err(EditError::NoCheckpoint)));

    // undo stops at the oldest checkpoint
    let steps = ds.undo_to(start).unwrap();
    assert_eq!(
        steps,
        [
            Step::Undo(first + 3),
            Step::Undo(first + 1),
            Step::Undo(first)
        ]
    );
    assert_eq!(value(&ds), Some(6.0));
    assert_eq!(ds.undo().unwrap(), None);
    let steps = ds.undo_to(start).unwrap();
    assert!(steps.is_empty());
    while ds.redo().unwrap().is_some() {}
    assert_eq!(value(&ds), Some(10.0));

    // a new file can be undone while no file is read after it
    let ssh = n.0.profiles_by_keyword("SSH").map(|p| p.id()).collect();
    let info = InstanceInfo {
        name: "new".into(),
        profiles: ssh,
        ..InstanceInfo::default()
    };
    let mut t = ds.edit();
    let new = t.add_instance(info, &[]).unwrap();
    t.describe_in(new, "_far", n.class("Machine")).unwrap();
    t.commit_with("new file").unwrap();
    assert_eq!(ds.undo().unwrap(), Some(first + 4));
    assert_eq!(ds.instances().len(), 3);
    assert!(ds.object("_far").is_none());
    assert_eq!(ds.redo().unwrap(), Some(first + 4));
    assert_eq!(ds.instances().len(), 4);
    let mut l = Loader::extend(ds);
    let mut b = n.builder("SV");
    let row = b.object("_f2", Spelling::Id, n.class("Flow"));
    let pin = b.intern("_p1");
    b.reference(row, n.end("Flow.Pin"), pin);
    l.add(b);
    let mut ds = l.finish().0;
    assert!(matches!(ds.undo(), Err(EditError::CannotUndo(_))));
    assert_eq!(ds.instances().len(), 5);

    // a recorded load is one commit, which undo removes
    let before = dump(&ds);
    let mut l = Loader::extend(ds);
    let mut b = n.builder("SV");
    let row = b.object("_f3", Spelling::Id, n.class("Flow"));
    let pin = b.intern("_p2");
    b.reference(row, n.end("Flow.Pin"), pin);
    let first_new = l.add(b);
    let mut ds = l.finish().0;
    ds.record_load(first_new, Some("more flows"));
    let after = dump(&ds);
    let last = ds.journal().latest().unwrap();
    assert_eq!(last.kind, CommitKind::Load);
    assert_eq!(last.ops.len(), 3); // the file, the flow, its link
    assert_eq!(ds.undo().unwrap(), Some(first + 5));
    assert_eq!(dump(&ds), before);
    assert!(ds.object("_f3").is_none());
    assert_eq!(ds.redo().unwrap(), Some(first + 5));
    assert_eq!(dump(&ds), after);
    let ds = rebuilt(ds);

    // without a checkpoint, the last commit is kept only for listeners
    let mut ds = ds;
    ds.release(start);
    assert!(ds.journal().commits().is_empty());
    ds.set_listening(true);
    let mut t = ds.edit();
    t.set(m, p, Value::Float(11.0)).unwrap();
    t.commit_with("heard").unwrap();
    let latest = ds.journal().latest().unwrap();
    assert_eq!(latest.message.as_deref(), Some("heard"));
    assert_eq!(latest.ops.len(), 1);
    assert_eq!(ds.undo().unwrap(), None);
}

#[test]
fn a_reference_finds_an_object_created_later() {
    let n = Names::new();
    let mut l = Loader::new(Arc::clone(&n.0));
    let mut b = n.builder("EQ");
    let pin = b.object("_p", Spelling::Id, n.class("Pin"));
    let m = b.intern("_m");
    b.reference(pin, n.end("Pin.Machine"), m);
    l.add(b);
    let mut ds = l.finish().0;
    assert_eq!(iris(ds.unresolved()), ["_m"]);
    let mut t = ds.edit();
    let m = t.create(n.class("Machine"), Some("_m")).unwrap();
    t.commit().unwrap();
    let machine = ds.object_by_id(m);
    assert_eq!(iris(machine.targets(n.end("Machine.Pins"))), ["_p"]);
    assert_eq!(ds.unresolved().count(), 0);
    rebuilt(ds);
}

#[test]
fn links_replace_what_allows_one() {
    let n = Names::new();
    let mut ds = n.plant();
    let (room, m, p1) = (id(&ds, "_room"), id(&ds, "_m"), id(&ds, "_p1"));
    let mut t = ds.edit();
    let m2 = t.create(n.class("Machine"), Some("_m2")).unwrap();
    let (k1, k2) = (
        t.create(n.class("Key"), Some("_k1")).unwrap(),
        t.create(n.class("Key"), Some("_k2")).unwrap(),
    );
    let (g1, g2) = (
        t.create(n.class("Group"), Some("_g1")).unwrap(),
        t.create(n.class("Group"), Some("_g2")).unwrap(),
    );
    // from the side that is not stored: the pin moves
    t.link(m2, n.end("Machine.Pins"), p1).unwrap();
    // one to one, from either side
    t.link(k1, n.end("Key.Machine"), m).unwrap();
    t.link(m, n.end("Machine.Key"), k2).unwrap();
    // many to many, and a repeated link
    for (a, e, b) in [
        (m, "Machine.Groups", g1),
        (g2, "Group.Machines", m),
        (g2, "Group.Machines", m2),
        (m, "Machine.Groups", g1),
    ] {
        t.link(a, n.end(e), b).unwrap();
    }
    assert!(t.unlink(room, n.end("Room.Machines"), m).unwrap());
    assert!(!t.unlink(m, n.end("Machine.Room"), room).unwrap());
    assert!(matches!(
        t.link(m, n.end("Pin.Machine"), m2),
        Err(EditError::NoSuchEnd { .. })
    ));
    assert!(matches!(
        t.link(m, n.end("Machine.Pins"), g1),
        Err(EditError::WrongTarget { .. })
    ));
    t.commit().unwrap();
    let ds = rebuilt(ds);
    let to = |o, e: &str| iris(ds.object_by_id(o).targets(n.end(e)));
    assert_eq!(to(m, "Machine.Pins"), ["_p2"]);
    assert_eq!(to(m2, "Machine.Pins"), ["_p1"]);
    assert_eq!(to(m, "Machine.Key"), ["_k2"]);
    assert!(to(k1, "Key.Machine").is_empty() && to(m, "Machine.Room").is_empty());
    assert_eq!(to(m, "Machine.Groups"), ["_g1", "_g2"]);
    assert_eq!(to(g2, "Group.Machines"), ["_m", "_m2"]);
}

#[test]
fn a_link_written_from_the_other_side_is_replaced_too() {
    let n = Names::new();
    let mut l = Loader::new(Arc::clone(&n.0));
    let mut b = n.builder("EQ");
    let m = b.object("_m", Spelling::Id, n.class("Machine"));
    b.object("_m2", Spelling::Id, n.class("Machine"));
    let pin = b.intern("_p");
    b.reference(m, n.end("Machine.Pins"), pin);
    b.object("_p", Spelling::Id, n.class("Pin"));
    l.add(b);
    let mut ds = l.finish().0;
    let (m, m2, p) = (id(&ds, "_m"), id(&ds, "_m2"), id(&ds, "_p"));
    let mut t = ds.edit();
    t.link(p, n.end("Pin.Machine"), m).unwrap(); // is there already
    t.link(p, n.end("Pin.Machine"), m2).unwrap();
    t.commit().unwrap();
    let ds = rebuilt(ds);
    let to = |o| iris(ds.object_by_id(o).targets(n.end("Machine.Pins")));
    assert_eq!((to(m), to(m2)), (vec![], vec!["_p".to_owned()]));
}

#[test]
fn mandatory_links() {
    let n = Names::new();
    let mut ds = n.plant();
    let before = dump(&ds);
    let (m, p1) = (id(&ds, "_m"), id(&ds, "_p1"));
    let mut t = ds.edit();
    assert!(t.unlink(m, n.end("Machine.Pins"), p1).unwrap());
    assert!(matches!(t.commit(), Err(EditError::Mandatory { object, .. }) if object == "_p1"));
    assert_eq!(before, dump(&ds));
    // replaced, or the object deleted
    let mut t = ds.edit();
    t.unlink(m, n.end("Machine.Pins"), p1).unwrap();
    t.link(p1, n.end("Pin.Machine"), m).unwrap();
    t.commit().unwrap();
    assert_eq!(before, dump(&ds));
    let mut t = ds.edit();
    t.unlink(m, n.end("Machine.Pins"), p1).unwrap();
    t.delete(&[p1], DeleteMode::Cascade);
    t.commit().unwrap();
    assert!(ds.object("_p1").is_none() && ds.object("_f").is_none());
}

#[test]
fn deletion() {
    let n = Names::new();
    let mut ds = n.plant();
    let before = dump(&ds);
    let (site, room, m, p1) = (
        id(&ds, "_site"),
        id(&ds, "_room"),
        id(&ds, "_m"),
        id(&ds, "_p1"),
    );

    // refused
    let d = ds.deletion(&[m], DeleteMode::Refuse);
    let needed = |d: &Deletion| d.needed_by.iter().map(|l| l.object).collect::<Vec<_>>();
    assert_eq!(names(&ds, &needed(&d)), ["_p1", "_p2"]);
    let mut t = ds.edit();
    assert_eq!(t.delete(&[m], DeleteMode::Refuse), d);
    match t.commit() {
        Err(EditError::Needed { object, by }) => {
            assert_eq!((object.as_str(), by), ("_m", d.needed_by));
        }
        x => panic!("{x:?}"),
    }
    assert_eq!(before, dump(&ds));

    // the dry run says what happens; the machine stays, as its room is optional
    let d = ds.deletion(&[site, site], DeleteMode::Cascade);
    assert_eq!(names(&ds, &d.objects), ["_site", "_room"]);
    assert_eq!(
        d.unlinked,
        [Link {
            object: m,
            end: n.end("Machine.Room"),
            target: room
        }]
    );
    assert!(d.needed_by.is_empty());
    assert_eq!(before, dump(&ds));
    let mut t = ds.edit();
    assert_eq!(t.delete(&[site], DeleteMode::Cascade), d);
    t.commit().unwrap();
    assert_eq!(iris(ds.objects()), ["_f", "_m", "_p1", "_p2"]);
    assert_eq!(ds.unresolved().count(), 0);
    let mut ds = rebuilt(ds);
    assert!(ds.object("_site").is_none());

    // several levels and instances
    let d = ds.deletion(&[m], DeleteMode::Cascade);
    assert_eq!(names(&ds, &d.objects), ["_m", "_p1", "_p2", "_f"]);

    // any order in one transaction, also when the objects are given one by one
    let (p2, f) = (id(&ds, "_p2"), id(&ds, "_f"));
    let mut t = ds.edit();
    for o in [m, p1, p2, f, m] {
        t.delete(&[o], DeleteMode::Refuse);
    }
    // an identifier can be used again
    assert_eq!(t.create(n.class("Machine"), Some("_m")).unwrap(), m);
    t.commit().unwrap();
    assert_eq!(iris(ds.objects()), ["_m"]);
    rebuilt(ds);
}

#[test]
fn deleted_rows_come_back() {
    let n = Names::new();
    let mut l = Loader::new(Arc::clone(&n.0));
    let mut b = n.builder("EQ");
    for i in 0..200 {
        let row = b.object(&format!("_m{i}"), Spelling::Id, n.class("Machine"));
        if i % 3 > 0 {
            b.attribute(row, n.attr("Machine.r"), &i.to_string());
        }
        for g in 0..i % 4 {
            let g = b.intern(&format!("_g{g}"));
            b.reference(row, n.end("Machine.Groups"), g);
        }
        if i % 5 == 0 {
            let text = format!("u{i}");
            let value = StatementValue::Text {
                text: &text,
                datatype: None,
                language: None,
            };
            b.undeclared(row, "http://x/y", value);
        }
    }
    l.add(b);
    let mut ds = l.finish().0;
    let before = dump(&ds);
    let all: Vec<_> = ds.objects().map(|o| o.id()).collect();
    let some: Vec<_> = all.iter().copied().filter(|o| o.index() % 7 < 3).collect();
    let mut t = ds.edit();
    t.delete(&some[..20], DeleteMode::Refuse);
    assert_eq!(t.dataset().objects().count(), 180); // takes the rows out
    t.set(all[199], n.attr("Machine.r"), Value::Float(-1.0))
        .unwrap();
    t.create(n.class("Machine"), None).unwrap();
    t.delete(&some[20..], DeleteMode::Refuse);
    drop(t);
    assert_eq!(before, dump(&ds));
    let mut t = ds.edit();
    t.delete(&some, DeleteMode::Refuse);
    t.commit().unwrap();
    let left = ds.objects().filter(|o| some.contains(&o.id())).count();
    assert_eq!((left, ds.objects().count()), (0, 200 - some.len()));
    rebuilt(ds);
}

/// Objects and links as plain sets, with the rules written as simply as possible.
#[derive(Clone, Default)]
struct Naive {
    objects: BTreeMap<ObjectId, usize>,
    /// Source, association, target.
    links: BTreeSet<(ObjectId, usize, ObjectId)>,
    lost: BTreeSet<(ObjectId, usize)>,
}
const CLASSES: [&str; 7] = ["Site", "Room", "Machine", "Pin", "Group", "Key", "Flow"];
fn association(i: usize) -> (&'static str, bool, bool, &'static str, bool) {
    let (end, m, inverse, n) = *EQ.iter().chain(SV).nth(i).unwrap();
    (
        end,
        m.starts_with('1'),
        !m.ends_with('n'),
        inverse,
        !n.ends_with('n'),
    )
}
impl Naive {
    fn remove(&mut self, l: (ObjectId, usize, ObjectId)) {
        if self.links.remove(&l) && association(l.1).1 {
            self.lost.insert((l.0, l.1));
        }
    }
    fn link(&mut self, from: ObjectId, a: usize, to: ObjectId) {
        let (_, _, single, _, inverse_single) = association(a);
        let replaced = |l: &&(ObjectId, usize, ObjectId)| {
            l.1 == a
                && (single && l.0 == from && l.2 != to
                    || inverse_single && l.2 == to && l.0 != from)
        };
        for l in self
            .links
            .iter()
            .filter(replaced)
            .copied()
            .collect::<Vec<_>>()
        {
            self.remove(l);
        }
        self.links.insert((from, a, to));
    }
    fn delete(&mut self, o: ObjectId, cascade: bool) {
        if self.objects.remove(&o).is_none() {
            return;
        }
        // an object created again with the same IRI is new: it may lack mandatory links
        self.lost.retain(|l| l.0 != o);
        for l in self.links.clone() {
            if l.0 == o {
                self.links.remove(&l);
            } else if l.2 == o {
                if !association(l.1).1 {
                    self.links.remove(&l);
                } else if cascade {
                    self.delete(l.0, true);
                }
            }
        }
    }
    fn is_valid(&self) -> bool {
        let exists = |o| self.objects.contains_key(&o);
        self.links.iter().all(|l| exists(l.2))
            && self
                .lost
                .iter()
                .all(|(o, a)| !exists(*o) || self.links.iter().any(|l| l.0 == *o && l.1 == *a))
    }
}

#[test]
fn random_edits_match_a_naive_model() {
    let n = Names::new();
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 8) as usize % n
    };
    let (mut committed, mut refused, mut undone) = (0, 0, 0);
    for run in 0..400 {
        let mut ds = n.dataset(&["EQ", "SSH", "SV"]);
        let mut model = Naive::default();
        // half of the runs record, from the start; one more checkpoint after a random commit
        let start = (run % 2 == 0).then(|| ds.checkpoint(Some("start")));
        let mut states = vec![dump(&ds)];
        let mut later = None;
        for step in 0..12 {
            if step == random(12) && start.is_some() && later.is_none() {
                later = Some((ds.checkpoint(None), states.len() - 1));
            }
            let before = dump(&ds);
            let mut new = model.clone();
            new.lost.clear();
            let mut t = ds.edit();
            for _ in 0..random(12) {
                let pick = |m: &Naive, class: usize, r: usize| {
                    let of: Vec<_> = m.objects.iter().filter(|o| *o.1 == class).collect();
                    (!of.is_empty()).then(|| *of[r % of.len()].0)
                };
                match random(10) {
                    0..4 => {
                        let c = random(CLASSES.len());
                        // few identifiers, so that they are used again
                        let iri = format!("_{c}_{}", random(6));
                        match t.create(n.class(CLASSES[c]), Some(&iri)) {
                            Ok(o) => assert!(new.objects.insert(o, c).is_none()),
                            Err(EditError::AlreadyExists(_)) => {}
                            Err(e) => panic!("{e}"),
                        }
                    }
                    4..9 => {
                        let a = random(6);
                        let (end, _, _, inverse, _) = association(a);
                        let class = |e: &str| {
                            let c = e.split('.').next().unwrap();
                            CLASSES.iter().position(|x| *x == c).unwrap()
                        };
                        let (r, s) = (random(99), random(99));
                        let (Some(from), Some(to)) =
                            (pick(&new, class(end), r), pick(&new, class(inverse), s))
                        else {
                            continue;
                        };
                        let (o, e, to_) = match random(2) {
                            0 => (from, n.end(end), to),
                            _ => (to, n.end(inverse), from),
                        };
                        if random(4) == 0 {
                            let had = new.links.contains(&(from, a, to));
                            assert_eq!(t.unlink(o, e, to_).unwrap(), had);
                            new.remove((from, a, to));
                        } else {
                            t.link(o, e, to_).unwrap();
                            new.link(from, a, to);
                        }
                    }
                    _ => {
                        let Some(o) = pick(&new, random(CLASSES.len()), random(99)) else {
                            continue;
                        };
                        let (mode, cascade) = match random(2) {
                            0 => (DeleteMode::Refuse, false),
                            _ => (DeleteMode::Cascade, true),
                        };
                        let dry = t.dataset().deletion(&[o], mode);
                        assert_eq!(t.delete(&[o], mode), dry);
                        new.delete(o, cascade);
                    }
                }
                if random(5) == 0 {
                    t.dataset();
                }
            }
            if random(4) == 0 {
                drop(t);
                assert_eq!(before, dump(&ds));
            } else if t.commit_with(&format!("step {step}")).is_ok() {
                assert!(new.is_valid());
                model = new;
                committed += 1;
                states.push(dump(&ds));
            } else {
                assert!(!new.is_valid());
                assert_eq!(before, dump(&ds));
                refused += 1;
            }
            if random(3) == 0 {
                ds = rebuilt(ds);
            }
            let objects: BTreeSet<_> = ds.objects().map(|o| o.id()).collect();
            assert!(objects.iter().eq(model.objects.keys()));
            let mut links = BTreeSet::new();
            for o in ds.objects() {
                for a in 0..6 {
                    let to = o.targets(n.end(association(a).0));
                    links.extend(to.map(|t| (o.id(), a, t.id())));
                }
            }
            assert_eq!(links, model.links);
        }
        let Some(start) = start else {
            assert_eq!(ds.undo().unwrap(), None);
            assert!(ds.journal().commits().is_empty());
            rebuilt(ds);
            continue;
        };
        let end = dump(&ds);
        let history: Vec<_> = ds.history(start).unwrap().collect();
        assert_eq!(history.len(), states.len() - 1);
        assert!(
            history
                .iter()
                .all(|c| c.message.as_deref().unwrap().starts_with("step"))
        );
        // the net effect, from the start, on another dataset
        let net = ds.changes_since(start).unwrap();
        let mut copy = n.dataset(&["EQ", "SSH", "SV"]);
        let mut t = copy.edit();
        let iris: Vec<String> = (0..ds.object_count() as u32)
            .map(|i| ds.object_by_id(ObjectId::from_index(i)).iri())
            .collect();
        let iri = |o: ObjectId| iris[o.index()].clone();
        replay(&mut t, &net, &iri, Some(&ds));
        t.commit().unwrap();
        assert_eq!(objects_part(&copy), objects_part(&ds));
        // and from a later checkpoint, on the state there
        if let Some((cp, at)) = later {
            let end_objects = objects_part(&ds);
            let forward = ds.changes_since(cp).unwrap();
            ds.undo_to(cp).unwrap();
            assert_eq!(dump(&ds), states[at]);
            assert!(ds.changes_since(cp).unwrap().is_empty());
            let mut t = ds.edit();
            replay(&mut t, &forward, &iri, None);
            assert_eq!(objects_part(t.dataset()), end_objects);
            drop(t);
            assert_eq!(dump(&ds), states[at]);
            // now the checkpoint is ahead: the net effect leads back from it
            ds.undo_to(start).unwrap();
            assert_eq!(dump(&ds), states[0]);
            let back = ds.changes_since(cp).unwrap();
            let start_objects = objects_part(&ds);
            ds.undo_to(cp).unwrap();
            assert_eq!(dump(&ds), states[at]);
            let mut t = ds.edit();
            replay(&mut t, &back, &iri, None);
            assert_eq!(objects_part(t.dataset()), start_objects);
            drop(t);
            while ds.redo().unwrap().is_some() {}
            assert_eq!(dump(&ds), end);
        }
        // undo and redo at random, then all the way back and forth
        let mut at = states.len() - 1;
        for _ in 0..random(20) {
            if random(2) == 0 {
                if ds.undo().unwrap().is_some() {
                    at -= 1;
                    undone += 1;
                }
            } else if ds.redo().unwrap().is_some() {
                at += 1;
            }
            assert_eq!(dump(&ds), states[at]);
            if random(4) == 0 {
                ds = rebuilt(ds);
            }
        }
        while ds.undo().unwrap().is_some() {
            at -= 1;
            assert_eq!(dump(&ds), states[at]);
        }
        assert_eq!(at, 0);
        while ds.redo().unwrap().is_some() {
            at += 1;
            assert_eq!(dump(&ds), states[at]);
        }
        assert_eq!(dump(&ds), end);
        rebuilt(ds);
    }
    assert!(committed > 300 && refused > 100, "{committed} {refused}");
    assert!(undone > 300, "{undone}");
}
