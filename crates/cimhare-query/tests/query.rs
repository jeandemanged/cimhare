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
    files(&[("a", A), ("b", B)])
}
fn files(all: &[(&str, &str)]) -> Dataset {
    files_with(&[], all)
}
/// With more profiles.
fn files_with(profiles: &[&str], all: &[(&str, &str)]) -> Dataset {
    let r = registry_with(profiles);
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
    let all: Vec<_> = all.iter().map(|(name, body)| input(name, body)).collect();
    read(&r, &all, &ReadOptions::default()).unwrap().dataset
}
fn registry() -> Registry {
    registry_with(&[])
}
fn registry_with(profiles: &[&str]) -> Registry {
    let source = |name: &str, data: &str| Source::Bytes {
        name: name.into(),
        data: data.into(),
    };
    let mut r = Registry::new();
    let eq = include_str!("../../../tests/data/rdfs/new-eq.rdf");
    let ssh = include_str!("../../../tests/data/rdfs/old-ssh.rdf");
    let mut sources = vec![source("eq", eq), source("ssh", ssh)];
    sources.extend(profiles.iter().map(|p| source("more", p)));
    r.load("test", &sources).unwrap();
    r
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
    let q = "SELECT DISTINCT ?x { GRAPH <urn:uuid:b> { ?x a/rdfs:subClassOf* ex:Thing } }";
    assert_eq!(rows(&ds, q), ["_1", "_q", "_s"]);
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
    // a UUID with capitals has an absolute IRI too, with its letters as in the file
    let id = "2C897906-9B7F-460c-B132-74EA3EE1D3B0";
    let ds = files(&[(
        "a",
        &format!(
            r##"<c:Line rdf:ID="_{id}"/><c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_{id}"/></c:Pin>"##
        ),
    )]);
    for x in [format!("#_{id}"), format!("urn:uuid:{id}")] {
        let q = format!("SELECT (STR(?l) AS ?t) {{ ?p ex:Pin.Line ?l FILTER(?l = <{x}>) }}");
        assert_eq!(rows(&ds, &q), [format!("'urn:uuid:{id}'")], "{x}");
    }
    let ds = dataset();
    // subclasses only if asked for
    let (found, warnings) = run(&ds, "SELECT ?x { ?x a ex:Thing }", &QueryOptions::default());
    assert_eq!(found, NONE);
    assert!(warnings[0].contains("a/rdfs:subClassOf*"), "{warnings:?}");
    let q = "SELECT DISTINCT ?x { ?x a/rdfs:subClassOf* ex:Thing }";
    assert_eq!(rows(&ds, q), ["_1", "_2", "_3", "_p", "_q", "_s"]);
}

#[test]
fn by_file() {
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
    assert!(matches!(e, Err(QueryError::UnknownGraph(m)) if m == "urn:uuid:c"));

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

/// Files that refer to properties, classes and enumeration values, as the Network Codes do.
#[test]
fn references_to_the_profiles() {
    let refer = r##"<x:Ref rdf:ID="_ref"><x:Ref.to rdf:resource="http://example.org/cim#Line.r"/><x:Ref.to rdf:resource="http://example.org/cim#Pin.Line"/><x:Ref.to rdf:resource="http://example.org/cim#Line"/><x:Ref.to rdf:resource="http://example.org/cim#Address.x"/><x:Ref.to rdf:resource="http://example.org/cim#Color.red"/></x:Ref>"##;
    let (plain, ds) = (dataset(), files(&[("a", A), ("b", B), ("c", refer)]));
    let same = [
        "SELECT ?l ?r { ?l ex:Line.r ?r }",
        "SELECT ?l { ?l ex:Line.r 1.5e0 }",
        "SELECT ?p { ?p ex:Pin.Line <#_1> }",
        "SELECT ?p ?l { ?p ex:Pin.Line ?l }",
        "SELECT ?r { <#_1> ex:Line.r ?r }",
        "SELECT ?l { ?l a ex:Line }",
        "SELECT ?l { ?l a/rdfs:subClassOf* ex:Thing }",
        "SELECT ?l { ?l ext:Thing.color ex:Color.red }",
        "SELECT ?c { ?l ext:Thing.color ?c }",
        "SELECT ?m ?l { GRAPH ?m { ?l ex:Line.r ?r } }",
    ];
    for q in same {
        let want = rows(&plain, q);
        assert!(!want.is_empty(), "{q}");
        assert_eq!(rows(&ds, q), want, "{q}");
    }
    let q = "SELECT ?l ?r { <#_ref> ext:Ref.to ?p . ?l ?p ?r FILTER(?l = <#_1>) }";
    assert_eq!(rows(&ds, q), ["_1 1.5"]);
    // an enumeration value that is an object by mistake
    let ds = files(&[(
        "a",
        r##"<c:Line rdf:ID="_1"/><c:Line rdf:ID="_2"><x:Thing.color rdf:resource="#_1"/></c:Line>"##,
    )]);
    for q in [
        "SELECT ?s { ?s ?p <#_1> }",
        "SELECT ?s { ?s ext:Thing.color <#_1> }",
    ] {
        assert_eq!(rows(&ds, q), ["_2"], "{q}");
    }
}

#[test]
fn numbers() {
    let ds = dataset();
    let q =
        "SELECT (MAX(?r) AS ?a) (MIN(?r) AS ?b) (SUM(?r) AS ?c) { ?l ex:Line.r ?r FILTER(?r < 1) }";
    let digits = "0.1234567890123";
    assert_eq!(rows(&ds, q), [[digits; 3].join(" ")]);
    let q = "SELECT (ABS(-?r) AS ?a) { ?l ex:Line.r ?r FILTER(?r < 1) }";
    assert_eq!(rows(&ds, q), [digits]);
    let tenth = files(&[(
        "a",
        r#"<c:Line rdf:ID="_1"><c:Line.r>0.1</c:Line.r></c:Line>"#,
    )]);
    for test in [
        "?r = 0.1",
        "?r = 0.1e0",
        "?r = '0.1'^^xsd:float",
        "?r = xsd:float('0.1')",
        "?r IN (0.1)",
        "?r <= 0.1",
        "DATATYPE(?r) = xsd:float",
        "DATATYPE(?r + 1) = xsd:float",
        "SAMETERM(?r, '0.1'^^xsd:float)",
        "SAMETERM(?r, STRDT('0.1', xsd:float))",
    ] {
        let q = format!("ASK {{ ?l ex:Line.r ?r FILTER({test}) }}");
        assert!(ask(&tenth, &q), "{test}");
    }
    assert!(ask(
        &tenth,
        "ASK { VALUES ?r { '0.1'^^xsd:float } ?l ex:Line.r ?r }"
    ));
    assert!(ask(
        &tenth,
        "ASK { BIND(0.05e0 * 2 AS ?r) ?l ex:Line.r ?r }"
    ));
    // decimals keep their digits
    let q = "SELECT (STR(?x) AS ?s) { BIND(1234567890.123456789 AS ?x) FILTER(?x = 1234567890.123456789) }";
    assert_eq!(rows(&ds, q), ["'1234567890.123456789'"]);
    let q = "ASK { BIND(1234567890.123456789 AS ?x) VALUES ?x { 1234567890.123456788 } }";
    assert!(!ask(&ds, q));
}

#[test]
fn texts() {
    let ds = files(&[(
        "#_m",
        r##"<c:Line rdf:ID="_1"><c:Thing.name xml:lang="en-GB">four</c:Thing.name></c:Line>"##,
    )]);
    let name = "<#_1> ex:Thing.name";
    for q in [
        format!("ASK {{ {name} 'four'@en-GB }}"),
        format!("ASK {{ {name} 'four'@en-gb }}"),
        format!("ASK {{ VALUES ?n {{ 'four'@EN-GB }} {name} ?n }}"),
        format!("ASK {{ {name} ?n FILTER(?n = 'four'@en-GB && LANGMATCHES(LANG(?n), 'en')) }}"),
        // identifiers as they are
        "ASK { ?l ex:Thing.name ?n FILTER(STR(?l) = '_1') }".into(),
        "ASK { ?l ex:Thing.name ?n FILTER(?l = <#_1>) }".into(),
    ] {
        assert!(ask(&ds, &q), "{q}");
    }
    let q = "SELECT ?x (STR(?x) AS ?s) { VALUES ?x { <#_unknown> } }";
    assert_eq!(rows(&ds, q), ["<_unknown> '_unknown'"]);

    let ds = dataset();
    let cases = [
        ("REPLACE('one', '(n)', '$1x')", "'onxe'"),
        (r"REPLACE('one', 'n', '\\$')", "'o$e'"),
        ("REPLACE('one', 'n', '$$', 'q')", "'o$$e'"),
        ("REPLACE('one', '(o)(n)', '$2$1')", "'noe'"),
        ("REGEX('a b', 'A B', 'i')", "true"),
    ];
    for (e, want) in cases {
        assert_eq!(
            rows(&ds, &format!("SELECT ({e} AS ?x) {{}}")),
            [want],
            "{e}"
        );
    }
}

/// Times and prices, and another namespace with the prefix `ex`.
const MORE: &str = r##"<rdf:RDF xmlns:ex="http://other.org/cim#" xml:base="http://example.org/cim"
  xmlns:cims="http://iec.ch/TC57/1999/rdf-schema-extensions-19990926#" xmlns:owl="http://www.w3.org/2002/07/owl#"
  xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#">
<owl:Ontology rdf:about="http://example.org/MORE#Ontology"><owl:versionIRI rdf:resource="http://example.org/MORE/1"/></owl:Ontology>
<rdfs:Class rdf:about="#Line"/><rdfs:Class rdf:about="http://other.org/cim#Line"/>
<rdfs:Class rdf:about="#DateTime"><cims:stereotype>Primitive</cims:stereotype></rdfs:Class>
<rdfs:Class rdf:about="#Decimal"><cims:stereotype>Primitive</cims:stereotype></rdfs:Class>
<rdf:Property rdf:about="#Line.at"><rdfs:domain rdf:resource="#Line"/><cims:dataType rdf:resource="#DateTime"/></rdf:Property>
<rdf:Property rdf:about="#Line.price"><rdfs:domain rdf:resource="#Line"/><cims:dataType rdf:resource="#Decimal"/></rdf:Property>
</rdf:RDF>"##;
fn more() -> Dataset {
    let line = |id: &str, at: &str, price: &str| {
        format!(
            r#"<c:Line rdf:ID="{id}"><c:Line.at>{at}</c:Line.at><c:Line.price>{price}</c:Line.price></c:Line>"#
        )
    };
    let body = line("_1", "2021-03-25T15:30:00.000Z", "0.0033333333333333335")
        + &line("_2", "2021-03-25T14:30:00Z", "50");
    files_with(&[MORE], &[("a", &body)])
}

#[test]
fn times() {
    let ds = more();
    let options = QueryOptions::default();
    let own = "PREFIX ex: <http://example.org/cim#> ";
    let q = format!(
        "{own} SELECT ?l ?t {{ ?l ex:Line.at ?t FILTER(?t > '2021-03-25T15:00:00Z'^^xsd:dateTime) }}"
    );
    // as in the file
    assert_eq!(rows(&ds, &q), ["_1 '2021-03-25T15:30:00.000Z'"]);
    let q = format!(
        "{own} SELECT ?l {{ {{ SELECT (MAX(?t) AS ?u) {{ ?x ex:Line.at ?t }} }} ?l ex:Line.at ?u }}"
    );
    assert_eq!(rows(&ds, &q), ["_1"]);
    let q = format!("{own} SELECT ?l {{ ?l ex:Line.at '2021-03-25T15:30:00Z'^^xsd:dateTime }}");
    assert_eq!(rows(&ds, &q), ["_1"]);
    // each warning says what works
    let text = "2021-03-25T15:30:00.000Z";
    for (test, better) in [
        (
            format!("STR(?t) = '{text}'"),
            "STR(?t) = '2021-03-25T15:30:00Z'",
        ),
        (
            format!("?t = '{text}'"),
            "?t = '2021-03-25T15:30:00.000Z'^^xsd:dateTime",
        ),
    ] {
        let q = |test: &str| format!("{own} SELECT ?l {{ ?l ex:Line.at ?t FILTER({test}) }}");
        let (found, warnings) = run(&ds, &q(&test), &options);
        assert_eq!((found.len(), warnings.len()), (0, 1), "{test}");
        let better = better.replace('\'', "\"");
        let said = better.split(" = ").last().unwrap();
        assert!(warnings[0].contains(said), "{warnings:?}");
        assert_eq!(rows(&ds, &q(&better)), ["_1"]);
    }
}

#[test]
fn small_decimals() {
    let ds = more();
    let q = |select: &str, test: &str| {
        format!(
            "PREFIX ex: <http://example.org/cim#> SELECT {select} {{ ?l ex:Line.price ?v {test} }}"
        )
    };
    let small = "0.0033333333333333335";
    let both = [format!("_1 {small}"), "_2 50.0".into()];
    assert_eq!(rows(&ds, &q("?l ?v", "FILTER(?v < 1000)")), both);
    assert_eq!(
        rows(&ds, &q("(MIN(?v) < 1 && SUM(?v) > 50 AS ?x)", "")),
        ["true"]
    );
    let min = "{ SELECT (MIN(?p) AS ?v) { ?x ex:Line.price ?p } }";
    assert_eq!(rows(&ds, &q("?l", min)), ["_1"]);
}

#[test]
fn prefixes() {
    let ds = more();
    let (found, warnings) = run(&ds, "SELECT ?l { ?l a ex:Line }", &QueryOptions::default());
    assert_eq!(found, ["_1", "_2"]);
    assert_eq!(warnings.len(), 1);
    assert!(
        warnings[0].contains("<http://other.org/cim#Line>"),
        "{warnings:?}"
    );
    // clear, or the same name is not there
    let q = "PREFIX ex: <http://example.org/cim#> SELECT ?l { ?l a ex:Line }";
    assert_eq!(rows(&ds, q), ["_1", "_2"]);
    assert_eq!(rows(&ds, "SELECT ?l { ?l ex:Line.r ?r }"), NONE);
}

#[test]
fn language_tags() {
    let ds = files(&[(
        "a",
        r##"<c:Line rdf:ID="_1"><c:Thing.name xml:lang="en-GB">four</c:Thing.name></c:Line>"##,
    )]);
    assert_eq!(
        rows(&ds, "SELECT ?l { ?l ex:Thing.name 'four'@en-GB }"),
        ["_1"]
    );
    for test in [
        "LANG(?n) = 'en-GB'",
        "'en-GB' = LANG(?n)",
        "!(LANG(?n) != 'en-GB')",
        "LANG(?n) IN ('fr', 'en-GB')",
        "SAMETERM(LANG(?n), 'en-GB')",
        "STRENDS(LANG(?n), 'GB')",
        "LANGMATCHES(LANG(?n), 'en-GB')",
    ] {
        let q = format!("SELECT ?l {{ ?l ex:Thing.name ?n FILTER({test}) }}");
        assert_eq!(rows(&ds, &q), ["_1"], "{test}");
    }
    let q = "SELECT ?l { ?l ex:Thing.name ?n BIND(LANG(?n) AS ?t) FILTER(?t = 'en-GB') }";
    assert_eq!(rows(&ds, q), ["_1"]);
}

/// The process survives all of them, also on a thread with a small stack.
#[test]
fn long_queries() {
    let ds = dataset();
    let filter = |e: &str| format!("ASK {{ ?l ex:Line.r ?r FILTER({e}) }}");
    let nested = |n: usize| filter(&format!("{}?r > 1{}", "(".repeat(n), ")".repeat(n)));
    let or = |n: usize| filter(&vec!["?r = 1.5"; n].join(" || "));
    std::thread::scope(|s| {
        let small = std::thread::Builder::new().stack_size(1 << 18);
        let test = || {
            assert!(ask(&ds, &or(3_000)) && ask(&ds, &nested(900)));
            // long, but not nested
            assert!(ask(
                &ds,
                &filter(&format!("?r IN ({} 1.5)", "1, ".repeat(100_000)))
            ));
            let deep = [
                or(100_000),
                nested(100_000),
                // no IRI, although it looks like one
                filter(&format!(
                    "?r<{}1>0{}",
                    "(".repeat(100_000),
                    ")".repeat(100_000)
                )),
                filter(&format!("ex:a\\'{}", "(".repeat(100_000))),
                filter(&format!("{}?r{}", "!(".repeat(30), ")".repeat(30))),
                filter(&format!("{}?r", "! ".repeat(1_100_000))),
                format!("ASK {{ {} }}", "FILTER(1) ".repeat(100_000)),
                format!("ASK {{ {} }}", "?l ex:Line.r ?r . ".repeat(100_000)),
                format!("ASK {{ ?l {}ex:Line.r ?r }}", "ex:Line.r/".repeat(50_000)),
            ];
            for q in deep {
                let e = query(&ds, &q, &QueryOptions::default()).unwrap_err();
                assert!(matches!(e, QueryError::Unsupported(_)), "{e}");
            }
            let types = format!(
                "SELECT ({}?r{} AS ?x) {{ ?l ex:Line.r ?r }}",
                "DATATYPE(STR(".repeat(200),
                "))".repeat(200)
            );
            assert_eq!(rows(&ds, &types).len(), 3);
            // some brackets in text and IRIs do not matter
            let q = format!(
                "ASK {{ BIND('{0}' AS ?a) BIND(<http://x/{0}> AS ?b) }} # {0}",
                "((".repeat(2_000)
            );
            assert!(ask(&ds, &q));
        };
        small.spawn_scoped(s, test).unwrap().join().unwrap();
    });
}

/// Skipped without the files of ENTSO-E.
#[test]
fn grid_and_network_codes() {
    let entsoe = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let model = entsoe.join("models/relicapgrid/Instance/Belgovia");
    if !model.is_dir() {
        return;
    }
    let mut r = Registry::new();
    let profiles = [
        "cgmes-3.0/CGMES/RDFS",
        "ncp-2.5.0/NCP/RDFS",
        "ncp-2.5.0/NCP/PROF",
    ];
    let profiles = profiles.map(|p| Source::dir(entsoe.join("profiles").join(p)));
    r.load("set", &profiles).unwrap();
    let load = |folders: &[&str]| {
        let folders = folders.iter().map(|f| model.join(f).join("cimxml"));
        let files = folders.flat_map(|f| std::fs::read_dir(f).unwrap().map(|e| e.unwrap().path()));
        let xml = files.filter(|f| f.extension().is_some_and(|e| e == "xml"));
        let inputs: Vec<_> = xml.map(Input::Path).collect();
        read(&r, &inputs, &ReadOptions::default()).unwrap().dataset
    };
    let (grid, both) = (load(&["Grid"]), load(&["Grid", "NetworkCode"]));
    for p in [
        "Switch.open",
        "RotatingMachine.p",
        "Terminal.ConductingEquipment",
    ] {
        let cim = "PREFIX cim: <http://iec.ch/TC57/CIM100#>";
        let q = format!("{cim} SELECT ?x ?v {{ ?x cim:{p} ?v }}");
        let want = rows(&grid, &q);
        assert!(!want.is_empty(), "{p}");
        assert_eq!(rows(&both, &q), want, "{p}");
    }
}

/// Only an address has something that the profiles do not know.
#[test]
fn undeclared_in_a_compound() {
    let ds = files(&[(
        "a",
        r##"<c:Line rdf:ID="_1"><c:Line.address><c:Address><x:Street>Main</x:Street></c:Address></c:Line.address></c:Line>"##,
    )]);
    let q = "SELECT ?s { ?l ex:Line.address ?a . ?a ext:Street ?s }";
    assert_eq!(rows(&ds, q), ["'Main'"]);
    assert_eq!(rows(&ds, "SELECT ?s { ?a ext:Street ?s }"), ["'Main'"]);
}

/// References do not change what a model, a class or a property is.
#[test]
fn kinds() {
    let refer = r##"<x:Ref rdf:ID="_ref"><x:Ref.to rdf:resource="urn:uuid:a"/><x:Ref.to rdf:resource="http://example.org/cim#Line"/><x:Ref.to rdf:resource="http://example.org/cim#Line.r"/></x:Ref>"##;
    let (plain, ds) = (dataset(), files(&[("a", A), ("b", B), ("c", refer)]));
    for q in [
        "SELECT ?m { GRAPH ?m { <#_2> a ex:Line } }",
        "SELECT ?m { ?m a md:FullModel FILTER(?m = <urn:uuid:a>) }",
        "SELECT ?m { ?m a md:FullModel FILTER(STR(?m) = 'urn:uuid:a') }",
        "SELECT ?c { <#_2> a ?c }",
        "SELECT ?p { <#_3> ?p ?r FILTER(isNumeric(?r)) }",
    ] {
        let want = rows(&plain, q);
        assert!(want.len() == 1 && want[0].starts_with('<'), "{want:?}");
        assert_eq!(rows(&ds, q), want, "{q}");
    }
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
    // as the file writes it
    let (found, warnings) = run(&ds, "SELECT ?l { ?l ex:Line.r '1.50' }", &options);
    assert_eq!((found, warnings), (vec!["_1".to_owned()], vec![]));
    for test in ["?r = '1.50'", "STR(?r) = '1.50'", "?r IN ('1.50')"] {
        let q = format!("SELECT ?l {{ ?l ex:Line.r ?r FILTER({test}) }}");
        let (found, warnings) = run(&ds, &q, &options);
        assert_eq!((found.len(), warnings.len()), (0, 1), "{test}");
        assert!(warnings[0].ends_with("write \"1.5\""), "{warnings:?}");
        let (found, warnings) = run(&ds, &q.replace("1.50", "1.5"), &options);
        assert_eq!((found.len(), warnings.len()), (1, 0), "{test}");
    }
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
            "SELECT ?l { ?l ext:Thing.color ?c FILTER(CONTAINS(?c, 'red')) }",
            "Thing.color is an enumeration, so CONTAINS(?c) is an error for each value, not text: write CONTAINS(STR(?c))",
        ),
        (
            "SELECT ?l { ?p ex:Pin.Line ?l FILTER(REGEX(?l, '1')) }",
            "Pin.Line is an association",
        ),
        (
            "SELECT ?l { ?l a ex:Line FILTER(STRLEN(CONCAT('x', ?l)) > 1) }",
            "?l is an object, so CONCAT(?l)",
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
fn group_concat() {
    let ds = dataset();
    // the standard has no value for these, but RDF4J joins them
    for values in [Values::Typed, Values::Text] {
        let options = QueryOptions {
            values,
            ..Default::default()
        };
        let one = |what: &str, pattern: &str| {
            let q = format!("SELECT (GROUP_CONCAT({what}; separator='|') AS ?x) {{ {pattern} }}");
            let (mut found, warnings) = run(&ds, &q, &options);
            assert_eq!((found.len(), warnings.len()), (1, 0), "{q}: {warnings:?}");
            found.remove(0)
        };
        assert_eq!(
            one("?l", "?p a ex:Pin ; ex:Pin.Line ?l FILTER(?l = <#_1>)"),
            "'_1|_1'"
        );
        assert_eq!(
            one("DISTINCT ?l", "?p ex:Pin.Line ?l FILTER(?l = <#_1>)"),
            "'_1'"
        );
        assert_eq!(
            one("?c", "?l ext:Thing.color ?c"),
            "'http://example.org/cim#Color.red'"
        );
        assert_eq!(one("?r", "?l ex:Line.r ?r FILTER(?l = <#_1>)"), "'1.5'");
        assert_eq!(one("?n", "?l ex:Thing.name ?n"), "'one'");
        assert_eq!(one("?n", "?l ex:Thing.name ?n FILTER(false)"), "''");
    }
}

/// Look-ups give the same as the definition of a join, also for variables without a value.
#[test]
fn joins_without_values() {
    let ds = dataset();
    // the second row has no ?l, so it fits all
    let q = "SELECT ?n ?l ?r { { SELECT ?n (SAMPLE(?x) AS ?l) { VALUES (?n ?x) { (1 <#_1>) (2 UNDEF) } } GROUP BY ?n } \
             ?l ex:Line.r ?r } ORDER BY ?n ?l";
    let all = ["1 _1 1.5", "2 _1 1.5", "2 _2 'abc'", "2 _3 0.1234567890123"];
    assert_eq!(rows(&ds, q), all);
    let q = "SELECT ?n ?l ?r { VALUES ?n { 1 2 } OPTIONAL { VALUES (?n ?l) { (1 <#_1>) } } OPTIONAL { ?l ex:Line.r ?r } } \
             ORDER BY ?n ?l";
    assert_eq!(rows(&ds, q), all);
    let q = "SELECT DISTINCT ?g { GRAPH ?g { ?s ?p ?o } } ORDER BY ?g";
    assert_eq!(rows(&ds, q).len(), 2);
    assert_eq!(rows(&ds, &q.replace(" ORDER BY ?g", "")).len(), 2);
}

/// OPTIONAL inside one another, with what cannot be a look-up. It would not end if planning took twice as long for each.
#[test]
fn nested_optional() {
    let mut pattern = "?l ex:Line.r ?r".to_owned();
    for n in 0..40 {
        pattern = format!("?l a ?c{n} MINUS {{ ?l ex:Thing.name 'x' }} OPTIONAL {{ {pattern} }}");
    }
    let q = format!("SELECT DISTINCT ?l {{ {pattern} }}");
    // OPTIONAL leaves out nothing
    let plain = "SELECT DISTINCT ?l { ?l a ?c MINUS { ?l ex:Thing.name 'x' } }";
    let ds = dataset();
    let sorted = |q: &str| {
        let mut all: Vec<_> = rows(&ds, q).iter().map(|r| format!("{r:?}")).collect();
        all.sort();
        all
    };
    let found = sorted(&q);
    assert!(!found.is_empty());
    assert_eq!(found, sorted(plain));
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
        ("SELECT * { ?s ?p ?o LATERAL { ?o ?q ?r } }", "LATERAL"),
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
            "SELECT * { ?s ?p ?o FILTER(REGEX(STR(?o), '^\\\\w{1,20}')) }",
            "too large",
        ),
        (
            "SELECT * { ?s ?p ?o FILTER(REGEX(STR(?o), '[a&&b]')) }",
            "&& in a class",
        ),
        ("SELECT (REPLACE('a', 'a', '$') AS ?x) {}", "replacement"),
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
        // without the timeout these would not end
        let e = query(&ds, &q, &options).unwrap_err();
        assert!(matches!(e, QueryError::Timeout(_)), "{q}: {e}");
    }
    // the time can also end inside EXISTS, which must not count as an answer
    let q = "ASK { <#_1> ex:Line.r ?z FILTER NOT EXISTS { ALL FILTER(STR(?a) = 'nothing') } }"
        .replace("ALL", &all.join(" . "));
    for n in 0..12 {
        let options = QueryOptions {
            timeout: Some(Duration::from_millis(20 + 9 * n)),
            ..QueryOptions::default()
        };
        let e = query(&ds, &q, &options);
        assert!(matches!(e, Err(QueryError::Timeout(_))), "{e:?}");
    }
    // a query that is fast enough does not wait
    let start = std::time::Instant::now();
    let options = QueryOptions {
        timeout: Some(Duration::from_secs(60)),
        ..QueryOptions::default()
    };
    assert_eq!(run(&ds, "SELECT ?p { ?p a ex:Pin }", &options).0.len(), 3);
    assert!(start.elapsed() < Duration::from_secs(60));
}

/// `rdfs:subClassOf` of the profiles, which no file says.
#[test]
fn hierarchy() {
    let ds = dataset();
    let count = |q: &str| rows(&ds, q).len();
    let named = count("SELECT * { ?c rdfs:subClassOf ?d }");
    assert!(named > 0);
    assert_eq!(
        count("SELECT * { GRAPH <urn:uuid:a> { ?c rdfs:subClassOf ?d } }"),
        named
    );
    // only what files say
    let sub = "FILTER(?p = rdfs:subClassOf)";
    for q in [
        &format!("SELECT * {{ ?s ?p ?o {sub} }}"),
        &format!("SELECT * {{ GRAPH ?g {{ ?s ?p ?o {sub} }} }}"),
        "SELECT * { ex:Line ?p ?o }",
        "SELECT * { ex:Line !rdf:type ?o }",
        // however the variable gets the value
        "SELECT * { VALUES ?p { rdfs:subClassOf } ?s ?p ?o }",
        "SELECT * { ?s ?p ?o VALUES ?p { rdfs:subClassOf } }",
        "SELECT * { BIND(rdfs:subClassOf AS ?p) OPTIONAL { ?s ?p ?o } FILTER(BOUND(?s)) }",
    ] {
        assert_eq!(rows(&ds, q), NONE, "{q}");
    }
    // also together with a path along the classes, which has to find them
    let all = "SELECT ?g ?s ?p ?o { GRAPH ?g { ?s ?p ?o } }";
    let path = "GRAPH ?g { ?x a/rdfs:subClassOf* ex:Thing }";
    let things = count(&format!("SELECT DISTINCT ?g ?x {{ {path} }}"));
    assert!(things > 2);
    for q in [
        format!("SELECT ?g ?s ?p ?o {{ GRAPH ?g {{ ?s ?p ?o }} FILTER EXISTS {{ {path} }} }}"),
        format!(
            "SELECT ?g ?s ?p ?o {{ GRAPH ?g {{ ?s ?p ?o }} FILTER(!EXISTS {{ {path} FILTER(?x = 1) }}) }}"
        ),
    ] {
        assert_eq!(rows(&ds, &q), rows(&ds, all), "{q}");
    }
    let q = format!(
        "SELECT DISTINCT ?g ?x {{ {path} FILTER NOT EXISTS {{ GRAPH ?g {{ ?x (!rdf:type|^rdf:type)/rdfs:subClassOf ?d }} }} }}"
    );
    assert_eq!(rows(&ds, &q).len(), things);
    let q = format!("SELECT * {{ {path} . ex:Line !rdf:type ?o }}");
    assert_eq!(rows(&ds, &q), NONE);
    // the way to the old result
    let q = "SELECT ?s ?p ?o { { ?s ?p ?o } UNION { ?s rdfs:subClassOf ?o . BIND(rdfs:subClassOf AS ?p) } }";
    let alone = count("SELECT * { ?s ?p ?o }");
    assert_eq!(count(q), alone + named);
}

/// `rdfs:subClassOf` that a file says itself.
#[test]
fn hierarchy_of_a_file() {
    let body = r##"<x:New rdf:ID="_c"><s:subClassOf xmlns:s="http://www.w3.org/2000/01/rdf-schema#" rdf:resource="http://example.org/cim#Line"/></x:New>"##;
    let ds = files(&[("a", body)]);
    let own = "SELECT ?s ?o { ?s ?p ?o FILTER(?p = rdfs:subClassOf) }";
    assert_eq!(rows(&ds, own).len(), 1);
    let q = "SELECT ?c { ?c rdfs:subClassOf ex:Line }";
    assert_eq!(rows(&ds, q), ["_c"]);
    let q = "SELECT ?c { <#_c> rdfs:subClassOf+ ex:Thing }";
    assert_eq!(rows(&ds, q).len(), 1);
}

/// Graphs with the names of files.
#[test]
fn graphs_of_files() {
    let ds = dataset();
    let ids: Vec<_> = ds.instances().map(|i| i.id()).collect();
    let by_file = QueryOptions {
        graphs: Graphs::Files,
        ..QueryOptions::default()
    };
    let q = "SELECT DISTINCT ?g { GRAPH ?g { ?s ?p ?o } }";
    assert_eq!(rows(&ds, q), ["<urn:uuid:a>", "<urn:uuid:b>"]);
    assert_eq!(run(&ds, q, &by_file).0, ["<file:a>", "<file:b>"]);
    assert_eq!(graph_name(&ds, ids[0], Graphs::Models), "urn:uuid:a");
    assert_eq!(graph_name(&ds, ids[1], Graphs::Files), "file:b");
    // the header still is about the model
    let q = "SELECT ?m ?l { GRAPH <file:a> { ?m a md:FullModel . ?l ex:Line.r 1.5e0 } }";
    assert_eq!(run(&ds, q, &by_file).0, ["<urn:uuid:a> _1"]);
    let q = "SELECT ?l FROM <file:b> { ?l ex:Thing.name ?n }";
    assert_eq!(run(&ds, q, &by_file).0, ["_1"]);
    let e = query(
        &ds,
        "SELECT ?l FROM <urn:uuid:b> { ?l ex:Thing.name ?n }",
        &by_file,
    );
    assert!(matches!(e, Err(QueryError::UnknownGraph(m)) if m == "urn:uuid:b"));

    // the same model id: one graph, or one for each file
    let ds = {
        let same = |name: &str, body: &str| {
            let text = format!(
                r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#"><md:FullModel rdf:about="urn:uuid:m"/>{body}</rdf:RDF>"##
            );
            Input::Bytes {
                name: name.into(),
                data: text.into_bytes(),
            }
        };
        let line = r##"<c:Line rdf:ID="_1"><c:Line.r>1</c:Line.r></c:Line>"##;
        let pin = r##"<c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_1"/></c:Pin>"##;
        // the last one has no header, and nothing else
        let none = Input::Bytes {
            name: "x/n o.xml".into(),
            data: br##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/>"##
                .to_vec(),
        };
        let other = Input::Bytes {
            name: "x/n o.xml".into(),
            data: format!(r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#">{line}</rdf:RDF>"##).into_bytes(),
        };
        let r = registry();
        let all = [same("eq", line), same("ssh", pin), none, other];
        read(&r, &all, &ReadOptions::default()).unwrap().dataset
    };
    let both = "SELECT ?g { GRAPH ?g { ?p ex:Pin.Line ?l . ?l ex:Line.r ?r } }";
    assert_eq!(rows(&ds, both), ["<urn:uuid:m>"]);
    assert_eq!(run(&ds, both, &by_file).0, NONE);
    let names = "SELECT DISTINCT ?g { GRAPH ?g { ?s ?p ?o } }";
    assert_eq!(rows(&ds, names), ["<file:x/n%20o.xml#2>", "<urn:uuid:m>"]);
    let all = ["<file:eq>", "<file:ssh>", "<file:x/n%20o.xml#2>"];
    assert_eq!(run(&ds, names, &by_file).0, all);
    // a file without a header can be named
    let q = "SELECT ?r { GRAPH <file:x/n%20o.xml#2> { ?l ex:Line.r ?r } }";
    assert_eq!(rows(&ds, q), ["1.0"]);
    let last = ds.instances().last().unwrap().id();
    assert_eq!(graph_name(&ds, last, Graphs::Models), "file:x/n%20o.xml#2");
}
