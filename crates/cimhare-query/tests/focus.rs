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
    for having in [
        "BOUND(?n) && ?n > 1",
        "EXISTS { ?l a c:Line FILTER(?n > 1) }",
        "?m > 2",
    ] {
        let q = format!(
            "SELECT $this (COUNT(?p) AS ?n) (COUNT(?p) + 1 AS ?m) {{ ?p c:Pin.Line $this }} GROUP BY $this HAVING({having})"
        );
        assert_eq!(about(&q), "_1:-", "{having}");
    }
    let exists = "SELECT $this { $this a c:Line FILTER NOT EXISTS { SELECT $this (COUNT(?p) AS ?n) { ?p c:Pin.Line $this } GROUP BY $this HAVING(?n > 1) } }";
    assert_eq!(about(exists), "_2:- _3:-");
    let values = "SELECT $this (COUNT(?p) AS ?n) { ?p c:Pin.Line $this } GROUP BY $this HAVING(?n > 1) VALUES ?x { 7 }";
    assert_eq!(about(values), "_1:-");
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
    // so many of all nodes, and then for each
    let all = "SELECT $this ?x { { SELECT ?x { ?l c:Line.r ?x } ORDER BY DESC(?x) LIMIT 1 } OPTIONAL { $this c:Thing.name ?n } }";
    assert_eq!(about(all), "_1:2 _2:2 _3:2");
    let largest = "SELECT $this { { SELECT ?x { ?l c:Line.r ?x } ORDER BY DESC(?x) LIMIT 1 } FILTER NOT EXISTS { $this c:Line.r ?x } }";
    assert_eq!(about(largest), "_1:- _3:-");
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
            "SELECT $this { $this a c:Line LATERAL { $this c:Line.r ?r } }",
            "LATERAL",
        ),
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
        (
            "SELECT $this { $this a c:Line FILTER(isIRI($currentShape)) }",
            "$currentShape",
        ),
        (
            "SELECT $this { $this a c:Line { SELECT ?s { GRAPH $shapesGraph { ?s ?p ?o } } } }",
            "$shapesGraph",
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

/// Files that depend on each other, two of them with the same model id.
#[test]
fn files() {
    let file = |id: &str, header: &str, body: &str| {
        format!(
            r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
            <md:FullModel rdf:about="urn:uuid:{id}"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile>{header}</md:FullModel>{body}</rdf:RDF>"##
        )
    };
    let on = |id: &str| format!(r##"<md:Model.DependentOn rdf:resource="urn:uuid:{id}"/>"##);
    let line = |n: u8| format!(r##"<c:Line rdf:ID="_{n}"><c:Line.r>{n}</c:Line.r></c:Line>"##);
    let mut all = vec![
        file("m1", "", &line(1)),
        file("m1", "", &line(2)),
        file(
            "m2",
            &(on("m1") + &on("gone")),
            r##"<c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_1"/><c:Pin.Line rdf:resource="#_9"/></c:Pin>"##,
        ),
    ];
    // the second time, an object refers to the model
    for _ in 0..2 {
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
        let input = |(n, data): (usize, &String)| Input::Bytes {
            name: format!("f{n}"),
            data: data.clone().into(),
        };
        let input: Vec<_> = all.iter().enumerate().map(input).collect();
        let ds = read(&r, &input, &ReadOptions::default()).unwrap().dataset;
        large(|| {
            let t = Triples::new(&ds);
            let ids: Vec<_> = ds.instances().map(|i| i.id()).collect();
            let everything = t.part(&ids);
            assert!(t.is_model(&t.iri("urn:uuid:m1")) && !t.is_model(&t.iri("_1")));
            let mut names = prefixes();
            names.push((
                "md".into(),
                "http://iec.ch/TC57/61970-552/ModelDescription/1#".into(),
            ));
            let run = |file: usize, node: &str, text: &str| {
                let q = t
                    .prepare(&Select::constraint(text, &names).unwrap())
                    .unwrap();
                let part = t.part(&[ids[file]]);
                let sees = Sees {
                    part: &part,
                    types: &everything,
                    all: &everything,
                };
                let mut out = vec![];
                for s in t.select(&q, &[t.iri(node)], sees, None).unwrap() {
                    out.push(s.get("x").map_or("-".into(), |x| t.text(x)));
                }
                out.sort();
                out.join(" ")
            };
            // each has only its own part of the graph that they share
            let graph = "SELECT $this ?x { GRAPH ?g { ?x c:Line.r ?r } BIND($this AS ?t) }";
            assert_eq!(
                [
                    run(0, "_1", graph),
                    run(1, "_1", graph),
                    run(2, "_1", graph)
                ],
                ["_1", "_2", ""]
            );
            // the header of the model on which this one depends
            let missing = "SELECT $this ?x { $this md:Model.DependentOn ?x FILTER NOT EXISTS { ?x md:Model.profile ?p } }";
            assert_eq!(run(2, "urn:uuid:m2", missing), "urn:uuid:gone");
            let optional = "SELECT $this ?x { $this md:Model.DependentOn ?x OPTIONAL { ?x a ?c } FILTER(!BOUND(?c)) }";
            assert_eq!(run(2, "urn:uuid:m2", optional), "urn:uuid:gone");
            // but not all headers
            let headers = "SELECT $this ?x { ?x md:Model.profile ?p BIND($this AS ?t) }";
            assert_eq!(run(2, "urn:uuid:m2", headers), "urn:uuid:m2");
            // the class of what something refers to
            let untyped = "SELECT $this ?x { $this c:Pin.Line ?x FILTER NOT EXISTS { ?x a ?c } }";
            assert_eq!(run(2, "_p", untyped), "_9");
            for q in [
                "SELECT $this ?x { ?x a c:Line . $this c:Pin.Line ?x }",
                "SELECT $this ?x { { $this c:Pin.Line ?x } { SELECT ?x { ?x a c:Line } } }",
                "SELECT $this ?x { $this c:Pin.Line ?x . ?x a/<http://www.w3.org/2000/01/rdf-schema#subClassOf>* c:Thing }",
            ] {
                assert_eq!(run(2, "_p", q), "_1", "{q}");
            }
            // its own class, if something refers to it
            let own = "SELECT $this { FILTER NOT EXISTS { $this a c:Line } }";
            assert_eq!([run(2, "_1", own), run(2, "_9", own)], ["", "-"]);
            // a graph that is not there
            let empty = "SELECT $this { $this a c:Pin . GRAPH <urn:uuid:m1> { } }";
            assert_eq!(run(2, "_p", empty), "");
            // however the query comes to it
            for q in [
                "SELECT $this ?x { OPTIONAL { $this c:Pin.Line ?x } FILTER(BOUND(?x) && NOT EXISTS { ?x a c:Line }) }",
                "SELECT $this ?x { OPTIONAL { $this c:Pin.Line ?x } OPTIONAL { ?x a ?t } FILTER(BOUND(?x) && !BOUND(?t)) }",
                "SELECT $this ?x { $this c:Pin.Line ?x FILTER NOT EXISTS { ?x ?p ?o } }",
                "SELECT $this ?x { $this c:Pin.Line ?x FILTER NOT EXISTS { ?x (a|c:none) c:Line } }",
                "SELECT $this ?x { $this c:Pin.Line ?y BIND(?y AS ?x) FILTER NOT EXISTS { ?x a c:Line } }",
            ] {
                assert_eq!(run(2, "_p", q), "_9", "{q}");
            }
            let path = "SELECT $this ?x { $this ((c:Pin.Line/a)|(c:none/a)) ?t BIND($this AS ?x) }";
            assert_eq!(run(2, "_p", path), "_p");
            // what it only counts is that of the file
            let count = "SELECT $this ?x { { SELECT (COUNT(?h) AS ?x) { ?h a md:FullModel } } $this a c:Pin }";
            assert_eq!(run(2, "_p", count), "1");
            // and not of others, nor its data
            let lines = "SELECT $this ?x { ?x a c:Line BIND($this AS ?t) }";
            assert_eq!([run(0, "_p", lines), run(2, "_p", lines)], ["_1", ""]);
            assert_eq!(
                run(
                    2,
                    "_p",
                    "SELECT $this ?x { $this c:Pin.Line ?l OPTIONAL { ?x a c:Line } }"
                ),
                "- -"
            );
            assert_eq!(
                run(
                    2,
                    "_p",
                    "SELECT $this ?x { $this c:Pin.Line ?l . ?l c:Line.r ?x }"
                ),
                ""
            );
        });
        all.push(file(
            "m3",
            "",
            r##"<x:New rdf:ID="_n"><x:New.to rdf:resource="urn:uuid:m1"/></x:New>"##,
        ));
    }
}

/// Many values in a row, and with a limit on the time.
#[test]
fn long_queries() {
    let ds = dataset();
    let binds: String = (0..6_000).map(|n| format!("BIND({n} AS ?a{n}) ")).collect();
    let start = std::time::Instant::now();
    let out = query(
        &ds,
        &format!("SELECT ?a0 {{ {binds} }}"),
        &QueryOptions::default(),
    );
    assert!(out.is_ok() || start.elapsed().as_secs() < 5);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

/// A path without steps leads to the node itself, also if the data does not have it.
#[test]
fn paths_without_steps() {
    let ds = dataset();
    large(|| {
        let t = Triples::new(&ds);
        let all: Vec<_> = ds.instances().map(|i| i.id()).collect();
        let part = t.part(&all);
        let nodes = [
            t.iri("urn:none"),
            t.iri("_1"),
            t.node(oxrdf::Literal::from("zz").into()),
        ];
        let run = |text: &str| {
            let q = t
                .prepare(&Select::constraint(text, &prefixes()).unwrap())
                .unwrap();
            let mut out = vec![];
            for s in t.select(&q, &nodes, &part, None).unwrap() {
                out.push(format!(
                    "{}:{}",
                    t.text(&s.this),
                    s.get("x").map_or("-".into(), |x| t.text(x))
                ));
            }
            out.sort();
            out.join(" ")
        };
        let itself = "_1:_1 urn:none:urn:none zz:zz";
        for q in [
            "SELECT $this ?x { $this c:Pin.Line* ?x }",
            "SELECT $this ?x { ?x ^c:Pin.Line? $this FILTER(?x = $this) }",
            "SELECT $this ?x { $this c:none? ?x FILTER(BOUND($this)) }",
            "SELECT $this (SAMPLE(?y) AS ?x) { $this c:none* ?y } GROUP BY $this HAVING(COUNT(*) = 1)",
        ] {
            assert_eq!(run(q), itself, "{q}");
        }
        assert_eq!(
            run("SELECT $this ?x { $this a ?c . $this c:none* ?x }"),
            "_1:_1"
        );
        assert_eq!(
            run("SELECT $this { $this c:none* <urn:none> }"),
            "urn:none:-"
        );
        assert_eq!(run("SELECT $this { $this c:none? 'zz' }"), "zz:-");
        assert_eq!(
            run("SELECT $this { $this c:none? $this }"),
            "_1:- urn:none:- zz:-"
        );
        assert_eq!(
            run("SELECT $this ?x { $this c:none*/c:Line.r ?x }"),
            "_1:1.5"
        );
        assert_eq!(run("SELECT $this ?x { $this c:none+ ?x }"), "");
    });
}
