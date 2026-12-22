// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Names, columns, links and shared models, on small files.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare::binding::{Change, Model, ModelError, NewValue};
use cimhare::columns::{self, Values};
use cimhare::io::{Input, ReadOptions};
use cimhare::meta::*;
use cimhare::names::{self, NameError};
use cimhare::store::*;
use std::sync::Arc;

const NS: &str = "http://example.org/cim#";

fn set() -> Arc<ProfileSet> {
    let f = |name: &str, data: &str| Source::Bytes {
        name: name.into(),
        data: data.into(),
    };
    // gives the compound a part: `Address.name`, inherited
    let parent = r##"rdf:about="#Address"><rdfs:subClassOf rdf:resource="#Thing"/>"##;
    let eq = include_str!("../../../tests/data/rdfs/new-eq.rdf");
    let eq = eq.replace(r##"rdf:about="#Address">"##, parent);
    let sources = [
        f("eq", &eq),
        f("ssh", include_str!("../../../tests/data/rdfs/old-ssh.rdf")),
    ];
    Registry::new().load("test", &sources).unwrap().0
}
fn input(name: &str, body: &str) -> Input {
    let data = format!(
        r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{NS}" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
        <md:FullModel rdf:about="urn:uuid:{name}"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>{body}</rdf:RDF>"##
    );
    Input::Bytes {
        name: name.into(),
        data: data.into(),
    }
}
fn model() -> Model {
    let a = r##"
      <c:Line rdf:ID="_1"><c:Line.r>1.5</c:Line.r><c:Thing.name>één</c:Thing.name><x:Thing.color rdf:resource="http://example.org/cim#Color.red"/></c:Line>
      <c:Line rdf:ID="_2"><c:Line.r>abc</c:Line.r><c:Line.address><c:Address><c:Thing.name>street</c:Thing.name></c:Address></c:Line.address></c:Line>
      <c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_1"/></c:Pin>"##;
    let b = r##"
      <c:Pin rdf:ID="_q"><c:Pin.Line rdf:resource="#_2"/></c:Pin>
      <c:Pin rdf:ID="_r"><c:Pin.Line rdf:resource="#_1"/><c:Thing.name>pin</c:Thing.name></c:Pin>
      <c:Pin rdf:ID="_s"><c:Pin.Line rdf:resource="#_gone"/></c:Pin>"##;
    let inputs = [input("a", a), input("b", b)];
    Model::read(&[set()], &inputs, &ReadOptions::default()).unwrap()
}
fn ids(ds: &Dataset, names: &[&str]) -> Vec<ObjectId> {
    names.iter().map(|n| ds.object(n).unwrap().id()).collect()
}
fn texts(v: &Values) -> Vec<&str> {
    let Values::Text { offsets, bytes } = v else {
        panic!("{v:?}")
    };
    let range = |w: &[i64]| w[0] as usize..w[1] as usize;
    offsets
        .windows(2)
        .map(|w| std::str::from_utf8(&bytes[range(w)]).unwrap())
        .collect()
}
fn valid(c: &columns::Column, n: usize) -> Vec<bool> {
    (0..n).map(|i| c.is_valid(i)).collect()
}

#[test]
fn names() {
    let set = set();
    let line = names::class(&set, "Line").unwrap();
    assert_eq!(
        names::class(&set, &format!("{NS}Line")).unwrap().id(),
        line.id()
    );
    let r = names::property(line, "r").unwrap();
    for n in ["Line.r", "http://example.org/cim#Line.r"] {
        assert_eq!(names::property(line, n).unwrap(), r);
    }
    assert_eq!(names::short(names::iri(&set, r)), "r");
    // inherited, also from another namespace
    for n in [
        "name",
        "Thing.name",
        "color",
        "http://example.org/ext#Thing.color",
    ] {
        names::property(line, n).unwrap();
    }
    let similar = |e| match e {
        NameError::Unknown { similar, .. } => similar,
        e => panic!("{e}"),
    };
    assert_eq!(similar(names::class(&set, "line ").unwrap_err()), ["Line"]);
    let e = names::property(line, "nmae").unwrap_err();
    assert_eq!(e.to_string(), "Line has no \"nmae\"; similar: name");
    assert!(similar(names::property(line, "voltage").unwrap_err()).is_empty());
}

#[test]
fn columns() {
    let m = model();
    m.with(|ds, _| {
        let rows = ids(ds, &["_2", "_1", "_gone"]);
        let paths = [
            "r",
            "name",
            "color",
            "address/name",
            "http://example.org/cim#Line.address/name",
        ];
        let c = columns::read(ds, None, &rows, &paths).unwrap();
        let Values::Float(r) = &c[0].values else {
            panic!()
        };
        assert!(r[0].is_nan() && r[1] == 1.5 && r[2].is_nan());
        assert_eq!(
            (valid(&c[0], 3), c[0].invalid),
            (vec![false, true, false], 1)
        );
        assert_eq!(texts(&c[1].values), ["", "één", ""]);
        assert_eq!(valid(&c[1], 3), [false, true, false]);
        let Values::Literal(color) = &c[2].values else {
            panic!()
        };
        let red = color[1].map(|l| ds.profile_set().literal(l).local_name());
        assert_eq!((color[0], red), (None, Some("Color.red")));
        assert_eq!(texts(&c[3].values), ["street", "", ""]);
        assert_eq!(texts(&c[4].values), ["street", "", ""]);

        // through an association; `_gone` is a target, but nothing describes it
        let pins = ids(ds, &["_p", "_q", "_r", "_s"]);
        let c = columns::read(ds, None, &pins, &["Line/name", "Pin.Line", "name"]).unwrap();
        assert_eq!(texts(&c[0].values), ["één", "", "één", ""]);
        let Values::Object(o) = &c[1].values else {
            panic!()
        };
        let want: Vec<_> = ids(ds, &["_1", "_2", "_1", "_gone"])
            .into_iter()
            .map(Some)
            .collect();
        assert_eq!(*o, want);
        assert_eq!(texts(&c[2].values), ["", "", "pin", ""]);

        // different classes: what one does not have is missing
        let mixed = ids(ds, &["_1", "_p"]);
        let c = columns::read(ds, None, &mixed, &["r"]).unwrap();
        assert_eq!(valid(&c[0], 2), [true, false]);
        // a property of a subclass, with the class of the list
        let thing = names::class(ds.profile_set(), "Thing").unwrap().id();
        let c = columns::read(ds, Some(thing), &mixed, &["r"]).unwrap();
        assert_eq!(valid(&c[0], 2), [true, false]);
        // no rows
        let c = columns::read(ds, None, &[], &["r", "name"]).unwrap();
        assert_eq!(c[0].values, Values::Float(vec![]));
        assert_eq!(
            c[1].values,
            Values::Text {
                offsets: vec![0],
                bytes: vec![]
            }
        );
    })
    .unwrap();
}

#[test]
fn paths_that_do_not_work() {
    let m = model();
    m.with(|ds, _| {
        let rows = ids(ds, &["_1"]);
        let fail = |p: &str| columns::read(ds, None, &rows, &[p]).unwrap_err();
        assert!(matches!(fail("Pins/name"), NameError::Many { .. }));
        assert!(matches!(fail("Pins"), NameError::Many { .. }));
        assert!(matches!(fail("address"), NameError::WrongKind { .. }));
        assert!(matches!(fail("r/name"), NameError::WrongKind { .. }));
        for p in [
            "",
            "/",
            "r/",
            "/r",
            "x",
            "address/r",
            "http://example.org/cim#nothing/r",
        ] {
            let e = fail(p);
            assert!(
                matches!(e, NameError::Unknown { .. } | NameError::WrongKind { .. }),
                "{p}: {e}"
            );
        }
    })
    .unwrap();
}

#[test]
fn links() {
    let m = model();
    m.with(|ds, _| {
        let lines = ids(ds, &["_2", "_1", "_gone"]);
        let l = columns::follow(ds, None, &lines, "Pins").unwrap();
        assert_eq!(l.sources, [0, 1, 1, 2]);
        let mut to_1 = l.targets[1..3].to_vec();
        to_1.sort();
        let mut want = ids(ds, &["_p", "_r"]);
        want.sort();
        assert_eq!(to_1, want);
        assert_eq!(
            l.class,
            Some(names::class(ds.profile_set(), "Pin").unwrap().id())
        );
        assert!(matches!(
            columns::follow(ds, None, &lines, "r"),
            Err(NameError::WrongKind { .. })
        ));
    })
    .unwrap();
}

fn change(m: &Model, object: &str, name: &str, value: NewValue) -> Change {
    m.with(|ds, _| {
        let object = ds.object(object).unwrap().id();
        Change::Set {
            object,
            attribute: cimhare::binding::attribute_of(ds, object, name).unwrap(),
            value: Some(value),
            instance: None,
        }
    })
    .unwrap()
}
fn r(m: &Model, o: &str) -> Option<String> {
    let get = |ds: &Dataset| {
        let o = ds.object(o).unwrap();
        let a = cimhare::binding::attribute_of(ds, o.id(), "r").unwrap();
        o.get(a).map(|v| format!("{v:?}"))
    };
    m.with(|ds, _| get(ds)).unwrap()
}

#[test]
fn changes_are_all_or_nothing() {
    let m = model();
    let good = change(&m, "_1", "r", NewValue::Integer(2));
    let bad = change(&m, "_2", "r", NewValue::Text("x".into()));
    assert!(matches!(
        m.apply(&[good.clone(), bad]),
        Err(ModelError::Edit(_))
    ));
    assert_eq!(r(&m, "_1").as_deref(), Some("Float(1.5)"));
    m.check(std::slice::from_ref(&good)).unwrap();
    assert_eq!(r(&m, "_1").as_deref(), Some("Float(1.5)"));
    m.apply(std::slice::from_ref(&good)).unwrap();
    assert_eq!(r(&m, "_1").as_deref(), Some("Float(2.0)"));
    let Change::Set {
        object, attribute, ..
    } = good
    else {
        panic!()
    };
    let gone = Change::Set {
        object,
        attribute,
        value: None,
        instance: None,
    };
    m.apply(&[gone]).unwrap();
    assert_eq!(r(&m, "_1"), None);
    // a literal by name
    m.apply(&[change(
        &m,
        "_1",
        "color",
        NewValue::Text("Color.blue".into()),
    )])
    .unwrap();
    let wrong = change(&m, "_1", "color", NewValue::Text("Color.green".into()));
    assert!(m.apply(&[wrong]).is_err());
}

#[test]
fn files_can_be_added_and_a_failure_changes_nothing() {
    let m = model();
    let count = || m.with(|ds, _| ds.objects().count()).unwrap();
    let before = count();
    let bad = Input::Bytes {
        name: "bad.xml".into(),
        data: b"<rdf:RDF".to_vec(),
    };
    assert!(m.add(&[bad], &ReadOptions::default()).is_err());
    assert_eq!(count(), before);
    let more = input("c", r##"<c:Line rdf:ID="_gone"/>"##);
    m.add(&[more], &ReadOptions::default()).unwrap();
    assert_eq!(count(), before + 1);
}

/// Readers must always see `r` of both lines from the same edit.
#[test]
fn readers_see_whole_edits() {
    let m = model();
    let both = |x: f64| ["_1", "_2"].map(|o| change(&m, o, "r", NewValue::Float(x)));
    m.apply(&both(0.0)).unwrap();
    let steps: Vec<_> = (1..200).map(|i| both(f64::from(i))).collect();
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..500 {
                    m.with(|ds, _| {
                        let rows = ids(ds, &["_1", "_2"]);
                        let c = columns::read(ds, None, &rows, &["r"]).unwrap();
                        let Values::Float(v) = &c[0].values else {
                            panic!()
                        };
                        assert_eq!(v[0], v[1]);
                    })
                    .unwrap();
                }
            });
        }
        for c in &steps {
            m.apply(c).unwrap();
        }
    });
    assert_eq!(r(&m, "_2").as_deref(), Some("Float(199.0)"));
}

#[test]
fn journal_and_listeners() {
    use cimhare::binding::{Event, EventKind};
    use std::sync::Mutex;
    let m = Arc::new(model());
    /// Kind, commit, message and number of changes of each event heard.
    type Heard = Vec<(EventKind, u64, Option<String>, usize)>;
    let heard: Arc<Mutex<Heard>> = Arc::default();
    let h = Arc::clone(&heard);
    let id = m
        .subscribe(move |m, e: &Event| {
            h.lock()
                .unwrap()
                .push((e.kind, e.number, e.message.clone(), e.ops.len()));
            // a listener that edits: its commit comes after this one has reached every listener
            if e.message.as_deref() == Some("first") {
                let c = change(m, "_2", "r", NewValue::Float(4.0));
                m.apply_with(&[c], Some("from a listener")).unwrap();
            }
        })
        .unwrap();
    let h2 = Arc::clone(&heard);
    let second = m
        .subscribe(move |_, e: &Event| h2.lock().unwrap().push((e.kind, e.number, None, 0)))
        .unwrap();
    // without a checkpoint, listeners still hear of each commit
    let c = change(&m, "_1", "r", NewValue::Float(3.0));
    m.apply_with(&[c], Some("first")).unwrap();
    assert_eq!(
        *heard.lock().unwrap(),
        [
            (EventKind::Commit, 1, Some("first".into()), 1),
            (EventKind::Commit, 1, None, 0),
            (EventKind::Commit, 2, Some("from a listener".into()), 1),
            (EventKind::Commit, 2, None, 0),
        ]
    );
    assert_eq!(r(&m, "_2").as_deref(), Some("Float(4.0)"));
    assert_eq!(m.undo().unwrap(), None);
    m.unsubscribe(second).unwrap();
    heard.lock().unwrap().clear();

    let cp = m.checkpoint(Some("here")).unwrap();
    let c = change(&m, "_1", "r", NewValue::Float(5.0));
    m.apply_with(&[c], Some("five")).unwrap();
    // a recorded load
    let more = input(
        "c",
        r##"<c:Line rdf:ID="_new"><c:Line.r>1</c:Line.r></c:Line>"##,
    );
    let record = ReadOptions {
        record: true,
        ..ReadOptions::default()
    };
    m.add(&[more], &record).unwrap();
    let history = m.history(cp).unwrap();
    let messages: Vec<_> = history.iter().map(|e| e.message.as_deref()).collect();
    assert_eq!(messages, [Some("five"), None]);
    assert_eq!(history[1].commit, CommitKind::Load);
    assert_eq!(m.changes_since(cp).unwrap().0.len(), 4); // r, the file, the line, its r
    let steps = m.undo_to(cp).unwrap();
    assert_eq!(steps, [Step::Undo(4), Step::Undo(3)]);
    assert_eq!(r(&m, "_1").as_deref(), Some("Float(3.0)"));
    assert!(m.with(|ds, _| ds.object("_new").is_none()).unwrap());
    let heard_now: Vec<_> = heard.lock().unwrap().iter().map(|h| (h.0, h.1)).collect();
    assert_eq!(
        heard_now,
        [
            (EventKind::Commit, 3),
            (EventKind::Commit, 4),
            (EventKind::Undo, 4),
            (EventKind::Undo, 3),
        ]
    );
    assert_eq!(m.redo().unwrap(), Some(3));
    m.release(cp).unwrap();
    assert!(m.checkpoints().unwrap().is_empty());
    assert!(matches!(
        m.history(cp),
        Err(ModelError::Edit(EditError::NoCheckpoint))
    ));
    m.unsubscribe(id).unwrap();
}
