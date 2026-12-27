// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Queries on small files.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_io::{Input, ReadOptions, read};
use cimhare_meta::{Registry, Source};
use cimhare_query::*;
use cimhare_store::Dataset;
use std::time::Duration;

const A: &str = r##"
  <c:Line rdf:ID="_1"><c:Line.r>1.50</c:Line.r><c:Thing.name>one</c:Thing.name><x:Thing.color rdf:resource="http://example.org/cim#Color.red"/></c:Line>
  <c:Line rdf:ID="_2"><c:Line.r>abc</c:Line.r><c:Line.address><c:Address><x:Street>Main</x:Street></c:Address></c:Line.address></c:Line>
  <c:Line rdf:ID="_3"><c:Line.r>0.1234567890123</c:Line.r></c:Line>
  <x:New rdf:ID="_n"><x:New.to rdf:resource="#_1"/></x:New>
  <c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_1"/></c:Pin>"##;
const B: &str = r##"
  <c:Line rdf:about="#_1"><c:Thing.name>one</c:Thing.name></c:Line>
  <c:Pin rdf:ID="_q"><c:Pin.Line rdf:resource="#_1"/></c:Pin>
  <c:Pin rdf:ID="_s"><c:Pin.Line rdf:resource="#_gone"/></c:Pin>"##;

fn dataset() -> Dataset {
    let source = |name: &str, data: &str| Source::Bytes {
        name: name.into(),
        data: data.into(),
    };
    let mut r = Registry::new();
    let eq = include_str!("../../../tests/data/rdfs/new-eq.rdf");
    let ssh = include_str!("../../../tests/data/rdfs/old-ssh.rdf");
    r.load("test", &[source("eq", eq), source("ssh", ssh)])
        .unwrap();
    let input = |name: &str, body: &str| {
        let data = format!(
            r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
            <md:FullModel rdf:about="urn:uuid:{name}"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>{body}</rdf:RDF>"##
        );
        Input::Bytes {
            name: name.into(),
            data: data.into_bytes(),
        }
    };
    read(&r, &[input("a", A), input("b", B)], &ReadOptions::default())
        .unwrap()
        .dataset
}
fn text(ds: &Dataset, c: &Option<Cell>) -> String {
    match c {
        None => "-".into(),
        Some(Cell::Object(o)) => ds.object_by_id(*o).iri(),
        Some(Cell::Literal(l)) => ds.profile_set().literal(*l).local_name().into(),
        Some(Cell::Iri(i)) => format!("<{i}>"),
        Some(Cell::Blank(_)) => "[]".into(),
        Some(Cell::Float(x)) => format!("{x:?}"),
        Some(Cell::Integer(x)) => x.to_string(),
        Some(Cell::Boolean(x)) => x.to_string(),
        Some(Cell::Text(t)) => format!("'{t}'"),
        c => format!("{c:?}"),
    }
}
fn run(ds: &Dataset, q: &str, options: &QueryOptions) -> (Vec<String>, Vec<String>) {
    let out = query(ds, q, options).unwrap();
    let Answer::Rows(rows) = out.answer else {
        panic!("{q}")
    };
    let line = |r: &[Option<Cell>]| r.iter().map(|c| text(ds, c)).collect::<Vec<_>>().join(" ");
    let mut lines: Vec<_> = rows.iter().map(line).collect();
    if !q.contains("ORDER BY") {
        lines.sort();
    }
    (lines, out.warnings)
}
/// Rows, for a query without warnings.
fn rows(ds: &Dataset, q: &str) -> Vec<String> {
    let (rows, warnings) = run(ds, q, &QueryOptions::default());
    assert!(warnings.is_empty(), "{q}: {warnings:?}");
    rows
}
fn ask(ds: &Dataset, q: &str) -> bool {
    query(ds, q, &QueryOptions::default()).unwrap().answer == Answer::Boolean(true)
}
const NONE: [&str; 0] = [];

#[test]
fn values() {
    let ds = dataset();
    let q = "SELECT ?l ?r { ?l a ex:Line ; ex:Line.r ?r }";
    // as stored, not as the 32 bits of a float
    assert_eq!(rows(&ds, q), ["_1 1.5", "_2 'abc'", "_3 0.1234567890123"]);
    let q = "SELECT ?l { ?l ex:Line.r ?r FILTER(?r > 1) }";
    assert_eq!(rows(&ds, q), ["_1"]);
    let q = "SELECT ?l ?c ?n { ?l a ex:Line OPTIONAL { ?l ext:Thing.color ?c } OPTIONAL { ?l ex:Thing.name ?n } }";
    assert_eq!(rows(&ds, q), ["_1 Color.red 'one'", "_2 - -", "_3 - -"]);
    let q = "SELECT (COUNT(*) AS ?n) (MAX(?r) AS ?max) (1/4 AS ?d) (true AS ?t) { ?l ex:Line.r ?r FILTER(isNumeric(?r)) }";
    assert_eq!(rows(&ds, q), ["2 1.5 0.25 true"]);
    let q = "SELECT ?street { ?l ex:Line.address ?a . ?a a ex:Address ; ext:Street ?street }";
    assert_eq!(rows(&ds, q), ["'Main'"]);
    assert_eq!(
        rows(&ds, "SELECT ?t { <#_n> a ?t }"),
        ["<http://example.org/ext#New>"]
    );
    assert_eq!(rows(&ds, "SELECT ?a { ?l ex:Line.address ?a }"), ["[]"]);
    let q = "SELECT ?l { ?l ex:Thing.name ?n } ORDER BY DESC(?n)";
    assert_eq!(rows(&ds, q), ["_1"]);
    assert!(ask(&ds, "ASK { ?l ex:Line.r \"1.5\"^^xsd:float }"));
    assert!(!ask(&ds, "ASK { ?l ex:Line.r \"1.6\"^^xsd:float }"));
}

#[test]
fn links_and_classes() {
    let ds = dataset();
    let q = "SELECT ?p { ?p ex:Pin.Line <#_1> }";
    assert_eq!(rows(&ds, q), ["_p", "_q"]);
    let q = "SELECT ?a ?b { ?a ex:Pin.Line/^ex:Pin.Line ?b FILTER(?a != ?b) }";
    assert_eq!(rows(&ds, q), ["_p _q", "_q _p"]);
    // an object that no file describes
    assert_eq!(rows(&ds, "SELECT ?l { <#_s> ex:Pin.Line ?l }"), ["_gone"]);
    // all ways to write an identifier, in a pattern, an expression and VALUES
    for id in ["#_1", "urn:uuid:1", "urn:uuid:_1", "http://any.base/x#_1"] {
        let q = format!("SELECT ?r {{ <{id}> ex:Line.r ?r }}");
        assert_eq!(rows(&ds, &q), ["1.5"], "{id}");
        let q = format!("SELECT ?r {{ ?l ex:Line.r ?r FILTER(?l = <{id}>) }}");
        assert_eq!(rows(&ds, &q), ["1.5"], "{id}");
        let q = format!("SELECT ?r {{ VALUES ?l {{ <{id}> }} ?l ex:Line.r ?r }}");
        assert_eq!(rows(&ds, &q), ["1.5"], "{id}");
    }
    // subclasses only if asked for
    let (found, warnings) = run(&ds, "SELECT ?x { ?x a ex:Thing }", &QueryOptions::default());
    assert_eq!(found, NONE);
    assert!(warnings[0].contains("a/rdfs:subClassOf*"), "{warnings:?}");
    let q = "SELECT DISTINCT ?x { ?x a/rdfs:subClassOf* ex:Thing }";
    assert_eq!(rows(&ds, q), ["_1", "_2", "_3", "_p", "_q", "_s"]);
}

#[test]
fn files() {
    let ds = dataset();
    let q = "SELECT ?m ?p { ?m a md:FullModel ; md:Model.profile ?p }";
    let profile = "'http://example.org/EQ/1.2'";
    let both = [
        format!("<urn:uuid:a> {profile}"),
        format!("<urn:uuid:b> {profile}"),
    ];
    assert_eq!(rows(&ds, q), both);
    let q = "SELECT ?m { GRAPH ?m { ?l ex:Thing.name 'one' } }";
    assert_eq!(rows(&ds, q), ["<urn:uuid:a>", "<urn:uuid:b>"]);
    // once, although two files say it
    assert_eq!(rows(&ds, "SELECT ?l { ?l ex:Thing.name 'one' }"), ["_1"]);
    let q = "SELECT ?l FROM <urn:uuid:a> FROM <urn:uuid:b> { ?l ex:Thing.name 'one' }";
    assert_eq!(rows(&ds, q), ["_1"]);
    assert_eq!(
        rows(&ds, "SELECT ?p { GRAPH <urn:uuid:_b> { ?p a ex:Pin } }"),
        ["_q", "_s"]
    );
    assert_eq!(
        rows(&ds, "SELECT ?p FROM <urn:uuid:a> { ?p a ex:Pin }"),
        ["_p"]
    );
    assert_eq!(
        rows(&ds, "SELECT ?p FROM NAMED <urn:uuid:a> { ?p a ex:Pin }"),
        NONE
    );
    let q = "SELECT ?p FROM NAMED <urn:uuid:a> { GRAPH ?g { ?p a ex:Pin } }";
    assert_eq!(rows(&ds, q), ["_p"]);
    let e = query(
        &ds,
        "SELECT ?p FROM <urn:uuid:c> { ?p a ex:Pin }",
        &QueryOptions::default(),
    );
    assert!(matches!(e, Err(QueryError::UnknownModel(m)) if m == "urn:uuid:c"));

    let options = QueryOptions {
        instances: Some(vec![ds.instances().last().unwrap().id()]),
        ..QueryOptions::default()
    };
    assert_eq!(
        run(&ds, "SELECT ?p { ?p a ex:Pin }", &options).0,
        ["_q", "_s"]
    );
    assert_eq!(
        run(&ds, "SELECT ?m { GRAPH ?m {} }", &options).0,
        ["<urn:uuid:b>"]
    );
}

#[test]
fn text_mode() {
    let ds = dataset();
    let options = QueryOptions {
        values: Values::Text,
        ..QueryOptions::default()
    };
    let (found, warnings) = run(&ds, "SELECT ?l { ?l ex:Line.r '1.5' }", &options);
    assert_eq!((found, warnings), (vec!["_1".to_owned()], vec![]));
    let q = "SELECT ?l ?r { ?l ex:Line.r ?r FILTER(xsd:float(?r) > 1) }";
    assert_eq!(run(&ds, q, &options).0, ["_1 '1.5'"]);
    let q = "SELECT ?c { ?l ext:Thing.color ?c }";
    assert_eq!(run(&ds, q, &options).0, ["Color.red"]);
}

#[test]
fn warnings() {
    let ds = dataset();
    let one = |q: &str| {
        let (found, w) = run(&ds, q, &QueryOptions::default());
        assert_eq!(found, NONE, "{q}");
        assert_eq!(w.len(), 1, "{q}: {w:?}");
        w.into_iter().next().unwrap()
    };
    let cases = [
        ("SELECT ?l { ?l ex:Line.r 1.5 }", "FILTER(?x = 1.5)"),
        ("SELECT ?l { ?l ex:Line.r '1.5' }", "FILTER(?x = 1.5)"),
        ("SELECT ?l { ?l ex:Thing.name 5 }", "FILTER(?x = \"5\")"),
        (
            "SELECT ?l { ?l ex:Line.r ?r FILTER(?r = '1.5') }",
            "write 1.5, or STR(?r) = \"1.5\"",
        ),
        (
            "SELECT ?l { ?l ex:Line.r ?r FILTER(?r IN ('1.5')) }",
            "STR(?r) = \"1.5\"",
        ),
        (
            "SELECT ?l { VALUES ?r { '1.5' } ?l ex:Line.r ?r }",
            "STR(?r) = \"1.5\"",
        ),
        (
            "SELECT ?l { ?l ex:Line.r ?r FILTER(REGEX(?r, '^1')) }",
            "write REGEX(STR(?r))",
        ),
        (
            "SELECT ?l { ?l ext:Line.r ?r }",
            "there is <http://example.org/cim#Line.r>",
        ),
        (
            "SELECT ?l { ?l ^ext:Line.r ?r }",
            "there is <http://example.org/cim#Line.r>",
        ),
        (
            "SELECT ?l { ?l a ext:Line }",
            "there is <http://example.org/cim#Line>",
        ),
        ("SELECT ?l { ?l ext:Thing.color 'red' }", "not literals"),
    ];
    for (q, hint) in cases {
        let w = one(q);
        assert!(w.contains(hint), "{q}: {w}");
    }
    // properties and classes that only files have are fine
    assert_eq!(
        rows(&ds, "SELECT ?x { ?x a ext:New ; ext:New.to ?l }"),
        ["_n"]
    );
    // text, on one side at least
    let q = "SELECT ?l { { ?l ex:Line.r ?x } UNION { ?l ex:Thing.name ?x } FILTER(?x = 'one') }";
    assert_eq!(rows(&ds, q), ["_1"]);
}

#[test]
fn refused() {
    let ds = dataset();
    let error = |q: &str| query(&ds, q, &QueryOptions::default()).unwrap_err();
    let unsupported = [
        ("CONSTRUCT { ?s ?p ?o } { ?s ?p ?o }", "CONSTRUCT"),
        ("DESCRIBE <#_1>", "DESCRIBE"),
        ("INSERT DATA { <#_1> ex:Line.r 1 }", "updates"),
        ("SELECT * { SERVICE <http://x> { ?s ?p ?o } }", "SERVICE"),
        (
            "SELECT * { SERVICE SILENT <http://x> { ?s ?p ?o } }",
            "SERVICE",
        ),
        (
            "SELECT * { ?s ?p ?o FILTER(<http://x#sqrt>(?o) > 1) }",
            "function",
        ),
        ("SELECT * { ?s ?p ?o FILTER(xsd:date(?o) > 1) }", "function"),
        (
            "SELECT * { ?s ?p ?o FILTER(REGEX(?o, '(a)\\\\1')) }",
            "back-references",
        ),
        (
            "SELECT * { ?s ?p ?o FILTER EXISTS { ?s ?p ?x FILTER(REGEX(?x, '(')) } }",
            "regular",
        ),
        (
            "SELECT * { ?s ?p ?o FILTER(REGEX(?o, 'a', 'z')) }",
            "flag z",
        ),
    ];
    for (q, what) in unsupported {
        let e = error(q);
        assert!(matches!(e, QueryError::Unsupported(_)), "{q}: {e}");
        assert!(e.to_string().contains(what), "{q}: {e}");
    }
    for q in ["", "SELECT", "SELECT ?x { ?x unknown:p ?y }"] {
        assert!(matches!(error(q), QueryError::Syntax(_)), "{q}");
    }
}

#[test]
fn timeout() {
    let ds = dataset();
    let options = QueryOptions {
        timeout: Some(Duration::from_millis(50)),
        ..QueryOptions::default()
    };
    // few triples to read, then only joins, filters, groups and paths in memory
    let slow = [
        "SELECT (COUNT(*) AS ?z) { ALL FILTER(?a != ?d) }",
        "SELECT (COUNT(*) AS ?z) { ALL FILTER(STR(?a) = STR(?w)) }",
        "SELECT ?a { ALL } ORDER BY ?a",
        "SELECT DISTINCT ?a ?d { ALL }",
        "ASK { ALL FILTER(STR(?a) = STR(?w)) }",
        "ASK { ?a ?b ?c OPTIONAL { ALL FILTER(STR(?d) = STR(?w)) } FILTER(STR(?a) = STR(?w)) }",
        "SELECT (SUM(?c) AS ?z) { ALL } GROUP BY ?a",
    ];
    let v = |i: usize| (b'a' + i as u8) as char;
    let all: Vec<_> = (0..8)
        .map(|i| format!("?{} ?{} ?{}", v(3 * i), v(3 * i + 1), v(3 * i + 2)))
        .collect();
    for q in slow {
        let q = q.replace("ALL", &all.join(" . "));
        let start = std::time::Instant::now();
        let e = query(&ds, &q, &options).unwrap_err();
        assert!(matches!(e, QueryError::Timeout(_)), "{q}: {e}");
        assert!(start.elapsed() < Duration::from_secs(10), "{q}");
    }
    // a query that is fast enough does not wait
    let start = std::time::Instant::now();
    let options = QueryOptions {
        timeout: Some(Duration::from_secs(60)),
        ..QueryOptions::default()
    };
    assert_eq!(run(&ds, "SELECT ?p { ?p a ex:Pin }", &options).0.len(), 3);
    assert!(start.elapsed() < Duration::from_secs(20));
}
