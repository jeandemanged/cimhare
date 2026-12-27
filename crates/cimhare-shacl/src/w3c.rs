// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The test suite of the W3C, if it is there: `ENTSOE/fetch` gets it.
//!
//! A dataset cannot hold its data, which is any RDF. So these triples are added to an empty one, whose profile set has
//! the classes. Everything else is as in real use, up to the report in Turtle, which must be the expected one.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::graph::{Graph, RDF, SH, iri, literal};
use crate::*;
use cimhare_io::{Input, ReadOptions, read};
use cimhare_meta::{Registry, Source};
use oxrdf::{NamedOrBlankNode, Triple};
use std::collections::BTreeSet;
use std::path::{Path as FilePath, PathBuf};

const TESTS: &str = "http://www.w3.org/2001/sw/DataAccess/tests/test-manifest#";
const SHT: &str = "http://www.w3.org/ns/shacl-test#";
/// Tests that are expected to fail, and why.
const DIFFERENT: [(&str, &str); 8] = [
    // constraint components of one's own are not supported, and shapes that use them are listed as not run
    (
        "sparql/component/nodeValidator-001.ttl",
        "TestConstraintComponent",
    ),
    (
        "sparql/component/optional-001.ttl",
        "TestConstraintComponent",
    ),
    (
        "sparql/component/propertyValidator-select-001.ttl",
        "LanguageConstraintComponentUsingSELECT",
    ),
    ("sparql/component/validator-001.ttl", "datashapes.org/dash"),
    // optional in the standard
    ("sparql/pre-binding/shapesGraph-001.ttl", "$currentShape"),
    // allowed here, as they mean the same with $this in all solutions: VALUES, and a subquery without $this
    (
        "sparql/pre-binding/unsupported-sparql-002.ttl",
        "must not run",
    ),
    (
        "sparql/pre-binding/unsupported-sparql-004.ttl",
        "must not run",
    ),
    // the profiles only have xsd:integer, so an integer in the range of xsd:byte is one
    ("core/property/datatype-ill-formed.ttl", " 55 <"),
];
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";

fn files(at: &FilePath, out: &mut Vec<PathBuf>) {
    let mut all: Vec<_> = std::fs::read_dir(at)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    all.sort();
    for p in all {
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|e| e == "ttl") {
            out.push(p);
        }
    }
}
fn graph(path: &FilePath) -> Graph {
    Graph::read(&std::fs::read(path).unwrap(), 0).unwrap()
}
fn triples(g: &Graph) -> Vec<Triple> {
    let of = |s: &Term| {
        let subject: NamedOrBlankNode = match s {
            Term::NamedNode(n) => n.clone().into(),
            Term::BlankNode(b) => b.clone().into(),
            Term::Literal(_) => unreachable!(),
        };
        let all = g.of(s).iter();
        let all = all.map(move |(p, o)| Triple::new(subject.clone(), p.clone(), o.clone()));
        all.collect::<Vec<_>>()
    };
    g.subjects().flat_map(of).collect()
}
/// A profile set with the classes that a graph says something about.
fn classes(g: &Graph) -> Registry {
    let mut all = BTreeSet::new();
    let mut above = String::new();
    for s in g.subjects() {
        for c in g.values(s, RDFS, "subClassOf") {
            let (s, c) = (iri(s).unwrap().as_str(), iri(c).unwrap().as_str());
            all.extend([s.to_owned(), c.to_owned()]);
            above += &format!(
                r#"<rdf:Description rdf:about="{s}"><rdfs:subClassOf rdf:resource="{c}"/></rdf:Description>"#
            );
        }
    }
    all.insert("http://example.org/None".into());
    let all = all.iter().map(|c| {
        format!(r#"<rdf:Description rdf:about="{c}"><rdf:type rdf:resource="{RDFS}Class"/></rdf:Description>"#)
    });
    let text = format!(
        r#"<rdf:RDF xmlns:rdf="{RDF}" xmlns:rdfs="{RDFS}" xmlns:owl="http://www.w3.org/2002/07/owl#" xmlns:dcat="http://www.w3.org/ns/dcat#">
        <rdf:Description rdf:about="http://example.org/T#Ontology"><rdf:type rdf:resource="http://www.w3.org/2002/07/owl#Ontology"/>
        <dcat:keyword>T</dcat:keyword><owl:versionIRI rdf:resource="http://example.org/T/1"/></rdf:Description>{}{above}</rdf:RDF>"#,
        all.collect::<String>()
    );
    let mut r = Registry::new();
    let source = Source::Bytes {
        name: "t".into(),
        data: text.into(),
    };
    r.load("t", &[source]).unwrap();
    r
}

/// A term, where two numbers with the same value are the same. Blank nodes have other labels in other files.
fn same(t: &Term) -> String {
    match t {
        Term::BlankNode(_) => "_".into(),
        Term::Literal(l) => match l.value().parse::<f64>() {
            Ok(n) if !matches!(l.datatype().as_str().rsplit('#').next(), Some("string")) => {
                format!("{n} {}", l.datatype())
            }
            _ => t.to_string(),
        },
        t => t.to_string(),
    }
}
fn path(g: &Graph, t: &Term) -> String {
    if let Some(all) = g.list(t) {
        let all: Vec<_> = all.iter().map(|p| path(g, p)).collect();
        return format!("({})", all.join(" "));
    }
    match (t, g.of(t).first()) {
        (Term::BlankNode(_), Some((p, o))) => format!("[{p} {}]", path(g, o)),
        _ => t.to_string(),
    }
}
/// Whether a report says that the data conforms, and its results.
fn results(g: &Graph, report: &Term) -> (String, Vec<String>) {
    let mut out = vec![];
    for r in g.sh(report, "result") {
        let get = |name: &'static str| g.sh(r, name).next();
        let text = |name: &'static str| get(name).map_or("-".into(), same);
        let path = get("resultPath").map_or("-".into(), |p| path(g, p));
        let rest = [
            "value",
            "resultSeverity",
            "sourceConstraintComponent",
            "sourceConstraint",
            "sourceShape",
        ];
        let rest = rest.map(text).join(" ");
        out.push(format!("{} {path} {rest}", text("focusNode")).replace(SH, "sh:"));
    }
    out.sort();
    // some tests have the same result more than once, which says nothing more
    out.dedup();
    let conforms = g.sh(report, "conforms").next().and_then(literal).unwrap();
    (conforms.value().to_owned(), out)
}

/// What a test expects, and what happens.
fn run(file: &FilePath, manifest: &Graph, test: &Term) -> Result<(), String> {
    let one = |s: &Term, ns, name| manifest.values(s, ns, name).next().unwrap().clone();
    let action = one(test, TESTS, "action");
    let path = |name| {
        let n = one(&action, SHT, name);
        let n = iri(&n).unwrap().as_str().rsplit('/').next().unwrap();
        match n {
            "" => file.to_owned(),
            n => file.with_file_name(n),
        }
    };
    let data = graph(&path("dataGraph"));
    let registry = classes(&data);
    let empty = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
        <md:FullModel rdf:about="urn:uuid:0"><md:Model.profile>http://example.org/T/1</md:Model.profile></md:FullModel></rdf:RDF>"##;
    let bytes = |name: &str, data: Vec<u8>| Input::Bytes {
        name: name.into(),
        data,
    };
    let input = [bytes("empty.xml", empty.into())];
    let ds = read(&registry, &input, &ReadOptions::default());
    let ds = ds.unwrap().dataset;
    // a class stands for all those below it, whatever other shapes there are
    let shapes = bytes(
        "-Implicit-.ttl",
        std::fs::read(path("shapesGraph")).unwrap(),
    );
    let shapes = Arc::new(Shapes::load(&[shapes]).unwrap());
    let options = ValidateOptions {
        scope: Some(Scope::Together),
        ..ValidateOptions::default()
    };
    let (more, instance) = (triples(&data), ds.instances().next().unwrap().id());
    let all = || Triples::new(&ds).with_more(instance, &more);
    let report = validate_with(&ds, &shapes, &options, &all);
    let not_run: Vec<_> = report.not_run().map(|n| n.1.reason().to_owned()).collect();

    let expected = one(test, TESTS, "result");
    if iri(&expected).is_some_and(|n| n.as_str().ends_with("#Failure")) {
        return match not_run.is_empty() {
            true => Err("must not run".into()),
            false => Ok(()),
        };
    }
    if !not_run.is_empty() {
        return Err(format!("not run: {}", not_run.join("; ")));
    }
    let mut text = vec![];
    report.to_turtle(&ds, &mut text).unwrap();
    let written = Graph::read(&text, 0).unwrap();
    let mut reports = written.subjects();
    let is_report = |s: &&Term| written.has_type(s, SH, "ValidationReport");
    let found = results(&written, reports.find(is_report).unwrap());
    let expected = results(manifest, &expected);
    match found == expected {
        true => Ok(()),
        false => Err(format!("expected {expected:#?}\nfound {found:#?}")),
    }
}

#[test]
fn suite() {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../ENTSOE/w3c/data-shapes/data-shapes-test-suite/tests"
    );
    if !FilePath::new(root).is_dir() {
        eprintln!("skipped: no test data");
        return;
    }
    let mut all = vec![];
    files(FilePath::new(root), &mut all);
    let (mut passed, mut failed) = (0, vec![]);
    for file in all {
        let manifest = graph(&file);
        for test in manifest.subjects() {
            if !manifest.has_type(test, SHT, "Validate") {
                continue;
            }
            match run(&file, &manifest, test) {
                Ok(()) => passed += 1,
                Err(e) => failed.push((file.strip_prefix(root).unwrap().to_owned(), e)),
            }
        }
    }
    let name = |f: &FilePath| f.to_str().unwrap().replace('\\', "/");
    let is_known = |f: &FilePath, e: &str| {
        let mut all = DIFFERENT.iter();
        all.any(|(known, why)| name(f) == *known && e.contains(why))
    };
    let known = failed.len();
    failed.retain(|(f, e)| !is_known(f, e));
    for (file, e) in &failed {
        println!("{}: {e}\n", file.display());
    }
    assert_eq!(failed.len(), 0, "others than expected");
    assert_eq!((passed, known), (113, DIFFERENT.len()));
}
