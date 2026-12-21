// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Turtle and TriG on small files.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_io::*;
use cimhare_meta::*;
use cimhare_store::*;

const NS: &str = "http://example.org/cim#";
const FORMS: &str = include_str!("../../../tests/data/ttl/forms.trig");

fn registry() -> Registry {
    let mut r = Registry::new();
    let data = include_bytes!("../../../tests/data/rdfs/new-eq.rdf").to_vec();
    r.load(
        "test",
        &[Source::Bytes {
            name: "eq".into(),
            data,
        }],
    )
    .unwrap();
    r
}
fn options() -> ReadOptions {
    ReadOptions {
        profile_set: Some("test".into()),
        ..ReadOptions::default()
    }
}
fn load(name: &str, data: &[u8]) -> Loaded {
    let input = Input::Bytes {
        name: name.into(),
        data: data.to_vec(),
    };
    read(&registry(), &[input], &options()).unwrap()
}
fn text(ds: &Dataset, i: InstanceId, format: Format, style: Style) -> String {
    let mut out = vec![];
    let o = WriteOptions {
        format,
        style,
        ..WriteOptions::default()
    };
    write_instance(ds, i, &mut out, &o).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn named_graphs_are_instances() {
    let l = load("forms.trig", FORMS.as_bytes());
    let ds = &l.dataset;
    let names: Vec<_> = ds.instances().map(|i| i.info().name.clone()).collect();
    assert_eq!(names, ["forms-1.trig", "forms-2.trig"]);
    let first = ds.instances().next().unwrap();
    let h = Header::of(first).unwrap();
    assert_eq!(h.id, "urn:uuid:aaaaaaaa-56ba-4979-b8de-064025a6b4da");
    assert_eq!(h.profiles, ["http://example.org/EQ/1.2"]);
    assert_eq!(h.scenario_time, Some("2022-06-16T23:30:00Z"));
    assert_eq!(h.version, Some("1"));
    let second = ds.instances().nth(1).unwrap();
    assert!(second.info().model.is_none());
    let s = ds.profile_set();
    let Some(PropertyId::Attribute(r)) = s.property_by_iri(&format!("{NS}Line.r")) else {
        panic!()
    };
    let line = ds
        .object("urn:uuid:17086487-56ba-4979-b8de-064025a6b4da")
        .unwrap();
    assert_eq!(line.get(r), Some(Value::Float(1.5)));
    // `#_b` and its link
    let pin = ds.object("#_b").unwrap();
    assert_eq!(pin.class().unwrap().iri(), format!("{NS}Pin"));
    assert_eq!(line.fragments().count(), 1);
    // the blank node is an object of its own, with a new identifier and a warning
    assert!(
        l.warnings
            .iter()
            .any(|w| w.kind == WarningKind::NoIdentifier)
    );
    assert_eq!(ds.objects().count(), 4);
}

#[test]
fn written_again_the_same() {
    let l = load("forms.trig", FORMS.as_bytes());
    for i in l.dataset.instances() {
        for format in [Format::TriG, Format::Turtle, Format::CimXml] {
            for style in [Style::Source, Style::Canonical] {
                let t = text(&l.dataset, i.id(), format, style);
                let name = format!("x.{}", format.extensions()[0]);
                let again = load(&name, t.as_bytes());
                let j = again.dataset.instances().next().unwrap().id();
                assert_eq!(
                    text(&again.dataset, j, format, style),
                    t,
                    "{format:?} {style:?}"
                );
            }
        }
    }
    let t = text(
        &l.dataset,
        l.dataset.instances().next().unwrap().id(),
        Format::TriG,
        Style::Source,
    );
    assert!(
        t.starts_with("PREFIX c: <http://example.org/cim#>\n"),
        "{t}"
    );
    assert!(
        t.contains("<urn:uuid:aaaaaaaa-56ba-4979-b8de-064025a6b4da> {\n"),
        "{t}"
    );
    assert!(t.contains("rdf:type dcat:Dataset"), "{t}");
    assert!(t.contains("c:Line.r \"1.5\"^^xsd:float"), "{t}");
    assert!(t.contains("c:Thing.name \"a \\\"line\\\"\\n\""), "{t}");
    assert!(
        t.contains("dct:temporal [ rdf:type dct:PeriodOfTime ; dcat:startDate"),
        "{t}"
    );
}

#[test]
fn found_by_content() {
    for (start, format) in [
        ("@prefix c: <x#> .", Some(Format::TriG)),
        ("PREFIX c: <x#>", Some(Format::TriG)),
        ("# comment", Some(Format::TriG)),
        ("<urn:uuid:a> <x:p> 1 .", Some(Format::TriG)),
        ("<http://x/a> <x:p> 1 .", Some(Format::TriG)),
        ("<?xml version=\"1.0\"?>", Some(Format::CimXml)),
        ("<rdf:RDF xmlns:rdf=\"x\">", Some(Format::CimXml)),
        ("<rdf:RDF>", Some(Format::CimXml)),
        ("hello", None),
    ] {
        assert_eq!(Format::detect("data", start.as_bytes()), format, "{start}");
    }
    assert_eq!(Format::detect("a.ttl", b""), Some(Format::Turtle));
    assert_eq!(Format::detect("a.nt", b""), Some(Format::Turtle));
    assert_eq!(Format::detect("a.trig", b""), Some(Format::TriG));
}

#[test]
fn syntax_errors_have_a_line() {
    let input = Input::Bytes {
        name: "bad.ttl".into(),
        data: b"@prefix c: <x#> .\n\n<a> c:p <<< .\n".to_vec(),
    };
    match read(&registry(), &[input], &options()) {
        Err(ReadError::Syntax { location, .. }) => assert_eq!(location.line, 3),
        other => panic!("{:?}", other.map(|_| ())),
    }
}

#[test]
fn compounds_are_nested() {
    let data = "@prefix c: <http://example.org/cim#> .\n<#_2> a c:Line ; c:Line.address [ a c:Address ; c:Thing.name \"street\" ] ; c:Thing.name \"x\" .\n";
    let l = load("n.ttl", data.as_bytes());
    // `Address` is no `Thing` in these profiles
    let kinds: Vec<_> = l.warnings.iter().map(|w| w.kind).collect();
    assert_eq!(kinds, [WarningKind::NoHeader, WarningKind::WrongClass]);
    assert_eq!(l.dataset.objects().count(), 1);
    let i = l.dataset.instances().next().unwrap().id();
    let t = text(&l.dataset, i, Format::Turtle, Style::Source);
    assert!(
        t.contains("c:Line.address [ rdf:type c:Address ; c:Thing.name \"street\" ]"),
        "{t}"
    );
}
