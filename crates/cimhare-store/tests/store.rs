// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Behaviour on small hand-made models.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_meta::*;
use cimhare_store::*;
use std::sync::Arc;

const NS: &str = "http://example.org/cim#";

fn profiles() -> Arc<ProfileSet> {
    let f = |name: &str, data: &str| Source::Bytes {
        name: name.into(),
        data: data.as_bytes().to_vec(),
    };
    let files = [
        f("eq", include_str!("../../../tests/data/rdfs/new-eq.rdf")),
        f("ssh", include_str!("../../../tests/data/rdfs/old-ssh.rdf")),
    ];
    Registry::new().load("test", &files).unwrap().0
}
fn class(p: &ProfileSet, n: &str) -> ClassId {
    p.class_by_iri(&format!("{NS}{n}")).unwrap().id()
}
fn attr(p: &ProfileSet, n: &str) -> AttrId {
    let iri = if n == "Thing.color" {
        format!("http://example.org/ext#{n}")
    } else {
        format!("{NS}{n}")
    };
    match p.property_by_iri(&iri) {
        Some(PropertyId::Attribute(a)) => a,
        x => panic!("{n}: {x:?}"),
    }
}
fn end(p: &ProfileSet, n: &str) -> EndId {
    match p.property_by_iri(&format!("{NS}{n}")) {
        Some(PropertyId::End(e)) => e,
        x => panic!("{n}: {x:?}"),
    }
}
fn builder(p: &Arc<ProfileSet>, profile: &str) -> InstanceBuilder {
    let profiles = p.profiles_by_keyword(profile).map(|p| p.id()).collect();
    InstanceBuilder::new(
        Arc::clone(p),
        InstanceInfo {
            name: profile.into(),
            profiles,
            ..InstanceInfo::default()
        },
    )
}
fn finish(p: &Arc<ProfileSet>, parts: Vec<InstanceBuilder>) -> (Dataset, Vec<Problem>) {
    let mut l = Loader::new(Arc::clone(p));
    for b in parts {
        l.add(b);
    }
    l.finish()
}
fn iris<'a>(i: impl Iterator<Item = Object<'a>>) -> Vec<String> {
    let mut v: Vec<_> = i.map(|o| o.iri()).collect();
    v.sort();
    v
}

/// EQ: a line with two pins, one of which is elsewhere. SSH: the name of the line.
fn small(p: &Arc<ProfileSet>) -> Dataset {
    let mut eq = builder(p, "EQ");
    let line = eq.object("_line", Spelling::Id, class(p, "Line"));
    assert!(eq.attribute(line, attr(p, "Line.r"), "1.50"));
    assert!(eq.attribute(line, attr(p, "Thing.color"), &format!("{NS}Color.blue")));
    assert!(eq.attribute(line, attr(p, "Thing.color"), &format!("{NS}Color.red")));
    for n in ["_p1", "_p2"] {
        let pin = eq.object(n, Spelling::Id, class(p, "Pin"));
        let to = eq.intern(if n == "_p1" { "#_line" } else { "#_elsewhere" });
        eq.reference(pin, end(p, "Pin.Line"), to);
    }
    let mut ssh = builder(p, "SSH");
    let line = ssh.object("#_line", Spelling::AboutFragment, class(p, "Line"));
    ssh.attribute(line, attr(p, "Thing.name"), "L1");
    let (ds, problems) = finish(p, vec![eq, ssh]);
    assert!(problems.is_empty(), "{problems:?}");
    ds
}

#[test]
fn merged_reads() {
    let p = profiles();
    let ds = small(&p);
    let line = ds.object("http://any/base#_line").unwrap();
    assert_eq!(line.class().unwrap().local_name(), "Line");
    assert_eq!(line.get(attr(&p, "Line.r")), Some(Value::Float(1.5)));
    assert_eq!(line.get(attr(&p, "Thing.name")), Some(Value::Text("L1")));
    assert_eq!(line.get(attr(&p, "Line.address")), None);
    assert_eq!(line.get_all(attr(&p, "Thing.color")).count(), 2);
    assert_eq!(
        line.fragments()
            .map(|f| f.instance().info().name.clone())
            .collect::<Vec<_>>(),
        ["EQ", "SSH"]
    );
    assert_eq!(
        line.fragments().map(|f| f.spelling()).collect::<Vec<_>>(),
        [Spelling::Id, Spelling::AboutFragment]
    );
    assert_eq!(
        ds.instances()
            .map(|i| i.tables().count())
            .collect::<Vec<_>>(),
        [2, 1]
    );
    assert_eq!(
        iris(ds.objects_of(class(&p, "Thing"))),
        ["_line", "_p1", "_p2"]
    );
    assert_eq!(iris(ds.objects_of(class(&p, "Line"))), ["_line"]);
    assert!(ds.object("#_nothing").is_none());
}

#[test]
fn navigation() {
    let p = profiles();
    let ds = small(&p);
    let (pins, to_line) = (end(&p, "Line.Pins"), end(&p, "Pin.Line"));
    let line = ds.object("_line").unwrap();
    assert_eq!(iris(line.targets(pins)), ["_p1"]);
    assert_eq!(line.target(pins).unwrap().iri(), "_p1");
    assert_eq!(line.targets(to_line).count(), 0);
    assert_eq!(
        ds.object("_p1").unwrap().target(to_line).unwrap().id(),
        line.id()
    );
    assert_eq!(
        line.referrers()
            .map(|(e, o)| (e, o.iri()))
            .collect::<Vec<_>>(),
        [(to_line, "_p1".into())]
    );
    // an object that nobody describes still knows who refers to it
    assert_eq!(iris(ds.unresolved()), ["_elsewhere"]);
    let gone = ds.object("_elsewhere").unwrap();
    assert!(!gone.is_resolved() && gone.class().is_none());
    assert_eq!(iris(gone.targets(pins)), ["_p2"]);
    assert_eq!(ds.objects().count(), 3);
}

#[test]
fn the_other_end_and_repeats() {
    let p = profiles();
    let (pins, to_line) = (end(&p, "Line.Pins"), end(&p, "Pin.Line"));
    // the same association written from both sides, and twice from one
    let part = || {
        let mut b = builder(&p, "EQ");
        let line = b.object("_line", Spelling::Id, class(&p, "Line"));
        let (p1, p2, l) = (b.intern("_p1"), b.intern("_p2"), b.intern("_line"));
        b.reference(line, pins, p1);
        b.reference(line, pins, p2);
        let pin = b.object("_p1", Spelling::Id, class(&p, "Pin"));
        b.reference(pin, to_line, l);
        b
    };
    let (ds, problems) = finish(&p, vec![part(), part()]);
    assert!(
        problems.iter().all(|p| p.kind == ProblemKind::DefinedTwice) && problems.len() == 2,
        "{problems:?}"
    );
    let o = |n: &str| ds.object(n).unwrap();
    assert_eq!(iris(o("_line").targets(pins)), ["_p1", "_p2"]);
    assert_eq!(iris(o("_p1").targets(to_line)), ["_line"]);
    assert_eq!(iris(o("_p2").targets(to_line)), ["_line"]);
    assert_eq!(ds.conflicts().count(), 0);
}

#[test]
fn columns() {
    let p = profiles();
    let mut b = builder(&p, "EQ");
    let n = 70; // more than one validity word
    for i in 0..n {
        let r = b.object(&format!("_l{i}"), Spelling::Id, class(&p, "Line"));
        if i % 3 != 0 {
            b.attribute(r, attr(&p, "Line.r"), &i.to_string());
        }
        if i == 68 {
            assert!(!b.attribute(r, attr(&p, "Line.r"), "inf"));
            b.attribute(r, attr(&p, "Thing.name"), "last");
        }
    }
    let (ds, _) = finish(&p, vec![b]);
    let t = ds.tables_of(class(&p, "Thing")).next().unwrap();
    assert_eq!(t.objects().len(), n);
    let r = t.column(PropertyId::Attribute(attr(&p, "Line.r"))).unwrap();
    let ColumnData::Float(v) = r.data() else {
        panic!()
    };
    assert_eq!((v.len(), r.validity().len(), r.is_full()), (n, 2, false));
    for (i, x) in v.iter().enumerate() {
        let valid = r.validity()[i / 64] >> (i % 64) & 1 == 1;
        assert_eq!(valid, i % 3 != 0);
        assert!(if valid { *x == i as f64 } else { x.is_nan() });
    }
    assert_eq!(
        r.extra_values().collect::<Vec<_>>(),
        [(68, Value::Invalid("inf"))]
    );
    let names = t
        .column(PropertyId::Attribute(attr(&p, "Thing.name")))
        .unwrap();
    let ColumnData::Text { indices, strings } = names.data() else {
        panic!()
    };
    let i = indices[68] as usize;
    assert_eq!(
        &strings.bytes[strings.offsets[i] as usize..strings.offsets[i + 1] as usize],
        b"last"
    );
    assert_eq!(indices.len(), n);
    assert!(
        t.column(PropertyId::Attribute(attr(&p, "Thing.color")))
            .is_none()
    );
    assert_eq!(t.fragment(1).object().iri(), "_l1");
}

#[test]
fn nothing_is_dropped() {
    let p = profiles();
    let mut b = builder(&p, "EQ");
    b.header(
        "http://h#created",
        StatementValue::Text {
            text: "now",
            datatype: None,
            language: None,
        },
    );
    let other = b.intern("_other");
    let line = b.object("_l", Spelling::AboutUrn, class(&p, "Line"));
    assert!(!b.attribute(
        line,
        attr(&p, "Thing.color"),
        "http://example.org/cim#Color.pink"
    ));
    assert!(!b.attribute(line, attr(&p, "Line.address"), "not a compound"));
    b.lang_text(line, attr(&p, "Thing.name"), "Linie", "de");
    let address = b.compound(line, attr(&p, "Line.address"));
    b.attribute(address, attr(&p, "Thing.name"), "Main street");
    b.undeclared(
        address,
        "http://v#zip",
        StatementValue::Text {
            text: "1000",
            datatype: None,
            language: None,
        },
    );
    let nested = StatementValue::Nested(vec![Statement {
        predicate: "http://v#a",
        value: StatementValue::Object(other),
    }]);
    b.undeclared(line, "http://v#note", nested.clone());
    let odd = b.unknown_object("_x", Spelling::Id, "http://v#Gadget");
    b.attribute(odd, attr(&p, "Thing.name"), "G");
    // something in front, so that all ids have to be translated
    let mut first = builder(&p, "SSH");
    for i in 0..50 {
        let r = first.object(&format!("_f{i}"), Spelling::Id, class(&p, "Line"));
        first.attribute(r, attr(&p, "Thing.name"), &format!("name {i}"));
        let c = first.compound(r, attr(&p, "Line.address"));
        first.attribute(c, attr(&p, "Thing.name"), "wrong");
    }
    let (ds, _) = finish(&p, vec![first, b]);

    let l = ds.object("_l").unwrap();
    let f = l.fragments().next().unwrap();
    assert_eq!(
        l.get(attr(&p, "Thing.color")),
        Some(Value::Invalid("http://example.org/cim#Color.pink"))
    );
    assert_eq!(
        l.get(attr(&p, "Thing.name")),
        Some(Value::LangText {
            text: "Linie",
            language: "de"
        })
    );
    let Some(Value::Compound(c)) = l.get(attr(&p, "Line.address")) else {
        panic!()
    };
    assert_eq!(c.class(), Some(class(&p, "Address")));
    assert_eq!(
        c.get(attr(&p, "Thing.name")),
        Some(Value::Text("Main street"))
    );
    assert_eq!(c.undeclared().next().unwrap().predicate, "http://v#zip");
    assert_eq!(
        l.get_all(attr(&p, "Line.address")).nth(1).unwrap().1,
        Value::Invalid("not a compound")
    );
    let notes: Vec<_> = f.undeclared().collect();
    let StatementValue::Nested(n) = &notes[0].value else {
        panic!()
    };
    assert_eq!(
        n[0].value,
        StatementValue::Object(ds.object("_other").unwrap().id())
    );
    let x = ds.object("_x").unwrap();
    assert!(x.class().is_none() && x.is_resolved());
    assert_eq!(x.fragments().next().unwrap().class_iri(), "http://v#Gadget");
    assert_eq!(x.get(attr(&p, "Thing.name")), Some(Value::Text("G")));
    assert_eq!(
        ds.instances()
            .nth(1)
            .unwrap()
            .header()
            .next()
            .unwrap()
            .predicate,
        "http://h#created"
    );
}

#[test]
fn header_only_instance_is_kept() {
    let p = profiles();
    let text = |t| StatementValue::Text {
        text: t,
        datatype: None,
        language: None,
    };
    let mut a = builder(&p, "EQ");
    a.header("http://h#a", text("one"));
    let mut b = builder(&p, "SSH");
    b.header("http://h#b", text("two"));
    let (ds, _) = finish(&p, vec![a, b]);
    let all: Vec<_> = ds
        .instances()
        .flat_map(|i| i.header())
        .map(|s| s.predicate.to_owned())
        .collect();
    assert_eq!(all, ["http://h#a", "http://h#b"]);
}

#[test]
fn one_object_with_several_classes() {
    let p = profiles();
    let mut b = builder(&p, "EQ");
    let t = b.object("_a", Spelling::Id, class(&p, "Thing"));
    let l = b.object("_a", Spelling::Id, class(&p, "Line"));
    assert_ne!(t, l);
    assert_eq!(b.object("_a", Spelling::Id, class(&p, "Thing")), t);
    assert_eq!(b.object("_a", Spelling::Id, class(&p, "Line")), l);
    let mut c = builder(&p, "SSH");
    c.object("_a", Spelling::AboutFragment, class(&p, "Pin"));
    let pin = c.object("_p", Spelling::Id, class(&p, "Pin"));
    let to = c.intern("_p");
    c.reference(pin, end(&p, "Pin.Line"), to);
    let (ds, problems) = finish(&p, vec![b, c]);
    assert_eq!(
        ds.object("_a").unwrap().class().unwrap().local_name(),
        "Line"
    );
    assert_eq!(iris(ds.objects_of(class(&p, "Thing"))), ["_a", "_p"]);
    let kinds: Vec<_> = problems
        .iter()
        .map(|p| (p.kind, p.instance.index()))
        .collect();
    assert_eq!(
        kinds,
        [
            (ProblemKind::ClassMismatch, 1),
            (ProblemKind::WrongTargetClass, 1)
        ]
    );
}

#[test]
fn conflicts() {
    let p = profiles();
    let part = |r: &str, name: &str, to: &str| {
        let mut b = builder(&p, "EQ");
        let l = b.object("_l", Spelling::AboutFragment, class(&p, "Line"));
        b.attribute(l, attr(&p, "Line.r"), r);
        b.attribute(l, attr(&p, "Thing.name"), name);
        let pin = b.object("_p", Spelling::AboutFragment, class(&p, "Pin"));
        let to = b.intern(to);
        b.reference(pin, end(&p, "Pin.Line"), to);
        b
    };
    let (ds, _) = finish(
        &p,
        vec![
            part("1.0", "a", "_l"),
            part("1", "b", "_m"),
            part("NaN", "a", "_l"),
        ],
    );
    let (r, name, to) = (
        PropertyId::Attribute(attr(&p, "Line.r")),
        PropertyId::Attribute(attr(&p, "Thing.name")),
        PropertyId::End(end(&p, "Pin.Line")),
    );
    let mut found: Vec<_> = ds
        .conflicts()
        .map(|c| (c.object.iri(), c.property, c.instances.len()))
        .collect();
    found.sort();
    let mut want = vec![
        ("_l".to_owned(), r, 3),
        ("_l".to_owned(), name, 3),
        ("_p".to_owned(), to, 3),
    ];
    want.sort();
    assert_eq!(found, want);
    // the first in load order wins, for references too
    assert_eq!(
        ds.object("_l").unwrap().get(attr(&p, "Thing.name")),
        Some(Value::Text("a"))
    );
    assert_eq!(
        ds.object("_p")
            .unwrap()
            .target(end(&p, "Pin.Line"))
            .unwrap()
            .iri(),
        "_l"
    );
    let (ds, _) = finish(&p, vec![part("NaN", "a", "_l"), part("NaN", "a", "_l")]);
    assert_eq!(ds.conflicts().count(), 0);
}

#[test]
fn extend_keeps_ids() {
    let p = profiles();
    let ds = small(&p);
    let before: Vec<_> = ds.objects().map(|o| (o.id(), o.iri())).collect();
    let mut late = builder(&p, "EQ");
    let l = late.object("_elsewhere", Spelling::Id, class(&p, "Pin")); // a line was expected
    late.attribute(l, attr(&p, "Thing.name"), "found");
    let mut loader = Loader::extend(ds);
    assert_eq!(loader.add(late).index(), 2);
    let (ds, problems) = loader.finish();
    for (id, iri) in before {
        assert_eq!(ds.object_by_id(id).iri(), iri);
    }
    assert_eq!(ds.unresolved().count(), 0);
    assert_eq!(
        ds.object("_line").unwrap().get(attr(&p, "Thing.name")),
        Some(Value::Text("L1"))
    );
    assert_eq!(
        ds.object("_elsewhere").unwrap().get(attr(&p, "Thing.name")),
        Some(Value::Text("found"))
    );
    // an old reference is wrong because of the new object
    assert_eq!(
        problems.iter().map(|p| p.kind).collect::<Vec<_>>(),
        [ProblemKind::WrongTargetClass]
    );
    let (_, problems) = Loader::extend(ds).finish();
    assert!(problems.is_empty());
}

#[test]
fn edits() {
    let p = profiles();
    let mut ds = small(&p);
    let (line, pin, gone) = (
        ds.object("_line").unwrap().id(),
        ds.object("_p1").unwrap().id(),
        ds.object("_elsewhere").unwrap().id(),
    );
    let (r, name, color, address) = (
        attr(&p, "Line.r"),
        attr(&p, "Thing.name"),
        attr(&p, "Thing.color"),
        attr(&p, "Line.address"),
    );
    let red = p.literal_by_iri(&format!("{NS}Color.red")).unwrap().id();

    // dropped transaction
    ds.edit().set(line, r, Value::Float(9.0)).unwrap();
    assert_eq!(ds.object_by_id(line).get(r), Some(Value::Float(1.5)));

    let mut t = ds.edit();
    t.set(line, r, Value::Float(2.0)).unwrap();
    t.set(line, color, Value::Literal(red)).unwrap(); // replaces two values
    t.set(line, name, Value::Text("new")).unwrap(); // only SSH has it
    t.set(pin, name, Value::Text("pin")).unwrap(); // only EQ describes the pin
    assert!(matches!(
        t.set(pin, r, Value::Float(1.0)),
        Err(EditError::NoSuchAttribute { .. })
    ));
    assert!(matches!(
        t.set(line, r, Value::Text("1")),
        Err(EditError::WrongType { .. })
    ));
    assert!(matches!(
        t.set(line, r, Value::Invalid("x")),
        Err(EditError::WrongType { .. })
    ));
    assert!(matches!(
        t.set(line, address, Value::Text("x")),
        Err(EditError::WrongType { .. })
    ));
    assert!(matches!(
        t.set(gone, name, Value::Text("x")),
        Err(EditError::NoSuchAttribute { .. })
    ));
    t.commit().unwrap();
    let l = ds.object_by_id(line);
    assert_eq!(l.get(r), Some(Value::Float(2.0)));
    assert_eq!(
        l.get_all(color).map(|v| v.1).collect::<Vec<_>>(),
        [Value::Literal(red)]
    );
    assert_eq!(
        l.get_all(name)
            .map(|v| (v.0.index(), v.1))
            .collect::<Vec<_>>(),
        [(1, Value::Text("new"))]
    );
    assert_eq!(ds.object_by_id(pin).get(name), Some(Value::Text("pin")));

    // both profiles own the name, so without a value there is a choice
    let (eq, ssh) = (
        ds.instances().next().unwrap().id(),
        ds.instances().nth(1).unwrap().id(),
    );
    let mut t = ds.edit();
    t.set(line, name, Value::Text("ignored")).unwrap();
    assert!(t.unset(line, name));
    t.commit().unwrap();
    assert_eq!(ds.object_by_id(line).get(name), None);
    let mut t = ds.edit();
    assert!(!t.unset(line, name));
    match t.set(line, name, Value::Text("x")) {
        Err(EditError::ChooseInstance { candidates, .. }) => assert_eq!(candidates, [eq, ssh]),
        x => panic!("{x:?}"),
    }
    t.set_in(eq, line, name, Value::Text("x")).unwrap();
    // SSH does not describe the pin yet
    t.set_in(ssh, pin, name, Value::Text("x")).unwrap();
    t.commit().unwrap();
    assert_eq!(
        ds.object_by_id(line)
            .get_all(name)
            .map(|v| v.0)
            .collect::<Vec<_>>(),
        [eq]
    );
    let pin = ds.object_by_id(pin);
    let names = pin.get_all(name).map(|v| v.0).collect::<Vec<_>>();
    assert_eq!(names, [eq, ssh]);
    let columns = ds
        .instances()
        .nth(1)
        .unwrap()
        .tables()
        .next()
        .unwrap()
        .columns()
        .count();
    assert_eq!(columns, 0);
}

#[test]
fn threads() {
    fn shared<T: Send + Sync>(_: &T) {}
    fn sent<T: Send>(_: &T) {}
    let p = profiles();
    shared(&small(&p));
    sent(&builder(&p, "EQ"));
}

/// Random loads, extensions and edits, compared with a plain list of (instance, object, attribute,
/// value) and (instance, source, target).
#[test]
fn random_operations_match_a_naive_model() {
    let p = profiles();
    let (r, name, to_line, pins) = (
        attr(&p, "Line.r"),
        attr(&p, "Thing.name"),
        end(&p, "Pin.Line"),
        end(&p, "Line.Pins"),
    );
    let mut x = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = move |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 8) % n
    };
    for _ in 0..300 {
        let mut values: Vec<(usize, String, AttrId, String)> = vec![];
        let mut refs: Vec<(String, String)> = vec![];
        let mut ds: Option<Dataset> = None;
        let mut loaded = 0;
        for _ in 0..1 + random(3) {
            let mut loader = ds
                .take()
                .map_or_else(|| Loader::new(Arc::clone(&p)), Loader::extend);
            for _ in 0..random(4) {
                let mut b = builder(&p, "EQ");
                for _ in 0..random(90) {
                    let n = random(40);
                    // lines are even, pins are odd
                    let (o, c) = (format!("_{n}"), if n % 2 == 0 { "Line" } else { "Pin" });
                    let row = b.object(&o, Spelling::AboutFragment, class(&p, c));
                    if random(2) == 0 {
                        let t = format!("t{}", random(9));
                        b.attribute(row, name, &t);
                        values.push((loaded, o.clone(), name, t));
                    }
                    if n % 2 == 0 && random(2) == 0 {
                        let v = random(5).to_string();
                        b.attribute(row, r, &v);
                        values.push((loaded, o.clone(), r, v));
                    }
                    if random(3) == 0 {
                        let other = format!("_{}", random(25) * 2 + 1 - n % 2);
                        let id = b.intern(&other);
                        b.reference(row, if n % 2 == 0 { pins } else { to_line }, id);
                        refs.push(if n % 2 == 0 { (other, o) } else { (o, other) });
                    }
                }
                assert_eq!(loader.add(b).index(), loaded);
                loaded += 1;
            }
            let (mut d, problems) = loader.finish();
            assert!(problems.is_empty(), "{problems:?}");
            let objects: Vec<_> = d.objects().map(|o| (o.id(), o.iri())).collect();
            let mut t = d.edit();
            for _ in 0..random(12) {
                let Some((id, iri)) = objects.get(random(40) as usize) else {
                    continue;
                };
                let had = values.iter().any(|v| v.1 == *iri && v.2 == name);
                let text = format!("new{}", random(5));
                if random(3) == 0 {
                    t.unset(*id, name);
                    values.retain(|v| v.1 != *iri || v.2 != name);
                } else if had && t.set(*id, name, Value::Text(&text)).is_ok() {
                    let mut places: Vec<usize> = values
                        .iter()
                        .filter(|v| v.1 == *iri && v.2 == name)
                        .map(|v| v.0)
                        .collect();
                    places.dedup();
                    values.retain(|v| v.1 != *iri || v.2 != name);
                    values.extend(
                        places
                            .into_iter()
                            .map(|i| (i, iri.clone(), name, text.clone())),
                    );
                }
            }
            t.commit().unwrap();
            ds = Some(d);
        }
        let ds = ds.unwrap();
        let mut got = vec![];
        for o in ds.objects() {
            for a in [r, name] {
                got.extend(o.get_all(a).map(|(i, v)| match v {
                    Value::Float(f) => (i.index(), o.iri(), a, f.to_string()),
                    Value::Text(t) => (i.index(), o.iri(), a, t.to_owned()),
                    v => panic!("{v:?}"),
                }));
            }
        }
        got.sort();
        values.sort();
        assert_eq!(got, values);
        for o in ds.objects().chain(ds.unresolved()) {
            let mut lines: Vec<_> = refs
                .iter()
                .filter(|f| f.0 == o.iri())
                .map(|f| f.1.clone())
                .collect();
            let mut of_line: Vec<_> = refs
                .iter()
                .filter(|f| f.1 == o.iri())
                .map(|f| f.0.clone())
                .collect();
            for v in [&mut lines, &mut of_line] {
                v.sort();
                v.dedup();
            }
            assert_eq!(
                (iris(o.targets(to_line)), iris(o.targets(pins))),
                (lines, of_line)
            );
        }
    }
}

#[test]
fn roughly_known_target_is_not_a_problem() {
    let p = profiles();
    let mut b = builder(&p, "EQ");
    let pin = b.object("_p", Spelling::Id, class(&p, "Pin"));
    let to = b.intern("_t");
    b.reference(pin, end(&p, "Pin.Line"), to);
    b.object("_t", Spelling::AboutFragment, class(&p, "Thing")); // may be a line
    let (_, problems) = finish(&p, vec![b]);
    assert!(problems.is_empty(), "{problems:?}");
}
