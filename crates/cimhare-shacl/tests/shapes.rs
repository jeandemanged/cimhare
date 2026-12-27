// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Each part of SHACL on small files.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_io::{Input, ReadOptions, read};
use cimhare_meta::{Registry, Source};
use cimhare_shacl::*;
use cimhare_store::Dataset;
use std::sync::Arc;

const A: &str = r##"
  <c:Line rdf:ID="_1"><c:Line.r>1.5</c:Line.r><c:Thing.name>one</c:Thing.name><x:Thing.color rdf:resource="http://example.org/cim#Color.red"/></c:Line>
  <c:Line rdf:ID="_2"><c:Line.r>abc</c:Line.r><c:Line.address><c:Address><x:Street>Main</x:Street></c:Address></c:Line.address></c:Line>
  <c:Line rdf:ID="_3"><c:Line.r>-2</c:Line.r><c:Thing.name>three</c:Thing.name><x:extra>1</x:extra></c:Line>
  <c:Pin rdf:ID="_p"><c:Thing.name>p</c:Thing.name><c:Pin.Line rdf:resource="#_1"/></c:Pin>"##;
const B: &str = r##"
  <c:Line rdf:about="#_1"><c:Thing.name>other</c:Thing.name></c:Line>
  <c:Pin rdf:ID="_q"><c:Pin.Line rdf:resource="#_1"/></c:Pin>
  <c:Pin rdf:ID="_s"><c:Pin.Line rdf:resource="#_p"/></c:Pin>"##;
const PREFIXES: &str = "@prefix sh: <http://www.w3.org/ns/shacl#> . @prefix c: <http://example.org/cim#> . @prefix x: <http://example.org/ext#> .
@prefix s: <http://example.org/shapes#> . @prefix xsd: <http://www.w3.org/2001/XMLSchema#> . @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> . @prefix dcat: <http://www.w3.org/ns/dcat#> .\n";

fn dataset(all: &[(&str, &str)]) -> Dataset {
    let mut r = Registry::new();
    let source = |name: &str, data: &str| Source::Bytes {
        name: name.into(),
        data: data.into(),
    };
    let eq = include_str!("../../../tests/data/rdfs/new-eq.rdf");
    let ssh = include_str!("../../../tests/data/rdfs/old-ssh.rdf");
    r.load("test", &[source("eq", eq), source("ssh", ssh)])
        .unwrap();
    let input = |(name, body): &(&str, &str)| {
        let data = format!(
            r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
            <md:FullModel rdf:about="urn:uuid:{name}"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>{body}</rdf:RDF>"##
        );
        bytes(name, &data)
    };
    let all: Vec<_> = all.iter().map(input).collect();
    read(&r, &all, &ReadOptions::default()).unwrap().dataset
}
fn bytes(name: &str, data: &str) -> Input {
    Input::Bytes {
        name: name.into(),
        data: data.into(),
    }
}
fn shapes(files: &[(&str, &str)]) -> Arc<Shapes> {
    let file = |(name, body): &(&str, &str)| bytes(name, &format!("{PREFIXES}{body}"));
    let files: Vec<_> = files.iter().map(file).collect();
    Arc::new(Shapes::load(&files).unwrap())
}
/// Object, property and value of each result, sorted; nothing may be left out.
fn check(ds: &Dataset, body: &str) -> Vec<String> {
    let shapes = shapes(&[("test.ttl", body)]);
    assert_eq!(shapes.problems(), [], "{body}");
    lines(ds, &together(ds, &shapes))
}
fn together(ds: &Dataset, shapes: &Arc<Shapes>) -> Report {
    let options = ValidateOptions {
        scope: Some(Scope::Together),
        ..ValidateOptions::default()
    };
    validate(ds, shapes, &options)
}
fn lines(ds: &Dataset, r: &Report) -> Vec<String> {
    let line = |x: ValidationResult<'_>| {
        let value = x.value().map_or("-".into(), |v| v.text(ds));
        let property = x.property().unwrap_or("-".into());
        format!("{} {property} {value} {}", x.object(ds), x.constraint())
    };
    let mut all: Vec<_> = r.results().map(line).collect();
    all.sort();
    all
}
/// Results of a constraint on a property of all lines.
fn on_line(path: &str, constraint: &str) -> Vec<String> {
    let ds = dataset(&[("a", A)]);
    let body = format!(
        "s:S a sh:NodeShape ; sh:targetClass c:Line ; sh:property s:P . s:P a sh:PropertyShape ; sh:path {path} ; {constraint} ."
    );
    check(&ds, &body)
}
const NONE: [&str; 0] = [];

#[test]
fn counts() {
    let r = on_line("c:Thing.name", "sh:minCount 1");
    assert_eq!(r, ["_2 Thing.name - MinCount"]);
    assert_eq!(
        on_line("c:Thing.name", "sh:minCount 0 ; sh:maxCount 1"),
        NONE
    );
    assert_eq!(on_line("x:extra", "sh:maxCount 0"), ["_3 extra - MaxCount"]);
    // the values of all files together
    let ds = dataset(&[("a", A), ("b", B)]);
    let s = shapes(&[(
        "n.ttl",
        "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:maxCount 1 ; sh:message 'one name' ; sh:name 'N' ; sh:severity sh:Warning .",
    )]);
    let r = together(&ds, &s);
    assert_eq!(lines(&ds, &r), ["_1 Thing.name - MaxCount"]);
    let x = r.result(0);
    assert_eq!((x.message().as_str(), x.shape().name()), ("one name", "N"));
    assert_eq!(x.expected(), "at most 1 allowed, has 2");
    assert_eq!(
        (x.severity(), x.class()),
        (&Severity::Warning, Some("Line"))
    );
    assert_eq!(x.property_iri(), Some("http://example.org/cim#Thing.name"));
    assert_eq!(x.file().name(), "n.ttl");
    // the file that defines the object
    let name = |x: ValidationResult<'_>| ds.instance(x.instance().unwrap()).info().name.clone();
    assert_eq!(name(x), "a");
    // and each file by itself has one
    let options = ValidateOptions {
        scope: Some(Scope::Instance),
        ..ValidateOptions::default()
    };
    let r = validate(&ds, &s, &options);
    assert!(r.conforms());
    assert_eq!((r.runs().len(), r.runs()[0].scope()), (2, Scope::Instance));
}

#[test]
fn values() {
    let r = on_line("c:Line.r", "sh:datatype xsd:float");
    assert_eq!(r, ["_2 Line.r abc Datatype"]);
    assert_eq!(on_line("c:Line.r", "sh:datatype xsd:string").len(), 3);
    assert_eq!(on_line("c:Thing.name", "sh:datatype xsd:string"), NONE);
    let r = on_line("c:Line.r", "sh:minInclusive 0.0");
    // what cannot be compared does not conform either
    assert_eq!(
        r,
        ["_2 Line.r abc MinInclusive", "_3 Line.r -2 MinInclusive"]
    );
    let r = on_line("c:Line.r", "sh:maxExclusive 1.5");
    assert_eq!(
        r,
        ["_1 Line.r 1.5 MaxExclusive", "_2 Line.r abc MaxExclusive"]
    );
    let r = on_line("c:Line.r", "sh:minExclusive -2 ; sh:maxInclusive 1.5");
    assert_eq!(r.len(), 3, "{r:?}");
    let r = on_line("c:Thing.name", "sh:minLength 4");
    assert_eq!(r, ["_1 Thing.name one MinLength"]);
    let r = on_line("c:Thing.name", "sh:maxLength 4");
    assert_eq!(r, ["_3 Thing.name three MaxLength"]);
    assert_eq!(on_line("x:Thing.color", "sh:in (c:Color.red)"), NONE);
    let r = on_line("x:Thing.color", "sh:in (c:Color.blue)");
    assert_eq!(r, ["_1 Thing.color Color.red In"]);
    let r = on_line("c:Thing.name", "sh:in ('one' 'two')");
    assert_eq!(r, ["_3 Thing.name three In"]);
    let r = on_line("c:Thing.name", "sh:hasValue 'one'");
    assert_eq!(r, ["_2 Thing.name - HasValue", "_3 Thing.name - HasValue"]);
    // types derived from integer, as limits and of values
    for t in ["int", "long", "nonNegativeInteger", "unsignedByte"] {
        let r = on_line("c:Line.r", &format!("sh:minInclusive '0'^^xsd:{t}"));
        assert_eq!(r.len(), 2, "{t}: {r:?}");
    }
    let typed = |t: &str| on_node(&format!("sh:in (1) ; sh:datatype xsd:{t}"));
    assert_eq!(typed("nonNegativeInteger"), NONE);
    assert_eq!(typed("byte"), NONE);
    assert_eq!(typed("negativeInteger").len(), 1);
}
/// Of a constraint on the number 1.
fn on_node(constraint: &str) -> Vec<String> {
    let body = format!("s:S a sh:NodeShape ; sh:targetNode 1 ; {constraint} .");
    check(&dataset(&[("a", A)]), &body)
}

/// Several constraints of one kind are told apart.
#[test]
fn several() {
    let ds = dataset(&[("a", A)]);
    let s = shapes(&[(
        "t.ttl",
        "s:P a sh:PropertyShape ; sh:targetNode <urn:uuid:x> ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:hasValue 'one' , 'three' .",
    )]);
    let r = together(&ds, &s);
    let mut all: Vec<_> = r
        .results()
        .filter(|x| x.object(&ds).starts_with('_'))
        .map(|x| format!("{} {}", x.object(&ds), x.expected()))
        .collect();
    all.sort();
    let lacks = |o: &str, v: &str| format!("{o} must have the value {v}");
    assert_eq!(
        all,
        [
            lacks("_1", "three"),
            lacks("_2", "one"),
            lacks("_2", "three"),
            lacks("_3", "one")
        ]
    );
}

#[test]
fn nodes() {
    assert_eq!(on_line("x:Thing.color", "sh:nodeKind sh:IRI"), NONE);
    assert_eq!(on_line("c:Thing.name", "sh:nodeKind sh:IRI").len(), 2);
    assert_eq!(on_line("c:Thing.name", "sh:nodeKind sh:Literal"), NONE);
    assert_eq!(on_line("c:Line.address", "sh:nodeKind sh:BlankNode"), NONE);
    assert_eq!(on_line("c:Line.address", "sh:nodeKind sh:IRI").len(), 1);
    let ds = dataset(&[("a", A), ("b", B)]);
    let r = check(
        &ds,
        "s:P a sh:PropertyShape ; sh:targetClass c:Pin ; sh:path c:Pin.Line ; sh:class c:Line .",
    );
    assert_eq!(r, ["_s Pin.Line _p Class"]);
    // the superclass of the profiles
    let r = check(
        &ds,
        "s:P a sh:PropertyShape ; sh:targetClass c:Pin ; sh:path c:Pin.Line ; sh:class c:Thing .",
    );
    assert_eq!(r, NONE);
}

#[test]
fn paths() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let on = |path: &str, constraint: &str| {
        let body = format!(
            "s:P a sh:PropertyShape ; sh:targetClass c:Pin ; sh:path {path} ; {constraint} ."
        );
        check(&ds, &body)
    };
    let r = on("(c:Pin.Line rdf:type)", "sh:in (c:Line)");
    assert_eq!(r, ["_s Pin.Line/rdf:type http://example.org/cim#Pin In"]);
    let r = on("[sh:inversePath c:Pin.Line]", "sh:maxCount 0");
    assert_eq!(r, ["_p ^Pin.Line - MaxCount"]);
    let r = on(
        "[sh:alternativePath (c:Thing.name c:Line.r)]",
        "sh:minCount 1",
    );
    let none = |o: &str| format!("{o} Thing.name|Line.r - MinCount");
    assert_eq!(r, [none("_q"), none("_s")]);
    // each file by itself, one after the other: what was looked up in one is not used for another
    let line =
        |id: &str| format!(r#"<c:Line rdf:ID="{id}"><c:Thing.name>{id}</c:Thing.name></c:Line>"#);
    let body = |k: usize| {
        (0..9)
            .map(|n| line(&format!("_{k}{n}")))
            .collect::<String>()
    };
    let bodies: Vec<_> = (1..5).map(body).collect();
    let files: Vec<_> = ["a", "b", "c", "d"]
        .into_iter()
        .zip(bodies.iter().map(String::as_str))
        .collect();
    let back = "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path (c:Thing.name [sh:inversePath c:Thing.name]) ; sh:minCount 1 .";
    let options = ValidateOptions {
        scope: Some(Scope::Instance),
        threads: 1,
        ..ValidateOptions::default()
    };
    let many = dataset(&files);
    let r = validate(&many, &shapes(&[("t.ttl", back)]), &options);
    assert_eq!((r.runs().len(), lines(&many, &r).len()), (4, 0));
    let r = check(
        &dataset(&[("a", A)]),
        "s:S a sh:NodeShape ; sh:targetClass c:Line ; sh:property [ sh:path (c:Line.address x:Street) ; sh:in ('Side') ] .",
    );
    assert_eq!(r, ["_2 Line.address/Street Main In"]);
}

#[test]
fn logic() {
    let r = on_line(
        "c:Thing.name",
        "sh:or ([sh:in ('one')] [sh:minLength 9]) ; sh:message 'm'",
    );
    assert_eq!(r, ["_3 Thing.name three Or"]);
    let r = on_line("c:Thing.name", "sh:and ([sh:minLength 1] [sh:maxLength 3])");
    assert_eq!(r, ["_3 Thing.name three And"]);
    let r = on_line(
        "c:Thing.name",
        "sh:xone ([sh:minLength 1] [sh:maxLength 3])",
    );
    assert_eq!(r, ["_1 Thing.name one Xone"]);
    let r = on_line("c:Thing.name", "sh:not [sh:in ('one')]");
    assert_eq!(r, ["_1 Thing.name one Not"]);
    let r = on_line("c:Thing.name", "sh:node [sh:in ('one')]");
    assert_eq!(r, ["_3 Thing.name three Node"]);
    let r = on_line(
        "c:Thing.name",
        "sh:qualifiedValueShape [sh:in ('one')] ; sh:qualifiedMinCount 1",
    );
    let few = |o: &str| format!("{o} Thing.name - QualifiedMinCount");
    assert_eq!(r, [few("_2"), few("_3")]);
    let ds = dataset(&[("a", A)]);
    let r = check(
        &ds,
        "s:S a sh:NodeShape ; sh:targetClass c:Line ; sh:closed true ; sh:ignoredProperties (rdf:type c:Line.address x:Thing.color) ;
         sh:property [ sh:path c:Line.r ] , [ sh:path c:Thing.name ] .",
    );
    assert_eq!(r, ["_3 extra 1 Closed"]);
    let less = |c: &str| on_line("c:Line.r", c);
    // text and a number have no order
    assert_eq!(less("sh:lessThan x:extra"), ["_3 Line.r -2 LessThan"]);
    assert_eq!(less("sh:lessThan c:Line.r").len(), 3);
    assert_eq!(
        less("sh:lessThanOrEquals c:Line.r"),
        ["_2 Line.r abc LessThanOrEquals"]
    );
}

#[test]
fn targets() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let found = |target: &str| {
        let body = format!("s:S a sh:NodeShape ; {target} ; sh:in ('never') .");
        let all = check(&ds, &body);
        let first = |l: &String| l.split(' ').next().unwrap().to_owned();
        all.iter().map(first).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(found("sh:targetClass c:Pin"), "_p _q _s");
    // a superclass
    assert_eq!(found("sh:targetClass c:Thing"), "_1 _2 _3 _p _q _s");
    assert_eq!(found("sh:targetSubjectsOf x:extra"), "_3");
    assert_eq!(found("sh:targetObjectsOf c:Pin.Line"), "_1 _p");
    assert_eq!(
        found("sh:targetNode x:extra"),
        "http://example.org/ext#extra"
    );
    assert_eq!(found("sh:deactivated true ; sh:targetClass c:Pin"), "");
    // the shapes for a profile have others for lines
    let more = |name| {
        let s = shapes(&[(
            name,
            "s:S a sh:NodeShape ; sh:targetClass c:Thing ; sh:in ('never') . s:T a sh:NodeShape ; sh:targetClass c:Line .",
        )]);
        together(&ds, &s).len()
    };
    assert_eq!(more("x-Explicit-y.ttl"), 3);
    assert_eq!(more("x-Implicit-y.ttl"), 6);
}

#[test]
fn not_run() {
    let ds = dataset(&[("a", A)]);
    let reasons = |body: &str| {
        let s = shapes(&[("t.ttl", body)]);
        let r = together(&ds, &s);
        assert!(!r.conforms());
        let one = |(f, n): (Option<&str>, &NotRun)| {
            assert_eq!(f, Some("t.ttl"));
            (n.shape().unwrap_or("-").to_owned(), n.reason().to_owned())
        };
        (r.not_run().map(one).collect::<Vec<_>>(), lines(&ds, &r))
    };
    // the rest of the shape is checked
    let (not, found) = reasons(
        "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:minCount 1 ; sh:js 'a' .",
    );
    let shape = "http://example.org/shapes#P".to_owned();
    assert_eq!(not, [(shape, "sh:js is not supported".to_owned())]);
    assert_eq!(found, ["_2 Thing.name - MinCount"]);
    // whether a value conforms to one of two shapes cannot be said if one is not complete
    let (not, found) = reasons(
        "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:or ([sh:in ('one')] [sh:js 'a']) .",
    );
    assert!(not.iter().any(|n| n.1.starts_with("sh:or: ")), "{not:?}");
    assert_eq!(found, NONE);
    for (body, reason) in [
        ("sh:sparql [ sh:select 'x' ]", "sh:sparql: "),
        ("sh:sparql [ sh:message 'x' ]", "without sh:select"),
        (
            "sh:sparql [ sh:select 'SELECT $this { $this a q:x }' ]",
            "the prefix q: is not declared",
        ),
        ("sh:length 3", "sh:length is not a constraint"),
        ("sh:maxCount 1, 2", "more than one sh:maxCount"),
        ("sh:nodeKind s:x", "is not a kind of node"),
        ("sh:node s:P", "refers to itself"),
        ("sh:in 'one'", "sh:in is not a list"),
        (
            "sh:qualifiedValueShape [ sh:deactivated true ; sh:in ('x') ] ; sh:qualifiedMinCount 1",
            "with a deactivated shape",
        ),
    ] {
        let (not, _) = reasons(&format!(
            "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; {body} ."
        ));
        assert!(not.iter().any(|n| n.1.contains(reason)), "{body}: {not:?}");
    }
    // the shape with the part that is missing is known before, and further inside
    let (not, found) = reasons(
        "s:C a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:js 'z' . s:B a sh:NodeShape ; sh:property s:C .
         s:R a sh:NodeShape ; sh:targetClass c:Line ; sh:not s:B .",
    );
    assert!(not.iter().any(|n| n.1.starts_with("sh:not: ")), "{not:?}");
    assert_eq!(found, NONE);
    // very deep
    let deep = format!(
        "{}sh:in ('x'){}",
        "sh:not [ ".repeat(20_000),
        " ]".repeat(20_000)
    );
    let (not, _) = reasons(&format!(
        "s:R a sh:NodeShape ; sh:targetClass c:Line ; {deep} ."
    ));
    assert!(
        not.iter().any(|n| n.1.contains("inside each other")),
        "{not:?}"
    );
    // the same twice is no contradiction
    let ds = dataset(&[("a", A)]);
    let r = check(
        &ds,
        "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:in ('one' 'three'), ('one' 'three') .",
    );
    assert_eq!(r, NONE);
    // shapes for something else do not seem to pass
    let s = shapes(&[(
        "t.ttl",
        "s:P a sh:PropertyShape ; sh:targetClass s:Other ; sh:path s:a ; sh:minCount 1 .",
    )]);
    let r = together(&ds, &s);
    assert!(r.runs().is_empty() && !r.conforms());
    assert!(
        r.not_run()
            .next()
            .unwrap()
            .1
            .reason()
            .contains("profile set")
    );
}

#[test]
fn files() {
    let part = "s:P a sh:PropertyShape ; sh:path c:Thing.name ; sh:minCount 1 .";
    let whole = "s:O a owl:Ontology ; dcat:keyword 'EQ' ; owl:versionIRI <http://example.org/v1> ; owl:imports <http://example.org/part.ttl> , <http://www.w3.org/ns/shacl#> , <http://example.org/gone.ttl> .
         s:S a sh:NodeShape ; sh:targetClass c:Line ; sh:property s:P .";
    let s = shapes(&[("a/part.ttl", part), ("a/whole.ttl", whole)]);
    let [f] = s.files() else {
        panic!("{:?}", s.files())
    };
    assert_eq!((f.name(), f.keyword()), ("whole.ttl", Some("EQ")));
    assert_eq!(f.iri(), Some("http://example.org/v1"));
    assert_eq!(f.shapes().count(), 1);
    let [p] = s.problems() else {
        panic!("{:?}", s.problems())
    };
    assert!(p.shape.is_none() && p.reason.contains("gone.ttl"), "{p:?}");
    let ds = dataset(&[("a", A)]);
    assert_eq!(lines(&ds, &together(&ds, &s)), ["_2 Thing.name - MinCount"]);

    // by itself, and one that is not valid
    let s = shapes(&[("ok.ttl", "s:x s:y s:z ."), ("bad.ttl", "s:x s:y")]);
    assert_eq!(s.files().len(), 1);
    assert_eq!(s.problems()[0].file, "bad.ttl");
    let r = together(&ds, &s);
    let not: Vec<_> = r.not_run().map(|n| n.0).collect();
    assert_eq!(not, [Some("bad.ttl")]);
    // directories inside directories, and what is no input
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("in")).unwrap();
    std::fs::write(dir.path().join("in/s.ttl"), PREFIXES).unwrap();
    std::fs::write(dir.path().join("readme.txt"), "x").unwrap();
    let load = |p: &std::path::Path| Shapes::load(&[Input::path(p)]);
    // a zip with nothing in it
    let empty = [b"PK\x05\x06".as_slice(), &[0; 18]].concat();
    std::fs::write(dir.path().join("docs.zip"), empty).unwrap();
    assert_eq!(load(dir.path()).unwrap().files().len(), 1);
    std::fs::remove_file(dir.path().join("in/s.ttl")).unwrap();
    assert!(matches!(load(dir.path()), Err(ShapesError::NoFiles)));
    let gone = load(&dir.path().join("gone"));
    assert!(matches!(gone, Err(ShapesError::Read(_))));
}

/// Which file an import means, and what runs of files that import each other.
#[test]
fn imports() {
    let ds = dataset(&[("a", A)]);
    let main = |n: usize| {
        format!(
            "s:O{n} a owl:Ontology ; owl:imports <http://example.org/common.ttl> . s:S{n} a sh:NodeShape ; sh:targetClass c:Line ; sh:property s:P ."
        )
    };
    let limit =
        |x: &str| format!("s:P a sh:PropertyShape ; sh:path c:Line.r ; sh:maxInclusive {x} .");
    let (one, two, low, high) = (main(1), main(2), limit("1.0"), limit("2.0"));
    let s = shapes(&[
        ("v1/main1.ttl", &one),
        ("v1/common.ttl", &low),
        ("v2/main2.ttl", &two),
        ("v2/common.ttl", &high),
    ]);
    assert_eq!(s.problems(), []);
    let r = together(&ds, &s);
    let of = |file: &str| {
        let all = r.results().filter(|x| x.file().name() == file);
        all.map(|x| x.object(&ds)).collect::<Vec<_>>()
    };
    assert_eq!((of("main1.ttl").len(), of("main2.ttl").len()), (2, 1));
    // by its IRI from another directory
    let named = format!("<http://example.org/common.ttl> a owl:Ontology . {low}");
    let s = shapes(&[
        ("x/main.ttl", &one),
        ("y/common.ttl", &named),
        ("z/common.ttl", &high),
    ]);
    assert_eq!((s.problems().len(), together(&ds, &s).len()), (0, 2));
    // it could be either
    let s = shapes(&[
        ("x/main.ttl", &one),
        ("y/common.ttl", &low),
        ("z/common.ttl", &high),
    ]);
    let all = s.problems();
    assert!(
        all.iter()
            .any(|p| p.reason.contains("several of the files")),
        "{all:?}"
    );
    assert!(!together(&ds, &s).conforms());

    let part = |own: &str, other: &str, class: &str| {
        format!(
            "s:{own}O a owl:Ontology ; owl:imports <{other}.ttl> , <more.ttl> . s:{own} a sh:NodeShape ; sh:targetClass c:{class} ; sh:property s:P{other} .
             s:P{own} a sh:PropertyShape ; sh:path c:Thing.name ; sh:maxCount 0 ."
        )
    };
    let (a, b) = (part("a", "b", "Line"), part("b", "a", "Pin"));
    let more = "s:M a sh:PropertyShape ; sh:targetClass c:Line ; sh:path x:extra ; sh:maxCount 0 .";
    let s = shapes(&[("a.ttl", &a), ("b.ttl", &b), ("more.ttl", more)]);
    let r = together(&ds, &s);
    let mut all: Vec<_> = r
        .results()
        .map(|x| format!("{} {}", x.file().name(), x.object(&ds)))
        .collect();
    all.sort();
    assert_eq!(all, ["a.ttl _1", "a.ttl _3", "a.ttl _3", "b.ttl _p"]);
}

#[test]
fn chosen_files() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let s = shapes(&[(
        "t.ttl",
        "s:P a sh:PropertyShape ; sh:targetClass c:Pin ; sh:path c:Thing.name ; sh:minCount 1 .",
    )]);
    let ids: Vec<_> = ds.instances().map(|i| i.id()).collect();
    let run = |of: &[usize], threads| {
        let options = ValidateOptions {
            instances: Some(of.iter().map(|n| ids[*n]).collect()),
            threads,
            ..ValidateOptions::default()
        };
        lines(&ds, &validate(&ds, &s, &options))
    };
    let missing = |o: &str| format!("{o} Thing.name - MinCount");
    assert_eq!(run(&[0], 1), NONE);
    assert_eq!(run(&[0, 1], 1), [missing("_q"), missing("_s")]);
    assert_eq!(run(&[0, 1], 4), run(&[0, 1], 1));
    // twice the same
    assert_eq!(run(&[0, 1, 0, 1], 1), run(&[0, 1], 1));
    assert_eq!(run(&[], 1), NONE);
}

/// The class of what a path leads to can be in another equipment file, however the shapes ask for it.
#[test]
fn class_in_another_file() {
    let ds = dataset(&[("a", A), ("b", B)]);
    for ask in [
        "sh:path (c:Pin.Line rdf:type) ; sh:minCount 1",
        "sh:path c:Pin.Line ; sh:property [ sh:path rdf:type ; sh:minCount 1 ]",
        "sh:path c:Pin.Line ; sh:node [ sh:property [ sh:path rdf:type ; sh:minCount 1 ] ]",
    ] {
        let body = format!(
            "s:O a owl:Ontology ; dcat:keyword 'EQ' . s:P a sh:PropertyShape ; sh:targetClass c:Pin ; {ask} ."
        );
        let s = shapes(&[("t.ttl", &body)]);
        let r = validate(&ds, &s, &ValidateOptions::default());
        assert_eq!(r.runs().len(), 2);
        assert_eq!(lines(&ds, &r), NONE, "{ask}");
    }
}

/// What a file runs on that imports shapes for a profile.
#[test]
fn imports_for_a_profile() {
    let ds = dataset(&[("a", A)]);
    let main = "s:O a owl:Ontology ; owl:imports <eq.ttl> . s:S a sh:PropertyShape ; sh:targetClass c:Line ; sh:path x:extra ; sh:maxCount 0 .";
    let part = |keyword: &str| {
        format!(
            "s:Part a owl:Ontology ; dcat:keyword '{keyword}' . s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:minCount 1 ."
        )
    };
    let run = |files: &[(&str, &str)]| {
        let s = shapes(files);
        assert_eq!(s.problems(), []);
        let of = |f: &ShapeFile| format!("{} {}", f.name(), f.keyword().unwrap_or("-"));
        let r = validate(&ds, &s, &ValidateOptions::default());
        (s.files().iter().map(of).collect::<Vec<_>>(), lines(&ds, &r))
    };
    let (name, extra) = ("_2 Thing.name - MinCount", "_3 extra - MaxCount");
    // one that names no profile is for that of what it imports
    let (eq, ssh) = (part("EQ"), part("SSH"));
    let all = run(&[("main.ttl", main), ("eq.ttl", &eq)]);
    assert_eq!(
        all,
        (vec!["main.ttl EQ".into()], vec![name.into(), extra.into()])
    );
    let all = run(&[("main.ttl", main), ("eq.ttl", &ssh)]);
    assert_eq!(all, (vec!["main.ttl SSH".into()], vec![]));
    // one that is for another profile leaves it as it is
    let own = main.replace("a owl:Ontology", "a owl:Ontology ; dcat:keyword 'EQ'");
    let all = run(&[("main.ttl", &own), ("eq.ttl", &ssh)]);
    let files = vec!["main.ttl EQ".into(), "eq.ttl SSH".into()];
    assert_eq!(all, (files.clone(), vec![extra.into()]));
    // two for different ones
    let both = main.replace("<eq.ttl>", "<eq.ttl> , <ssh.ttl>");
    let other = "s:Other a owl:Ontology ; dcat:keyword 'SSH' . s:Q a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:maxCount 0 .";
    let all = run(&[("main.ttl", &both), ("eq.ttl", &eq), ("ssh.ttl", other)]);
    let files = ["main.ttl EQ", "eq.ttl EQ", "ssh.ttl SSH"].map(String::from);
    assert_eq!(all, (files.to_vec(), vec![name.into(), extra.into()]));
    // it can still change what it imports
    let off = format!("{own} s:P sh:deactivated true .");
    let s = shapes(&[("main.ttl", &off), ("eq.ttl", &ssh)]);
    assert_eq!(lines(&ds, &together(&ds, &s)), [extra]);
}

/// Nothing that is not checked may look as if it conformed.
#[test]
fn nothing_hidden() {
    let ds = dataset(&[("a", A)]);
    let ssh = "s:O a owl:Ontology ; dcat:keyword 'SSH' . s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:minCount 1 .";
    let run = |s: &Arc<Shapes>| validate(&ds, s, &ValidateOptions::default());
    let reasons = |r: &Report| {
        let all = r
            .not_run()
            .map(|(f, n)| (f.map(String::from), n.reason().to_owned()));
        all.collect::<Vec<_>>()
    };
    // an instance without shapes
    let r = run(&shapes(&[("x.ttl", ssh)]));
    assert!(!r.conforms() && r.is_empty() && r.runs().is_empty());
    assert_eq!(
        reasons(&r),
        [(None, "none of the shapes are for it".into())]
    );
    // a file that is not valid, with the name of one that did not run
    let r = run(&shapes(&[("a/x.ttl", ssh), ("b/x.ttl", "s:x s:y")]));
    let bad = |n: &(Option<String>, String)| n.1.contains("not valid Turtle");
    assert!(reasons(&r).iter().any(bad), "{:?}", reasons(&r));

    // an input of another kind
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    std::fs::write(path("ok.ttl"), PREFIXES).unwrap();
    std::fs::write(path("other.rdf"), "<rdf:RDF/>").unwrap();
    std::fs::create_dir(path("empty")).unwrap();
    for other in ["other.rdf", "empty"] {
        let e = Shapes::load(&[Input::path(path("ok.ttl")), Input::path(path(other))]);
        let e = e.unwrap_err().to_string();
        assert!(e.contains(other) && e.contains("no Turtle file"), "{e}");
    }
    // next to the others in a directory it does not matter
    assert_eq!(
        Shapes::load(&[Input::path(dir.path())])
            .unwrap()
            .files()
            .len(),
        1
    );
}

/// Rules that have nothing to do with each other.
#[test]
fn unrelated_files() {
    let ds = dataset(&[("a", A)]);
    let file = |n: &str, class: &str| {
        format!(
            "s:O{n} a owl:Ontology ; owl:versionIRI <http://example.org/{n}/1> . s:{n} a sh:NodeShape ; sh:targetClass c:{class} ; sh:in ('never') ."
        )
    };
    let (one, two) = (file("one", "Thing"), file("two", "Line"));
    let count = |files: &[(&str, &str)]| {
        let r = validate(&ds, &shapes(files), &ValidateOptions::default());
        r.results().filter(|x| x.file().name() == "one.ttl").count()
    };
    assert_eq!(count(&[("one.ttl", &one)]), 4);
    assert_eq!(count(&[("one.ttl", &one), ("two.ttl", &two)]), 4);
    // for every object
    let every = "s:S a sh:NodeShape ; sh:targetSubjectsOf rdf:type ; sh:property [ sh:path c:Thing.name ; sh:minCount 1 ] .";
    let found = check(&ds, every);
    assert!(
        found.contains(&"_2 Thing.name - MinCount".to_owned()),
        "{found:?}"
    );
}

/// Only shapes in the same file as those for a class make them not hold for a subclass.
#[test]
fn subclasses() {
    let ds = dataset(&[("a", A)]);
    let head = |n: &str, more: &str| {
        format!(
            "<http://example.org/{n}> a owl:Ontology ; owl:versionIRI <http://example.org/{n}/1> ; dcat:keyword 'EQ' {more} . "
        )
    };
    let thing = "s:T a sh:NodeShape ; sh:targetClass c:Thing ; sh:in ('never') . ";
    let line = "s:L a sh:NodeShape ; sh:targetClass c:Line ; sh:nodeKind sh:IRI . ";
    let count = |files: &[(&str, &str)]| {
        let shapes = shapes(files);
        assert_eq!(shapes.problems(), []);
        together(&ds, &shapes).len()
    };
    let (one, two) = (head("one", ""), head("two", ""));
    // three lines and a pin
    let (things, lines) = (format!("{one}{thing}"), format!("{two}{line}"));
    assert_eq!(count(&[("one.ttl", &things)]), 4);
    assert_eq!(count(&[("one.ttl", &format!("{things}{line}"))]), 1);
    let off = format!("{things}{line} s:L sh:deactivated true .");
    assert_eq!(count(&[("one.ttl", &off)]), 4);
    // of the same publication and profile, or imported
    assert_eq!(count(&[("one.ttl", &things), ("two.ttl", &lines)]), 4);
    let imports = head("one", "; owl:imports <http://example.org/two>");
    let imports = format!("{imports}{thing}");
    assert_eq!(count(&[("one.ttl", &imports), ("two.ttl", &lines)]), 4);
    // the imported file keeps its own
    let both = format!("{two}{thing}{line}");
    let imports = head("one", "; owl:imports <http://example.org/two>");
    let other = format!("{imports} s:O a sh:NodeShape ; sh:targetClass c:Pin ; sh:in ('never') .");
    assert_eq!(count(&[("one.ttl", &other), ("two.ttl", &both)]), 2);
}

/// The text of a value must be valid also if the data gives its type.
#[test]
fn given_types() {
    let data = |value: &str| {
        let line =
            r#"<c:Line rdf:ID="_1"><x:n rdf:datatype="http://www.w3.org/2001/XMLSchema#TYPE">"#;
        let (text, ty) = value.split_once(' ').unwrap();
        dataset(&[(
            "a",
            &format!("{}{text}</x:n></c:Line>", line.replace("TYPE", ty)),
        )])
    };
    for (value, ok) in [
        ("5 int", true),
        ("abc int", false),
        ("99999999999 int", false),
        ("300 byte", false),
        ("-1 nonNegativeInteger", false),
        (
            "99999999999999999999999999999999999999999999 positiveInteger",
            true,
        ),
    ] {
        let ty = value.split_once(' ').unwrap().1;
        let found = check(
            &data(value),
            &format!(
                "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path x:n ; sh:datatype xsd:{ty} ."
            ),
        );
        assert_eq!(found.is_empty(), ok, "{value}: {found:?}");
    }
}

/// Short files that would take forever, or too much of the stack.
#[test]
fn small_but_expensive() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let start = std::time::Instant::now();
    let end = "s:L45 a sh:NodeShape ; sh:property [ sh:path c:Thing.name ; sh:minCount 1 ] .";
    for (link, results) in [
        ("sh:and (s:L{} s:L{})", 1),
        ("sh:not s:L{} ; sh:or (s:L{} s:L{})", 3),
        (
            "sh:property [ sh:path [ sh:inversePath c:Pin.Line ] ; sh:node s:L{} ] ; sh:node s:L{}",
            4,
        ),
    ] {
        let chain = |n: usize| {
            let link = link.replace("{}", &(n + 1).to_string());
            format!("s:L{n} a sh:NodeShape ; {link} .\n")
        };
        let body: String = (0..45).map(chain).collect();
        let found = check(&ds, &format!("{body}{end} s:L0 sh:targetClass c:Line ."));
        assert_eq!(found.len(), results, "{link}: {found:?}");
    }
    // the results of properties, there and back
    let there = |n: usize| {
        format!(
            "s:P{n} a sh:PropertyShape ; sh:path [ sh:alternativePath (c:Pin.Line [ sh:inversePath c:Pin.Line ]) ] ; sh:property s:P{m} , s:Q{m} .
             s:Q{n} a sh:PropertyShape ; sh:path [ sh:inversePath c:Pin.Line ] ; sh:property s:P{m} , s:Q{m} .\n",
            m = n + 1
        )
    };
    let body: String = (0..60).map(there).collect();
    let end = "s:P60 a sh:PropertyShape ; sh:path c:Thing.name ; sh:maxCount 0 . s:Q60 a sh:PropertyShape ; sh:path x:extra ; sh:minCount 1 .";
    let found = check(&ds, &format!("{body}{end} s:P0 sh:targetClass c:Pin ."));
    assert!(
        found.contains(&"_1 Thing.name - MaxCount".to_owned()),
        "{found:?}"
    );

    let not = |body: &str| {
        let r = together(&ds, &shapes(&[("t.ttl", body)]));
        let all = r.not_run().map(|n| n.1.reason().to_owned());
        all.collect::<Vec<_>>()
    };
    // the inner ones are compiled first
    let chain = |n: usize| {
        format!(
            "s:D{n} a sh:NodeShape ; sh:targetClass c:Line ; sh:node s:D{} .\n",
            n + 1
        )
    };
    let last = "s:D20000 a sh:NodeShape ; sh:targetClass c:Line ; sh:nodeKind sh:IRI .\n";
    let body: String = (0..20_000).rev().map(chain).collect();
    let all = not(&format!("{last}{body}"));
    assert!(all.iter().any(|n| n.contains("inside each other")));
    // a path whose parts are used again and again
    let part = |n: usize| {
        format!(
            "s:a{n} sh:alternativePath (_:b{n} _:b{n} _:b{n}) . _:b{n} sh:alternativePath (_:b{m} _:b{m} _:b{m}) .\n",
            m = n + 1
        )
    };
    let body: String = (0..18).map(part).collect();
    let all = not(&format!(
        "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path _:b0 ; sh:minCount 1 . {body} _:b18 sh:inversePath c:Pin.Line ."
    ));
    assert!(
        all.iter().any(|n| n.contains("sh:path is too long")),
        "{all:?}"
    );
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

const DECLARE: &str = "s:o sh:declare [ sh:prefix 'c' ; sh:namespace 'http://example.org/cim#' ] , [ sh:prefix 'x' ; sh:namespace 'http://example.org/ext#' ] .\n";
/// Results of a query of a property shape for all lines, with the messages.
fn queried(query: &str, more: &str) -> Vec<String> {
    let ds = dataset(&[("a", A), ("b", B)]);
    let s = shapes(&[(
        "q.ttl",
        &format!(
            "{DECLARE} s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:sparql [ a sh:SPARQLConstraint ; sh:prefixes s:o ; sh:select \"\"\"{query}\"\"\" ; {more} ] ."
        ),
    )]);
    assert_eq!(s.problems(), [], "{query}");
    let r = together(&ds, &s);
    assert_eq!(
        r.not_run().count(),
        0,
        "{query}: {:?}",
        r.not_run().collect::<Vec<_>>()
    );
    let line = |x: ValidationResult<'_>| {
        let value = x.value().map_or("-".into(), |v| v.text(&ds));
        let property = x.property().unwrap_or("-".into());
        format!(
            "{} {property} {value} {}: {}",
            x.object(&ds),
            x.constraint(),
            x.message()
        )
    };
    let mut all: Vec<_> = r.results().map(line).collect();
    all.sort();
    all
}

#[test]
fn sparql() {
    let more = "SELECT $this ?value ?name { $this $PATH ?value . OPTIONAL { $this c:Thing.name ?name } FILTER(?value > 1) }";
    let r = queried(
        more,
        "sh:message 'of {$this}: {?value}, {?name}, {?none} {x'",
    );
    assert_eq!(
        r,
        [
            "_1 Line.r 1.5 SPARQL: of _1: 1.5, one, {?none} {x",
            "_1 Line.r 1.5 SPARQL: of _1: 1.5, other, {?none} {x"
        ]
    );
    // what a query says itself
    let own = "SELECT $this ?path ?message { $this c:Line.r ?r . FILTER(?r < 0) BIND(c:Thing.name AS ?path) BIND('own' AS ?message) }";
    assert_eq!(
        queried(own, "sh:message 'm'"),
        ["_3 Thing.name - SPARQL: own"]
    );
    assert_eq!(queried(more, "sh:deactivated true"), NONE);
    // a node shape: the value is the object
    let ds = dataset(&[("a", A), ("b", B)]);
    let body =
        |rest: &str| format!("{DECLARE} s:S a sh:NodeShape ; sh:targetClass c:Pin ; {rest} .");
    let q = "sh:sparql [ sh:prefixes s:o ; sh:select 'SELECT $this { $this c:Pin.Line ?l . ?l a c:Pin }' ]";
    assert_eq!(check(&ds, &body(q)), ["_s - _s SPARQL"]);
    // inside another shape it runs for each value
    let not = body(&format!("sh:not [ {q} ]"));
    assert_eq!(check(&ds, &not), ["_p - _p Not", "_q - _q Not"]);
    let property = body(&format!(
        "sh:property [ sh:path c:Pin.Line ; sh:node [ {} ] ]",
        q.replace("c:Pin.Line ?l . ?l a c:Pin", "a c:Pin")
    ));
    assert_eq!(check(&ds, &property), ["_s Pin.Line _p Node"]);
    // values without an identity of their own
    let street = body("sh:deactivated true").replace("c:Pin ;", "c:Line ;")
        + "s:A a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.address ; sh:property s:B .
           s:B a sh:PropertyShape ; sh:path x:Street ; sh:sparql [ sh:prefixes s:o ; sh:select 'SELECT $this ?value { $this $PATH ?value }' ] .";
    assert_eq!(check(&ds, &street).len(), 1);
}

#[test]
fn sparql_paths() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let found = |path: &str| {
        let body = format!(
            "{DECLARE} s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path {path} ;
             sh:sparql [ sh:prefixes s:o ; sh:select 'SELECT $this ?value {{ $this $PATH ?value . BIND(1 AS ?PATHS) }}' ] ."
        );
        let all = check(&ds, &body);
        let value = |l: &String| {
            let parts: Vec<_> = l.split(' ').collect();
            format!("{}:{}", parts[0], parts[parts.len() - 2])
        };
        all.iter().map(value).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(found("[ sh:inversePath c:Pin.Line ]"), "_1:_p _1:_q");
    assert_eq!(
        found("( [ sh:inversePath c:Pin.Line ] c:Thing.name )"),
        "_1:p"
    );
    assert_eq!(
        found("[ sh:alternativePath ( x:extra c:Thing.name ) ]"),
        "_1:one _1:other _3:1 _3:three"
    );
}

#[test]
fn sparql_targets() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let target = |select: &str| {
        format!(
            "{DECLARE} s:S a sh:NodeShape ; sh:target [ a sh:SPARQLTarget ; sh:prefixes s:o ; sh:select '{select}' ] ; sh:in ('never') ."
        )
    };
    let r = check(
        &ds,
        &target("SELECT ?this { ?p c:Pin.Line ?this . ?this a c:Line }"),
    );
    assert_eq!(r, ["_1 - _1 In"]);
    let bad = |body: &str| {
        let r = together(&ds, &shapes(&[("t.ttl", body)]));
        let all = r.not_run().map(|n| n.1.reason().to_owned());
        all.collect::<Vec<_>>().join("; ")
    };
    assert!(bad(&target("SELECT ?x { ?x a c:Line }")).contains("it does not select $this"));
    let r = bad("s:S a sh:NodeShape ; sh:target [ a s:Other ] ; sh:in ('never') .");
    assert!(r.contains("only targets with a query"), "{r}");
    // the shape itself is complete
    let body = "s:S a sh:NodeShape ; sh:target [ a s:Other ] ; sh:in ('one') .
        s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:node s:S .";
    let r = together(&ds, &shapes(&[("t.ttl", body)]));
    assert_eq!(
        lines(&ds, &r),
        ["_1 Thing.name other Node", "_3 Thing.name three Node"]
    );
}

/// Prefixes that another file declares, and a query that is too slow.
#[test]
fn sparql_not_run() {
    let ds = dataset(&[("a", A)]);
    let rule = |select: &str| {
        format!(
            "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; sh:minCount 1 ; sh:sparql [ sh:prefixes s:o ; sh:select '{select}' ] ."
        )
    };
    let one = rule("SELECT $this { $this c:Line.r ?r . FILTER(?r < 0) }");
    let s = shapes(&[("a.ttl", &one), ("b.ttl", DECLARE)]);
    assert_eq!(s.problems(), []);
    assert_eq!(
        lines(&ds, &together(&ds, &s)),
        ["_2 Thing.name - MinCount", "_3 Thing.name - SPARQL"]
    );
    // two files that do not agree
    let other = "s:o sh:declare [ sh:prefix 'c' ; sh:namespace 'http://other#' ] .";
    let s = shapes(&[("a.ttl", &one), ("b.ttl", DECLARE), ("c.ttl", other)]);
    assert!(
        s.problems()[0]
            .reason
            .contains("the prefix c: is not declared")
    );

    let many: String = (0..12).map(|n| format!("?a{n} ?b{n} ?c{n} . ")).collect();
    let slow = format!(
        "{DECLARE}{}",
        rule(&format!(
            "SELECT $this (COUNT(*) AS ?n) {{ $this a c:Line . {many} }} GROUP BY $this"
        ))
    );
    let options = ValidateOptions {
        scope: Some(Scope::Together),
        timeout: Some(std::time::Duration::from_millis(50)),
        ..ValidateOptions::default()
    };
    let r = validate(&ds, &shapes(&[("a.ttl", &slow)]), &options);
    let not: Vec<_> = r.not_run().map(|n| n.1).collect();
    assert_eq!(not.len(), 1);
    assert_eq!(not[0].shape(), Some("http://example.org/shapes#P"));
    assert!(
        not[0].reason().starts_with("sh:sparql: "),
        "{}",
        not[0].reason()
    );
    // the rest of the shape is checked
    assert_eq!(lines(&ds, &r), ["_2 Thing.name - MinCount"]);
    assert!(!r.conforms());

    // whether a line conforms to it is not known: nothing is said about that
    let ds = dataset(&[("a", A), ("b", B)]);
    let slow = "SELECT $this ?failure { $this a c:Line . BIND(true AS ?failure) }";
    let shape = format!(
        "{DECLARE} s:Q sh:sparql [ sh:prefixes s:o ; sh:select '{slow}' ] . s:Ok sh:nodeKind sh:IRI . s:No sh:nodeKind sh:BlankNode .
         s:Deep sh:node s:Q ."
    );
    let nested = |rule: &str| {
        let body = format!("{shape} s:S a sh:NodeShape ; sh:targetClass c:Line ; {rule} .");
        let r = together(&ds, &shapes(&[("a.ttl", &body)]));
        assert!(
            r.not_run().any(|n| n.1.reason().contains("that it failed")),
            "{rule}"
        );
        lines(&ds, &r).len()
    };
    for rule in [
        "sh:not s:Q",
        "sh:not s:Deep",
        "sh:not [ sh:not s:Q ]",
        "sh:xone (s:Ok s:Q)",
        "sh:and (s:Ok s:Q)",
        "sh:property [ sh:path c:Line.r ; sh:minCount 0 ; sh:node s:Ok ] ; sh:not s:Q",
    ] {
        let expected = if rule.contains("s:Ok ] ;") { 3 } else { 0 };
        assert_eq!(nested(rule), expected, "{rule}");
    }
    // certain in any case
    assert_eq!(nested("sh:and (s:Q s:No)"), 3);
}

/// What is certain is reported, whatever a query that failed could have said about others.
#[test]
fn certain() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let fails = "SELECT $this ?failure { $this a c:Pin . BIND(true AS ?failure) }";
    // of the pins of line 1, `_p` may conform to s:F, and `_q` does not
    let found = |of: &str, rule: &str| {
        let body = format!(
            "{DECLARE} s:F sh:in ({of}) ; sh:sparql [ sh:prefixes s:o ; sh:select '{fails}' ] . s:Z sh:nodeKind sh:BlankNode . s:I sh:nodeKind sh:IRI .
             s:P a sh:PropertyShape ; sh:targetNode <#_1> ; sh:path [ sh:inversePath c:Pin.Line ] ; {rule} ."
        );
        let r = together(&ds, &shapes(&[("t.ttl", &body)]));
        assert_eq!(r.not_run().count(), 1, "{rule}");
        lines(&ds, &r)
    };
    let not = |s: &str, c: &str| {
        let value = |l: &String| {
            assert!(l.ends_with(c), "{l}");
            l.split(' ').rev().nth(1).unwrap().to_owned()
        };
        [found("<#_p>", s), found("<#_q>", s)]
            .map(|all| all.iter().map(value).collect::<Vec<_>>().join(" "))
    };
    assert_eq!(not("sh:or (s:Z s:F)", "Or"), ["_q", "_p"]);
    assert_eq!(not("sh:or (s:F s:I)", "Or"), ["", ""]);
    assert_eq!(not("sh:xone (s:Z s:F)", "Xone"), ["_q", "_p"]);
    assert_eq!(not("sh:xone (s:I s:F s:I)", "Xone"), ["_p _q", "_p _q"]);
    assert_eq!(not("sh:node s:F", "Node"), ["_q", "_p"]);
    assert_eq!(not("sh:not s:F", "Not"), ["", ""]);
    // one or none of the two
    let count = |n: &str| found("<#_p>", &format!("sh:qualifiedValueShape s:F ; {n}")).len();
    assert_eq!(count("sh:qualifiedMinCount 2"), 1);
    assert_eq!(count("sh:qualifiedMinCount 1"), 0);
    assert_eq!(count("sh:qualifiedMaxCount 0"), 0);
}

#[test]
fn sparql_literals() {
    let ds = dataset(&[("a", A)]);
    for test in ["$this = -2.0", "$this = -2", "$this < 0"] {
        let body = format!(
            "{DECLARE} s:S a sh:NodeShape ; sh:targetObjectsOf c:Line.r ; sh:sparql [ sh:prefixes s:o ; sh:select 'SELECT $this {{ FILTER({test}) }}' ] ."
        );
        assert_eq!(check(&ds, &body), ["-2 - -2 SPARQL"], "{test}");
    }
}

/// Queries see of other files what paths do: what something is that is referred to, and nothing else.
#[test]
fn sparql_other_files() {
    let ds = dataset(&[
        ("a", A),
        ("b", B),
        (
            "c",
            r##"<x:New rdf:ID="_n"><x:New.to rdf:resource="urn:uuid:a"/></x:New>"##,
        ),
    ]);
    let ids: Vec<_> = ds.instances().map(|i| i.id()).collect();
    let each = |body: &str| {
        let options = ValidateOptions {
            scope: Some(Scope::Instance),
            instances: Some(vec![ids[1]]),
            ..ValidateOptions::default()
        };
        let r = validate(
            &ds,
            &shapes(&[("t.ttl", &format!("{DECLARE}{body}"))]),
            &options,
        );
        assert_eq!(
            r.not_run().count(),
            0,
            "{:?}",
            r.not_run().collect::<Vec<_>>()
        );
        lines(&ds, &r)
    };
    let rule = |select: &str| {
        format!("s:o sh:declare [ sh:prefix 'md' ; sh:namespace 'http://iec.ch/TC57/61970-552/ModelDescription/1#' ] .
            s:S a sh:NodeShape ; sh:targetClass c:Pin ; sh:sparql [ sh:prefixes s:o ; sh:select 'SELECT DISTINCT $this ?value {{ {select} }}' ] .")
    };
    // other data is not there, and the other lines are not either
    assert_eq!(
        each(&rule("$this c:Pin.Line ?l . ?l c:Line.r ?value")),
        NONE
    );
    assert_eq!(
        each(&rule("$this c:Pin.Line ?l . ?value a c:Line")),
        ["_q - _1 SPARQL", "_s - _1 SPARQL"]
    );
}

/// Of a target in SPARQL, what every dataset has says nothing about the profiles.
#[test]
fn sparql_target_of_others() {
    let ds = dataset(&[("a", A)]);
    for (class, known) in [("http://other#Foo", 0), ("http://example.org/cim#Line", 1)] {
        let body = format!(
            "s:S a sh:NodeShape ; sh:in ('never') ; sh:target [ sh:select 'SELECT ?this {{ ?this a/<http://www.w3.org/2000/01/rdf-schema#subClassOf>* <{class}> }}' ] ."
        );
        let r = together(&ds, &shapes(&[("t.ttl", &body)]));
        let foreign = r
            .not_run()
            .filter(|n| n.1.reason().starts_with("neither the profile set"))
            .count();
        assert_eq!((r.runs().len(), foreign), (known, 1 - known), "{class}");
    }
}

/// The time is for all nodes together, and one node for which a query fails says nothing about others.
#[test]
fn sparql_inside() {
    let line = |n: usize| format!(r##"<c:Line rdf:ID="_l{n}"><c:Line.r>{n}</c:Line.r></c:Line>"##);
    let lines_: String = (0..3_000).map(line).collect();
    let ds = dataset(&[("a", &lines_)]);
    let run = |query: &str, timeout: u64| {
        let body = format!(
            "{DECLARE} s:N sh:sparql [ sh:prefixes s:o ; sh:select '{query}' ] . s:S a sh:NodeShape ; sh:targetClass c:Line ; sh:node s:N ."
        );
        let options = ValidateOptions {
            scope: Some(Scope::Together),
            timeout: Some(std::time::Duration::from_millis(timeout)),
            ..ValidateOptions::default()
        };
        let start = std::time::Instant::now();
        let r = validate(&ds, &shapes(&[("t.ttl", &body)]), &options);
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
        (r.len(), r.not_run().count())
    };
    // compares each with each: slow for one, and much too slow for each by itself
    assert_eq!(
        run(
            "SELECT $this { $this c:Line.r ?r . FILTER(?r > 10) }",
            5_000
        ),
        (2_989, 0)
    );
    let slow = "SELECT $this (COUNT(*) AS ?n) { $this a c:Line . ?a ?b ?c . ?d ?e ?f . ?g ?h ?i } GROUP BY $this";
    assert_eq!(run(slow, 200), (0, 1));
    let some =
        "SELECT $this ?failure { $this c:Line.r ?r . BIND(?r < 5 AS ?failure) FILTER(?r < 10) }";
    assert_eq!(run(some, 5_000), (5, 1));
}

/// Numbers that look random, the same each time.
struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }
}
/// The same condition as queries, written in several ways, and without one.
const SAME: [(&[&str], &str); 6] = [
    (
        &[
            "$this c:Line.r ?r . FILTER(?r > 3)",
            "OPTIONAL { $this c:Line.r ?r } FILTER(?r > 3)",
            "$this (c:Line.r|c:none) ?r . FILTER(?r > 3)",
            "{ SELECT $this (MAX(?r) AS ?m) { $this c:Line.r ?r } GROUP BY $this HAVING(BOUND(?m) && ?m > 3) }",
            "FILTER EXISTS { SELECT $this (MAX(?r) AS ?m) { $this c:Line.r ?r } GROUP BY $this HAVING(?m > 3) }",
        ],
        "sh:property [ sh:path c:Line.r ; sh:maxInclusive 3.0 ]",
    ),
    (
        &[
            "FILTER NOT EXISTS { $this c:Thing.name ?n }",
            "OPTIONAL { $this c:Thing.name ?n } FILTER(!BOUND(?n))",
            "$this c:none? $this FILTER NOT EXISTS { $this c:Thing.name ?n }",
        ],
        "sh:property [ sh:path c:Thing.name ; sh:minCount 1 ]",
    ),
    (
        &[
            "FILTER NOT EXISTS { $this a ?c }",
            "OPTIONAL { $this a ?c } FILTER(!BOUND(?c))",
            "FILTER NOT EXISTS { $this (a|c:none) ?c }",
            "FILTER NOT EXISTS { $this ?p ?c . ?p ?q ?r } FILTER NOT EXISTS { $this ?p ?c FILTER(STRENDS(STR(?p), \"#type\")) }",
            "BIND($this AS ?t) FILTER NOT EXISTS { ?t a ?c }",
            "{ SELECT $this (COUNT(?c) AS ?n) { OPTIONAL { $this a ?c } } GROUP BY $this } FILTER(?n = 0)",
        ],
        "sh:property [ sh:path rdf:type ; sh:minCount 1 ]",
    ),
    (
        &[
            "OPTIONAL { $this c:Pin.Line ?l } FILTER(BOUND(?l))",
            "$this c:Pin.Line ?l",
            "$this c:Pin.Line+ ?l",
            "?l ^c:Pin.Line $this",
        ],
        "sh:property [ sh:path c:Pin.Line ; sh:maxCount 0 ]",
    ),
    (
        &[
            "$this c:Pin.Line ?l FILTER NOT EXISTS { ?l a c:Line }",
            "OPTIONAL { $this c:Pin.Line ?l } FILTER(BOUND(?l) && NOT EXISTS { ?l a c:Line })",
            "OPTIONAL { $this c:Pin.Line ?l } OPTIONAL { ?l a ?t } FILTER(BOUND(?l) && !BOUND(?t))",
            "$this c:Pin.Line ?l . BIND(?l AS ?m) FILTER NOT EXISTS { ?m (a|c:none) c:Line }",
            "?l ^c:Pin.Line $this FILTER NOT EXISTS { ?l a/<http://www.w3.org/2000/01/rdf-schema#subClassOf>* c:Line }",
            "{ SELECT $this ?l { $this ((c:Pin.Line)|(c:none/a)) ?l } } FILTER NOT EXISTS { ?x a c:Line FILTER(?x = ?l && EXISTS { $this c:Pin.Line ?x }) } FILTER NOT EXISTS { ?l a c:Line }",
        ],
        "sh:property [ sh:path c:Pin.Line ; sh:node [ sh:property [ sh:path rdf:type ; sh:hasValue c:Line ] ] ]",
    ),
    (
        &[
            "?p c:Pin.Line $this . ?q c:Pin.Line $this . FILTER(STR(?p) < STR(?q))",
            "{ SELECT $this (COUNT(?p) AS ?n) { ?p c:Pin.Line $this } GROUP BY $this HAVING(?n > 1) }",
            "{ SELECT $this (COUNT(?p) AS ?n) { $this ^c:Pin.Line ?p } GROUP BY $this } FILTER(?n > 1)",
        ],
        "sh:property [ sh:path [ sh:inversePath c:Pin.Line ] ; sh:maxCount 1 ]",
    ),
];
/// A shape with random parts, whose conditions `leaf` writes.
fn random(r: &mut Random, depth: usize, leaf: &dyn Fn(usize, usize) -> String) -> String {
    if depth == 0 || r.below(5) == 0 {
        return leaf(r.below(SAME.len()), r.below(60));
    }
    let kind = r.below(9);
    let mut inner = || format!("[ {} ]", random(r, depth - 1, leaf));
    match kind {
        0 => format!("sh:not {}", inner()),
        1 => format!("sh:and ({} {})", inner(), inner()),
        2 => format!("sh:or ({} {})", inner(), inner()),
        3 => format!("sh:xone ({} {})", inner(), inner()),
        4 => format!("sh:node {}", inner()),
        5 => format!("sh:property [ sh:path c:Pin.Line ; sh:node {} ]", inner()),
        6 => format!(
            "sh:property [ sh:path [ sh:inversePath c:Pin.Line ] ; sh:node {} ]",
            inner()
        ),
        7 => format!(
            "sh:property [ sh:path c:Pin.Line ; sh:qualifiedValueShape {} ; sh:qualifiedMinCount 1 ]",
            inner()
        ),
        _ => format!(
            "sh:property [ sh:path [ sh:inversePath c:Pin.Line ] ; sh:qualifiedValueShape {} ; sh:qualifiedMaxCount 1 ]",
            inner()
        ),
    }
}
/// Lines and pins in three files, some of which refer to those of others, or to nothing.
fn random_files(r: &mut Random) -> Vec<String> {
    let mut files = vec![String::new(); 3];
    for n in 0..8 {
        let value = match r.below(3) {
            0 => String::new(),
            _ => format!("<c:Line.r>{}</c:Line.r>", r.below(7)),
        };
        let name = ["", "<c:Thing.name>n</c:Thing.name>"][r.below(2)];
        files[r.below(3)] += &format!(r##"<c:Line rdf:ID="_l{n}">{value}{name}</c:Line>"##);
        let to: String = (0..r.below(3))
            .map(|_| format!(r##"<c:Pin.Line rdf:resource="#_l{}"/>"##, r.below(10)))
            .collect();
        let name = ["", "<c:Thing.name>n</c:Thing.name>"][r.below(2)];
        files[r.below(3)] += &format!(r##"<c:Pin rdf:ID="_p{n}">{to}{name}</c:Pin>"##);
    }
    files
}

/// Random shapes find the same with queries as without, however these are nested.
#[test]
fn random_shapes() {
    let (mut found, mut sure) = (0, 0);
    for seed in 0..400 {
        let r = &mut Random(seed);
        let files = random_files(r);
        let names = ["a", "b", "c"];
        let files: Vec<_> = names
            .iter()
            .zip(&files)
            .map(|(n, f)| (*n, f.as_str()))
            .collect();
        let ds = dataset(&files);
        let after = r.0;
        let body = |leaf: &dyn Fn(usize, usize) -> String| {
            let r = &mut Random(after);
            let shape = random(r, 4, leaf);
            format!(
                "{DECLARE} s:O a owl:Ontology ; dcat:keyword 'EQ' . s:S a sh:NodeShape ; sh:targetClass c:Line , c:Pin ; sh:node [ {shape} ] ."
            )
        };
        // one of the ways to write it
        let way = |n: usize, way: usize| SAME[n].0[way % SAME[n].0.len()];
        let query = |n: usize, k: usize| {
            format!(
                "sh:sparql [ sh:prefixes s:o ; sh:select 'SELECT $this {{ {} }}' ]",
                way(n, k)
            )
        };
        let plain = |n: usize, _: usize| SAME[n].1.to_owned();
        let run = |body: &str, scope| {
            let options = ValidateOptions {
                scope,
                ..ValidateOptions::default()
            };
            let r = validate(&ds, &shapes(&[("t.ttl", body)]), &options);
            (lines(&ds, &r), r.not_run().count())
        };
        // without a scope, each file by itself, with the classes of the others
        for scope in [Some(Scope::Together), Some(Scope::Instance), None] {
            let (queries, not_run) = run(&body(&query), scope);
            let expected = run(&body(&plain), scope).0;
            assert_eq!(not_run, 0);
            assert_eq!(
                queries,
                expected,
                "{seed} {scope:?}: {}\n{files:?}",
                body(&query)
            );
            found += expected.len();
        }
        // where the queries fail for some, only what holds whether these conform or not
        let fails = |n: usize, k: usize| {
            format!(
                "sh:sparql [ sh:prefixes s:o ; sh:select 'SELECT $this ?failure {{ {{ {} }} UNION {{ $this c:Thing.name ?any . BIND(true AS ?failure) }} }}' ]",
                way(n, k)
            )
        };
        let violate = |n: usize, _: usize| {
            format!(
                "{} ; sh:not [ sh:property [ sh:path c:Thing.name ; sh:minCount 1 ] ]",
                SAME[n].1
            )
        };
        let certain = run(&body(&fails), Some(Scope::Together)).0;
        for all in [&plain as &dyn Fn(usize, usize) -> String, &violate] {
            let all = run(&body(all), Some(Scope::Together)).0;
            let wrong: Vec<_> = certain.iter().filter(|c| !all.contains(c)).collect();
            assert!(
                wrong.is_empty(),
                "{seed} {wrong:?}: {}\n{files:?}",
                body(&plain)
            );
        }
        sure += certain.len();
    }
    assert!(sure > 200, "{sure}");
    assert!(found > 1_000, "{found}");
}

/// Prefixes that other files declare, and imports that they state.
#[test]
fn prefixes_of_others() {
    let ds = dataset(&[("a", A)]);
    let run = |all: &[&str]| {
        let rule = "s:S a sh:NodeShape ; sh:targetClass c:Line ; sh:sparql [ sh:prefixes s:o ; sh:select 'SELECT $this { $this k:Line.r ?r }' ] .";
        let own = format!("{rule} {}", all[0]);
        let mut files = vec![("a.ttl", own.as_str())];
        files.extend(["b.ttl", "c.ttl"].into_iter().zip(all[1..].iter().copied()));
        let r = together(&ds, &shapes(&files));
        (
            r.len(),
            r.not_run().filter(|n| n.1.reason().contains("k:")).count(),
        )
    };
    let k = "sh:declare [ sh:prefix 'k' ; sh:namespace 'http://example.org/cim#' ] .";
    let z = "s:o sh:declare [ sh:prefix 'zz' ; sh:namespace 'http://z#' ] .";
    let found = run(&[&format!("s:o {k}")]);
    assert_eq!(found.1, 0);
    assert!(found.0 > 0);
    assert_eq!(run(&[z, &format!("s:o {k}")]), found);
    let import = format!("s:o owl:imports s:base . s:base {k}");
    assert_eq!(run(&[z, &import]), found);
    assert_eq!(
        run(&["", "s:o owl:imports s:base .", &format!("s:base {k}")]),
        found
    );
    // the own one, and none if others do not agree
    let other = "s:o sh:declare [ sh:prefix 'k' ; sh:namespace 'http://z#' ] .";
    assert_eq!(run(&[&format!("s:o {k}"), other]), found);
    assert_eq!(run(&[z, &format!("s:o {k}"), other]), (0, 1));
}

/// `?PATH` is the same as `$PATH`, and paths see the same in queries as without.
#[test]
fn path_variable() {
    let ds = dataset(&[("a", A)]);
    let run = |select: &str| {
        check(
            &ds,
            &format!(
                "{DECLARE} s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:sparql [ sh:prefixes s:o ; sh:select '{select}' ] ."
            ),
        )
    };
    let expected = run("SELECT $this ?value { $this $PATH ?value }");
    assert!(!expected.is_empty());
    assert_eq!(run("SELECT $this ?value { $this ?PATH ?value }"), expected);
    assert_eq!(
        run("SELECT $this ?value { $this ?PATH ?value OPTIONAL { $this c:none ?PATHS } }"),
        expected
    );
}

/// The time is for all shapes that use a rule.
#[test]
fn shared_time() {
    let line = |n: usize| format!(r##"<c:Line rdf:ID="_l{n}"><c:Line.r>{n}</c:Line.r></c:Line>"##);
    let all: String = (0..2_000).map(line).collect();
    let ds = dataset(&[("a", &all)]);
    let slow = "SELECT $this (COUNT(*) AS ?n) { $this a c:Line . ?a ?b ?c . ?d ?e ?f . ?g ?h ?i } GROUP BY $this";
    let mut body = format!(
        "{DECLARE} s:P sh:path c:Line.r ; sh:sparql [ sh:prefixes s:o ; sh:select '{slow}' ] ."
    );
    for n in 0..12 {
        body += &format!(" s:S{n} a sh:NodeShape ; sh:targetClass c:Line ; sh:property s:P .");
    }
    let options = ValidateOptions {
        scope: Some(Scope::Together),
        timeout: Some(std::time::Duration::from_millis(500)),
        threads: 1,
        ..ValidateOptions::default()
    };
    let shapes = shapes(&[("t.ttl", &body)]);
    let start = std::time::Instant::now();
    let r = validate(&ds, &shapes, &options);
    assert_eq!((r.len(), r.not_run().count()), (0, 1));
    assert!(start.elapsed().as_millis() < 3_000, "{:?}", start.elapsed());
}

/// Results with a least severity and a limit, and what did not run.
fn chosen(
    ds: &Dataset,
    s: &Arc<Shapes>,
    severity: Option<Severity>,
    limit: Option<usize>,
    threads: usize,
) -> (Vec<String>, Vec<String>, bool) {
    let options = ValidateOptions {
        scope: Some(Scope::Together),
        severity,
        limit: limit.and_then(std::num::NonZeroUsize::new),
        threads,
        ..ValidateOptions::default()
    };
    let r = validate(ds, s, &options);
    assert_eq!(r.runs().iter().map(|r| r.results()).sum::<usize>(), r.len());
    let one = |x: ValidationResult<'_>| format!("{} {}", x.shape().name(), x.object(ds));
    let not_run = r.not_run().map(|(_, n)| {
        let shape = n.shape().unwrap_or("-").rsplit('#').next().unwrap();
        format!("{shape}: {}", n.reason())
    });
    (
        r.results().map(one).collect(),
        not_run.collect(),
        r.conforms(),
    )
}

#[test]
fn severities() {
    let ds = dataset(&[("a", A)]);
    // each shape has its own, also those for the properties of another one; inside sh:not all count
    let s = shapes(&[(
        "s.ttl",
        "s:I a sh:NodeShape ; sh:targetClass c:Line ; sh:severity sh:Info ; sh:nodeKind sh:Literal ; sh:property s:V .
        s:V a sh:PropertyShape ; sh:path c:Line.r ; sh:maxCount 0 .
        s:W a sh:NodeShape ; sh:targetNode <urn:uuid:w> ; sh:severity sh:Warning ; sh:nodeKind sh:Literal .
        s:O a sh:NodeShape ; sh:targetNode <urn:uuid:o> ; sh:severity s:Fatal ; sh:nodeKind sh:Literal .
        s:N a sh:NodeShape ; sh:targetNode <urn:uuid:n> ; sh:not [ sh:severity sh:Info ; sh:nodeKind sh:IRI ] .
        s:X a sh:PropertyShape ; sh:targetClass c:Line ; sh:severity sh:Info ; sh:path c:Line.r ; sh:js 'x' .
        s:Y a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:js 'x' .",
    )]);
    let names = |severity| {
        let (found, not_run, conforms) = chosen(&ds, &s, severity, None, 0);
        assert!(!conforms);
        let mut names: Vec<_> = found.iter().map(|f| f[..1].to_owned()).collect();
        names.sort();
        names.dedup();
        let mut left: Vec<_> = not_run.iter().map(|n| n[..1].to_owned()).collect();
        left.sort();
        (names.concat(), left.concat())
    };
    let is = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(names(None), is("INOVW", "XY"));
    assert_eq!(names(Some(Severity::Info)), names(None));
    assert_eq!(names(Some(Severity::Warning)), is("NOVW", "Y"));
    assert_eq!(names(Some(Severity::Violation)), is("NOV", "Y"));
    // nothing that matters
    let s = shapes(&[(
        "i.ttl",
        "s:I a sh:NodeShape ; sh:targetClass c:Line ; sh:severity sh:Info ; sh:nodeKind sh:Literal .",
    )]);
    assert!(!chosen(&ds, &s, None, None, 0).2);
    let quiet = chosen(&ds, &s, Some(Severity::Warning), None, 0);
    assert_eq!(quiet, (vec![], vec![], true));
}

/// What cannot run is as serious as what it could have found.
#[test]
fn severities_of_problems() {
    let ds = dataset(&[("a", A)]);
    let left = |body: &str, severity| {
        // with one that passes, so that something runs
        let passes = "s:Z a sh:NodeShape ; sh:targetClass c:Line ; sh:nodeKind sh:IRI .";
        let s = shapes(&[("s.ttl", body), ("z.ttl", passes)]);
        let (found, not_run, conforms) = chosen(&ds, &s, severity, None, 0);
        assert_eq!((found, conforms), (vec![], not_run.is_empty()), "{body}");
        not_run.len()
    };
    let x = "sh:js 'x'";
    let info = "a sh:NodeShape ; sh:targetClass c:Line ; sh:severity sh:Info";
    let r = "sh:path c:Line.r";
    let target = "sh:target [ a sh:JSTarget ]";
    for body in [
        format!("s:A {info} ; sh:not [ {r} ; {x} ] ."),
        format!("s:A {info} ; sh:or ( [ {r} ; {x} ] [ {r} ; {x} ] ) ."),
        format!("s:A {info} ; sh:node [ sh:property [ {r} ; {x} ] ] ."),
        format!("s:A {info} ; {x} ; sh:property [ sh:severity sh:Info ; {r} ; sh:maxCount 1 ] ."),
        // the property is checked
        format!("s:A {info} ; {x} ; sh:property [ {r} ; sh:maxCount 1 ] ."),
        format!("s:A {info} ; sh:property [ sh:severity sh:Info ; sh:maxCount 1 ] ."),
        format!("s:A {info} ; {target} ; sh:nodeKind sh:IRI ."),
        "s:A a sh:NodeShape ; sh:severity sh:Info ; sh:targetClass c:Nope ; sh:nodeKind sh:IRI ."
            .into(),
    ] {
        assert_ne!(left(&body, None), 0, "{body}");
        assert_eq!(left(&body, Some(Severity::Violation)), 0, "{body}");
    }
    for body in [
        format!(
            "s:A a sh:NodeShape ; sh:targetClass c:Line ; sh:not [ sh:severity sh:Info ; {r} ; {x} ] ."
        ),
        format!("s:A {info} ; sh:property [ {r} ; {x} ] ."),
        format!("s:A {info} ; sh:property [ {r} ; sh:not [ sh:severity sh:Info ; {x} ] ] ."),
        // without its path, the property is not checked at all
        format!("s:A {info} ; sh:property [ sh:maxCount 1 ] ."),
        format!("s:A {info} ; {target} ; sh:property [ {r} ; sh:maxCount 1 ] ."),
        // used by two
        format!(
            "s:A {info} ; sh:node s:N . s:N a sh:NodeShape ; {x} .
            s:B a sh:NodeShape ; sh:targetClass c:Line ; sh:node s:N ."
        ),
        format!("s:A {info} ; sh:targetClass c:Nope . s:B a sh:NodeShape ; {target} ."),
    ] {
        assert_ne!(left(&body, Some(Severity::Violation)), 0, "{body}");
    }
}

/// A query whose results cannot be in the report does not run.
#[test]
fn queries_after_the_limit() {
    let ds = dataset(&[("a", A)]);
    let s = shapes(&[(
        "q.ttl",
        "s:A a sh:NodeShape ; sh:targetClass c:Line ; sh:nodeKind sh:Literal ; sh:hasValue 1 ; sh:sparql [ sh:select
          'SELECT $this WHERE { $this a ?t . ?a ?b ?c . ?d ?e ?f . ?g ?h ?i . ?j ?k ?l . ?m ?n ?o . ?p ?q ?r FILTER(?a = ?r) }' ] .",
    )]);
    let run = |limit| {
        let options = ValidateOptions {
            scope: Some(Scope::Together),
            limit: std::num::NonZeroUsize::new(limit),
            timeout: Some(std::time::Duration::from_millis(20)),
            ..ValidateOptions::default()
        };
        let r = validate(&ds, &s, &options);
        let all: Vec<_> = r.not_run().map(|(_, n)| n.reason().to_owned()).collect();
        all.join("|")
    };
    assert!(run(0).contains("took longer"), "{}", run(0));
    assert_eq!(run(1), "stopped at the limit of 1 results: there are more");
}

#[test]
fn limits() {
    let lines: String = (0..40)
        .map(|n| format!(r##"<c:Line rdf:ID="_l{n}"><c:Line.r>{n}</c:Line.r></c:Line>"##))
        .collect();
    let ds = dataset(&[("a", &lines)]);
    // s:P is a part of two others, which find the same; s:Q is a query
    let s = shapes(&[(
        "l.ttl",
        "s:A a sh:NodeShape ; sh:targetClass c:Line ; sh:property s:P .
        s:B a sh:NodeShape ; sh:targetSubjectsOf c:Line.r ; sh:property s:P .
        s:P a sh:PropertyShape ; sh:path c:Line.r ; sh:maxInclusive 9 .
        s:Q a sh:NodeShape ; sh:targetClass c:Line ; sh:sparql [ sh:select
          'SELECT $this WHERE { $this <http://example.org/cim#Line.r> ?r FILTER(?r > 34) }' ] .",
    )]);
    let of = |all: &[String], name: &str| -> Vec<String> {
        all.iter()
            .filter(|x| x.starts_with(name))
            .cloned()
            .collect()
    };
    let (all, _, _) = chosen(&ds, &s, None, None, 0);
    assert_eq!((of(&all, "P").len(), of(&all, "Q").len()), (30, 5));
    for limit in [1, 4, 5, 29, 30, 31, usize::MAX] {
        let one = chosen(&ds, &s, None, Some(limit), 1);
        for name in ["P", "Q"] {
            let expected: Vec<_> = of(&all, name).into_iter().take(limit).collect();
            assert_eq!(of(&one.0, name), expected, "{name} {limit}");
            let told = one.1.iter().filter(|n| n.starts_with(name)).count();
            assert_eq!(told == 1, limit < of(&all, name).len(), "{name} {limit}");
        }
        for threads in [0, 2, 7] {
            assert_eq!(chosen(&ds, &s, None, Some(limit), threads), one);
        }
    }
}

#[test]
fn texts() {
    // also of numbers, as in a query
    let r = on_line("c:Thing.name", "sh:pattern '^t'");
    assert_eq!(r, ["_1 Thing.name one Pattern"]);
    assert_eq!(
        on_line("c:Thing.name", "sh:pattern '^T' ; sh:flags 'i'").len(),
        1
    );
    assert_eq!(on_line("c:Line.r", "sh:pattern '^[0-9.]+$'").len(), 2);
    // of a reference, its IRI
    assert_eq!(on_line("x:Thing.color", "sh:pattern '#Color[.]red$'"), NONE);
    let r = on_line("c:Line.address", "sh:pattern '.*'");
    assert_eq!(r.len(), 1, "a compound has no text: {r:?}");
    // what the regular expressions of Rust do not have, or have with another meaning
    for (body, why) in [
        (r"sh:pattern '(a)\\1'", "back-references"),
        ("sh:pattern 'a' ; sh:flags 'g'", "the flag g"),
        ("sh:pattern '('", "sh:pattern \"(\": "),
        (
            "sh:pattern 'a' ; sh:flags 'i', 's'",
            "more than one sh:flags",
        ),
        ("sh:pattern 'a', 'b'", "more than one sh:pattern"),
        ("sh:languageIn 'en'", "sh:languageIn is not a list"),
    ] {
        let text = format!(
            "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Thing.name ; {body} ."
        );
        let s = shapes(&[("p.ttl", &text)]);
        let [p] = s.problems() else { panic!("{body}") };
        assert!(p.reason.contains(why), "{}", p.reason);
    }
    // CIM/XML has no languages
    assert_eq!(on_line("c:Thing.name", "sh:uniqueLang true"), NONE);
    assert_eq!(on_line("c:Thing.name", "sh:languageIn ('en')").len(), 2);
}

#[test]
fn pairs() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let of = |rule: &str| {
        let text = format!(
            "s:P a sh:PropertyShape ; sh:targetNode <urn:x> , c:x ; sh:targetClass c:Line ; sh:path c:Thing.name ; {rule} ."
        );
        check(&ds, &text)
    };
    // both ways: what the other property has, and what it lacks
    let r = of("sh:equals x:extra");
    assert_eq!(
        r,
        [
            "_1 Thing.name one Equals",
            "_1 Thing.name other Equals",
            "_3 Thing.name 1 Equals",
            "_3 Thing.name three Equals"
        ]
    );
    assert_eq!(of("sh:disjoint x:extra"), NONE);
    assert_eq!(of("sh:disjoint c:Thing.name").len(), 3);
    assert_eq!(of("sh:equals c:Thing.name"), NONE);
}

#[test]
fn repeated_paths() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let of = |path: &str| {
        let text = format!(
            "s:P a sh:PropertyShape ; sh:targetNode TARGET ; sh:targetClass c:Pin ; sh:path {path} ; sh:maxCount 0 ."
        );
        let ds = &ds;
        let s = shapes(&[("p.ttl", &text.replace("sh:targetNode TARGET ;", ""))]);
        assert_eq!(s.problems(), []);
        let r = together(ds, &s);
        let line = |x: ValidationResult<'_>| format!("{} {}", x.object(ds), x.expected());
        let mut all: Vec<_> = r.results().map(line).collect();
        all.sort();
        let property = r.results().next().and_then(ValidationResult::property);
        (property.unwrap_or_default(), all)
    };
    let has = |id: &str, n: usize| format!("{id} at most 0 allowed, has {n}");
    // _s -> _p -> _1 <- _q
    let (p, r) = of("[ sh:zeroOrMorePath c:Pin.Line ]");
    assert_eq!(p, "Pin.Line*");
    assert_eq!(r, [has("_p", 2), has("_q", 2), has("_s", 3)]);
    let (p, r) = of("[ sh:oneOrMorePath c:Pin.Line ]");
    assert_eq!(
        (p.as_str(), r),
        ("Pin.Line+", vec![has("_p", 1), has("_q", 1), has("_s", 2)])
    );
    let (p, r) = of("[ sh:zeroOrOnePath c:Pin.Line ]");
    assert_eq!(
        (p.as_str(), r),
        ("Pin.Line?", vec![has("_p", 2), has("_q", 2), has("_s", 2)])
    );
    // backwards, and in circles
    let (p, r) = of("[ sh:inversePath [ sh:zeroOrMorePath c:Pin.Line ] ]");
    assert_eq!(
        (p.as_str(), r),
        (
            "^(Pin.Line*)",
            vec![has("_p", 2), has("_q", 1), has("_s", 1)]
        )
    );
    let (p, r) = of(
        "[ sh:zeroOrMorePath [ sh:alternativePath (c:Pin.Line [ sh:inversePath c:Pin.Line ]) ] ]",
    );
    assert_eq!(
        (p.as_str(), r),
        (
            "(Pin.Line|^Pin.Line)*",
            vec![has("_p", 4), has("_q", 4), has("_s", 4)]
        )
    );
}

#[test]
fn disjoint_qualified_shapes() {
    let ds = dataset(&[("a", A), ("b", B)]);
    // _1 has the pins _p, with a name, and _q
    let of = |apart: bool| {
        let body = format!(
            "s:S a sh:NodeShape ; sh:targetClass c:Line ; sh:property s:Any , s:Named .
            s:Any sh:path [ sh:inversePath c:Pin.Line ] ; sh:qualifiedMaxCount 1 ; sh:qualifiedValueShape s:Pin ; sh:qualifiedValueShapesDisjoint {apart} .
            s:Named sh:path [ sh:inversePath c:Pin.Line ] ; sh:qualifiedMaxCount 1 ; sh:qualifiedValueShape s:WithName ; sh:qualifiedValueShapesDisjoint {apart} .
            s:Pin sh:class c:Pin . s:WithName sh:property [ sh:path c:Thing.name ; sh:minCount 1 ] ."
        );
        check(&ds, &body)
    };
    assert_eq!(of(false), ["_1 ^Pin.Line - QualifiedMaxCount"]);
    assert_eq!(of(true), NONE);
}

/// A shape with a constraint of someone's own would seem to be fine if that was left out without a word.
#[test]
fn own_components() {
    let ds = dataset(&[("a", A)]);
    let s = shapes(&[(
        "c.ttl",
        "s:Mine a sh:ConstraintComponent ; sh:parameter [ sh:path s:most ] ; sh:validator [ a sh:SPARQLAskValidator ; sh:ask 'ASK {}' ] .
        s:S a sh:NodeShape ; sh:targetClass c:Line ; s:most 3 .",
    )]);
    let r = together(&ds, &s);
    let not_run: Vec<_> = r.not_run().map(|n| n.1.reason()).collect();
    assert_eq!(
        not_run,
        ["Mine, a constraint component that the shapes define, is not supported"]
    );
    assert!(!r.conforms());
}

#[test]
fn turtle() {
    let ds = dataset(&[("a", A), ("b", B)]);
    let s = shapes(&[(
        "t.ttl",
        "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:minInclusive 0.0 ; sh:severity sh:Warning ; sh:message 'say \"no\"' .
        s:Q a sh:PropertyShape ; sh:targetClass c:Pin ; sh:path (c:Pin.Line [ sh:inversePath c:Pin.Line ]) ; sh:maxCount 1 ; sh:js 'x' .",
    )]);
    let r = together(&ds, &s);
    let mut text = vec![];
    r.to_turtle(&ds, &mut text).unwrap();
    let text = String::from_utf8(text).unwrap();
    assert!(
        text.starts_with(
            "# not checked: t.ttl: http://example.org/shapes#Q: sh:js is not supported\n"
        ),
        "{text}"
    );
    let triples: Vec<_> = oxttl::TurtleParser::new()
        .with_base_iri("http://b/")
        .unwrap()
        .for_slice(text.as_bytes())
        .map(|t| t.unwrap().to_string())
        .collect();
    let sh = "http://www.w3.org/ns/shacl#";
    let xsd = "http://www.w3.org/2001/XMLSchema#";
    for t in [
        format!("_:report <{sh}conforms> \"false\"^^<{xsd}boolean>"),
        format!("_:result0 <{sh}focusNode> <http://b/#_2>"),
        format!("_:result0 <{sh}resultPath> <http://example.org/cim#Line.r>"),
        // not a valid number, so with the type that it should have
        format!("_:result0 <{sh}value> \"abc\"^^<{xsd}float>"),
        format!("_:result1 <{sh}value> \"-2\"^^<{xsd}float>"),
        format!("_:result0 <{sh}resultMessage> \"say \\\"no\\\"\""),
        format!("_:result0 <{sh}resultSeverity> <{sh}Warning>"),
        format!("_:result0 <{sh}sourceConstraintComponent> <{sh}MinInclusiveConstraintComponent>"),
        format!("_:result2 <{sh}sourceShape> <http://example.org/shapes#Q>"),
    ] {
        assert!(triples.contains(&t), "{t}: {triples:#?}");
    }
    assert_eq!(
        triples.iter().filter(|t| t.contains("inversePath")).count(),
        1
    );

    // for one that no shape is for, its name
    let none = shapes(&[(
        "61970-456_SteadyStateHypothesis-AP-Con-Simple-SHACL.ttl",
        "s:P a sh:NodeShape ; sh:targetClass c:Line ; sh:nodeKind sh:IRI .",
    )]);
    let left = validate(&ds, &none, &ValidateOptions::default());
    let mut comments = vec![];
    left.to_turtle(&ds, &mut comments).unwrap();
    let comments = String::from_utf8(comments).unwrap();
    assert!(
        comments.contains("# not checked: a: ") && comments.contains("# not checked: b: "),
        "{comments}"
    );

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("report.ttl");
    r.write_turtle(&ds, &file).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    let again = r.write_turtle(&ds, &file).unwrap_err();
    assert!(again.to_string().ends_with("exists"));
}

/// The triples of a report, which a strict reader must accept.
fn written(ds: &Dataset, r: &Report) -> Vec<String> {
    let mut text = vec![];
    r.to_turtle(ds, &mut text).unwrap();
    let reader = oxttl::TurtleParser::new()
        .with_base_iri("http://b/")
        .unwrap();
    let all = reader.for_slice(&text);
    all.map(|t| t.unwrap().to_string()).collect()
}

#[test]
fn turtle_of_strange_identifiers() {
    let ids = [
        "#_a[1]",
        "#_100%",
        "#other.xml#b",
        "#a b",
        "#%41",
        "#é",
        "x:y[",
        "#ok",
    ];
    let body: String = ids
        .iter()
        .map(|i| format!("<c:Line rdf:about=\"{i}\"><c:Line.r>-1</c:Line.r></c:Line>"))
        .collect();
    let ds = dataset(&[("a", &body)]);
    let s = shapes(&[(
        "t.ttl",
        "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:minInclusive 0.0 .",
    )]);
    let r = together(&ds, &s);
    assert_eq!(r.results().len(), ids.len());
    let all = written(&ds, &r);
    let mut nodes: Vec<_> = all
        .iter()
        .filter(|t| t.contains("shacl#focusNode>"))
        .collect();
    nodes.sort();
    nodes.dedup();
    assert_eq!(nodes.len(), ids.len(), "{nodes:#?}");
    for node in [
        "<http://b/#ok>",
        "<http://b/#_a%5B1%5D>",
        "<http://b/#_100%25>",
        "<http://b/#%41>",
    ] {
        assert!(
            nodes.iter().any(|n| n.ends_with(node)),
            "{node}: {nodes:#?}"
        );
    }
}

#[test]
fn turtle_of_messages_and_queries() {
    let ds = dataset(&[("a", A)]);
    let query = |more: &str| {
        format!(
            "sh:select 'SELECT $this ?value {{ $this <http://example.org/ext#extra> ?value }}' {more}"
        )
    };
    let s = shapes(&[(
        "t.ttl",
        &format!(
            "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path x:extra ; sh:maxCount 0 ; sh:message 'Falsch'@de , 'Wrong'@en .
            s:S a sh:NodeShape ; sh:targetClass c:Line ; sh:sparql s:Q1 , s:Q2 .
            s:Q1 {} . s:Q2 {} .",
            query(""),
            query("; sh:message 'has {?value}'@en , 'hat {?value}'@de")
        ),
    )]);
    let r = together(&ds, &s);
    assert_eq!((r.results().len(), s.problems()), (3, &[][..]));
    let mut shown: Vec<_> = r.results().map(ValidationResult::message).collect();
    shown.sort();
    assert!(
        shown.contains(&"Wrong".into()) && shown.contains(&"has 1".into()),
        "{shown:?}"
    );
    let all = written(&ds, &r);
    let ends = |end: &str| all.iter().filter(|t| t.ends_with(end)).count();
    for message in [
        "\"Falsch\"@de",
        "\"Wrong\"@en",
        "\"has 1\"@en",
        "\"hat 1\"@de",
    ] {
        assert_eq!(
            ends(&format!("resultMessage> {message}")),
            1,
            "{message}: {all:#?}"
        );
    }
    for q in ["Q1", "Q2"] {
        assert_eq!(
            ends(&format!(
                "sourceConstraint> <http://example.org/shapes#{q}>"
            )),
            1
        );
    }
}

/// The same text with another datatype is another value.
#[test]
fn equals_of_other_types() {
    let ds = dataset(&[(
        "a",
        "<c:Line rdf:ID=\"_1\"><c:Line.r>abc</c:Line.r><x:extra>abc</x:extra></c:Line>",
    )]);
    let rule =
        "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:equals x:extra .";
    assert_eq!(check(&ds, rule), ["_1 Line.r abc Equals"; 2]);
}

/// Prefixes for an ontology in the file do not make up for its shapes.
#[test]
fn missing_import_with_prefixes() {
    let declare = "<http://lib> sh:declare [ sh:prefix 'c' ; sh:namespace 'http://example.org/cim#'^^xsd:anyURI ] .";
    let shape = "s:S a sh:NodeShape ; sh:targetClass c:Line ; sh:sparql [ sh:prefixes s:O ; sh:select 'SELECT $this { $this c:none 1 }' ] .";
    let reasons = |head: &str| {
        let s = shapes(&[(
            "f.ttl",
            &format!("{head} owl:imports <http://lib> . {declare} {shape}"),
        )]);
        let all: Vec<_> = s.problems().iter().map(|p| p.reason.clone()).collect();
        all
    };
    let missing = "imports http://lib, which is not loaded";
    assert_eq!(reasons("s:O a owl:Ontology ;"), [missing]);
    assert_eq!(reasons("s:other")[0], missing);
    // only for the prefixes
    assert_eq!(reasons("s:O"), NONE);
}
