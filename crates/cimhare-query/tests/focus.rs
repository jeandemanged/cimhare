// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Queries about nodes, as SHACL shapes have them: once for all nodes, or for each, must be the same.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_io::{Input, ReadOptions, read};
use cimhare_meta::{Registry, Source};
use cimhare_query::*;
use cimhare_store::Dataset;
use std::time::Duration;

const A: &str = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#">
  <c:Line rdf:ID="_1"><c:Line.r>1.5</c:Line.r><c:Thing.name>one</c:Thing.name></c:Line>
  <c:Line rdf:ID="_2"><c:Line.r>2</c:Line.r></c:Line>
  <c:Line rdf:ID="_3"><c:Thing.name>three</c:Thing.name></c:Line>
  <c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_1"/></c:Pin>
  <c:Pin rdf:ID="_q"><c:Pin.Line rdf:resource="#_1"/></c:Pin>
  <c:Pin rdf:ID="_s"><c:Pin.Line rdf:resource="#_2"/></c:Pin></rdf:RDF>"##;

fn dataset() -> Dataset {
    let mut r = Registry::new();
    let data = include_bytes!("../../../tests/data/rdfs/new-eq.rdf").to_vec();
    let name = "eq".into();
    r.load("test", &[Source::Bytes { name, data }]).unwrap();
    let (name, data) = ("a".into(), A.into());
    let input = [Input::Bytes { name, data }];
    read(&r, &input, &ReadOptions::default()).unwrap().dataset
}
fn prefixes() -> Vec<(String, String)> {
    vec![("c".into(), "http://example.org/cim#".into())]
}
fn constraint(text: &str) -> Result<Select, QueryError> {
    Select::constraint(text, &prefixes())
}
/// On a thread with enough stack.
fn large<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(STACK);
        t.spawn_scoped(s, f).unwrap().join().unwrap()
    })
}
fn run<'d>(t: &Triples<'d>, q: &Select, nodes: &[Node<'d>], part: &Part) -> Vec<String> {
    let mut out = vec![];
    for s in t.select(q, nodes, part, None).unwrap() {
        let x = s.get("x").map_or("-".into(), |x| t.text(x));
        out.push(format!("{}:{x}", t.text(&s.this)));
    }
    out
}
/// `$this` and `?x` of the solutions for the lines `_1`, `_2` and `_3`.
fn about(text: &str) -> String {
    let ds = dataset();
    large(|| {
        let t = Triples::new(&ds);
        let part = t.part(&ds.instances().map(|i| i.id()).collect::<Vec<_>>());
        let lines = t.of_class(&t.iri("http://example.org/cim#Line"), &part);
        let lines: Vec<_> = lines.into_iter().rev().collect();
        assert_eq!(lines.len(), 3);
        let q = t.prepare(&constraint(text).unwrap()).unwrap();
        let mut together = run(&t, &q, &lines, &part);
        let mut each: Vec<_> = lines
            .iter()
            .flat_map(|n| run(&t, &q, std::slice::from_ref(n), &part))
            .collect();
        if !text.contains("ORDER BY") {
            together.sort();
            each.sort();
        }
        assert_eq!(together, each, "{text}");
        together.sort_by_key(|l| l.split(':').next().unwrap().to_owned());
        together.join(" ")
    })
}

#[test]
fn patterns() {
    assert_eq!(
        about("SELECT $this ?x { $this c:Line.r ?x }"),
        "_1:1.5 _2:2"
    );
    // what is known before any pattern
    let missing = "SELECT $this { OPTIONAL { $this c:Line.r ?r } FILTER(!BOUND(?r)) }";
    assert_eq!(about(missing), "_3:-");
    let none = "SELECT $this { FILTER NOT EXISTS { $this c:Thing.name ?n } }";
    assert_eq!(about(none), "_2:-");
    let bind = "SELECT $this ?x { BIND(EXISTS { ?p c:Pin.Line $this } AS ?x) }";
    assert_eq!(about(bind), "_1:true _2:true _3:false");
    let both =
        "SELECT $this ?x { { $this c:Line.r ?x } UNION { FILTER(!EXISTS { $this c:Line.r ?r }) } }";
    assert_eq!(about(both), "_1:1.5 _2:2 _3:-");
    let inside = "SELECT $this ?x { ?p a c:Pin . OPTIONAL { ?p c:Pin.Line $this . BIND(1 AS ?x) } FILTER(BOUND(?x)) }";
    assert_eq!(about(inside), "_1:1 _1:1 _2:1");
    assert_eq!(
        about(
            "SELECT $this ?x { ?p c:Pin.Line/c:Thing.name ?x . FILTER(EXISTS { ?p c:Pin.Line $this }) }"
        ),
        "_1:one _1:one"
    );
    let path = "SELECT DISTINCT $this ?x { $this ^c:Pin.Line/c:Pin.Line ?l . ?l c:Line.r ?x }";
    assert_eq!(about(path), "_1:1.5 _2:2");
    // the header is missing, and with it the name of the graph
    assert_eq!(about("SELECT $this { GRAPH ?g { $this a c:Pin } }"), "");
}

#[test]
fn groups() {
    let count = "SELECT $this (COUNT(?p) AS ?x) { ?p c:Pin.Line $this } GROUP BY $this";
    assert_eq!(about(count), "_1:2 _2:1");
    let zero = "SELECT $this (COUNT(?p) AS ?x) { OPTIONAL { ?p c:Pin.Line $this } } GROUP BY $this";
    assert_eq!(about(zero), "_1:2 _2:1 _3:0");
    // names of SELECT in HAVING
    for having in ["(?x > 1)", "(COUNT(?p) > 1)", "(?x > 1 && ?x < 3)"] {
        let q = format!(
            "SELECT $this (COUNT(?p) AS ?x) {{ ?p c:Pin.Line $this }} GROUP BY $this HAVING {having}"
        );
        assert_eq!(about(&q), "_1:2", "{having}");
    }
    let sub = "SELECT $this ?x { $this c:Line.r ?r { SELECT $this (COUNT(?p) AS ?x) { OPTIONAL { ?p c:Pin.Line $this } } GROUP BY $this } }";
    assert_eq!(about(sub), "_1:2 _2:1");
    // about all nodes, and not `$this`
    let other = "SELECT $this ?x { $this a c:Line { SELECT (COUNT(?p) AS ?x) { ?p a c:Pin } } }";
    assert_eq!(about(other), "_1:3 _2:3 _3:3");
}

#[test]
fn limits() {
    let first = "SELECT $this ?x { ?p c:Pin.Line $this . BIND(1 AS ?x) } LIMIT 1";
    assert_eq!(about(first), "_1:1 _2:1");
    assert_eq!(
        about("SELECT $this { ?p c:Pin.Line $this } OFFSET 1"),
        "_1:-"
    );
    let sub =
        "SELECT $this ?x { { SELECT $this ?p { ?p c:Pin.Line $this } LIMIT 1 } BIND(1 AS ?x) }";
    assert_eq!(about(sub), "_1:1 _2:1");
    let order = "SELECT $this ?x { $this ?p ?x FILTER(ISNUMERIC(?x)) } ORDER BY DESC(?x)";
    assert_eq!(about(order), "_1:1.5 _2:2");
}

#[test]
fn refused() {
    for (text, why) in [
        ("SELECT ?x { ?x a c:Line }", "does not select $this"),
        ("ASK { $this a c:Line }", "not a SELECT"),
        (
            "SELECT $this { $this a c:Line MINUS { $this c:Line.r 1 } }",
            "MINUS",
        ),
        ("SELECT $this { VALUES ?this { c:x } }", "VALUES"),
        ("SELECT $this { BIND(c:x AS ?this) }", "BIND"),
        (
            "SELECT $this { SERVICE <http://a> { $this a c:Line } }",
            "SERVICE",
        ),
        ("SELECT $this FROM <http://a> { $this a c:Line }", "FROM"),
        (
            "SELECT $this ?n { $this a c:Line { SELECT ?n { $this c:Thing.name ?n } } }",
            "without selecting it",
        ),
        (
            "SELECT $this { $this a q:Line }",
            "the prefix q: is not declared",
        ),
        ("SELECT $this { ", "expected"),
    ] {
        let e = constraint(text).unwrap_err().to_string();
        assert!(e.contains(why), "{text}: {e}");
    }
    let long = "$this c:Line.r ?r . ".repeat(1_001);
    let e = constraint(&format!("SELECT $this {{ {long} }}")).unwrap_err();
    assert!(e.to_string().contains("this long"), "{e}");
}

#[test]
fn targets_and_time() {
    let ds = dataset();
    large(|| {
        let t = Triples::new(&ds);
        let part = t.part(&ds.instances().map(|i| i.id()).collect::<Vec<_>>());
        let q = Select::target(
            "SELECT ?this { ?this c:Line.r ?r } ORDER BY ?r LIMIT 1",
            &prefixes(),
        );
        let q = t.prepare(&q.unwrap()).unwrap();
        let all = t.select(&q, &[], &part, None).unwrap();
        assert_eq!(
            all.iter().map(|s| t.text(&s.this)).collect::<Vec<_>>(),
            ["_1"]
        );
        // too much
        let many = (0..12)
            .map(|n| format!("?a{n} ?b{n} ?c{n} ."))
            .collect::<String>();
        let q = constraint(&format!(
            "SELECT $this (COUNT(*) AS ?n) {{ $this a c:Line . {many} }} GROUP BY $this"
        ));
        let q = t.prepare(&q.unwrap()).unwrap();
        let lines = t.of_class(&t.iri("http://example.org/cim#Line"), &part);
        let e = t.select(&q, &lines, &part, Some(Duration::from_millis(50)));
        assert!(matches!(e, Err(QueryError::Timeout(_))));
    });
}
