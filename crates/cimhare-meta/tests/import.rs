// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Import of small hand-written profiles.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_meta::*;
use std::sync::Arc;

const NS: &str = "http://example.org/cim#";
const M: &str = "http://iec.ch/TC57/1999/rdf-schema-extensions-19990926#";
const EQ: &str = include_str!("../../../tests/data/rdfs/new-eq.rdf");
const SSH: &str = include_str!("../../../tests/data/rdfs/old-ssh.rdf");

fn src(name: &str, text: &str) -> Source {
    Source::Bytes {
        name: name.into(),
        data: text.as_bytes().to_vec(),
    }
}
fn load(files: &[Source]) -> Result<(Arc<ProfileSet>, Vec<Diagnostic>), Error> {
    Registry::new().load("test", files)
}
/// A file with only the given descriptions.
fn rdfs(body: &str) -> String {
    format!(
        r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#" xmlns:cims="{M}" xml:base="http://example.org/cim">
{body}
</rdf:RDF>"##
    )
}
fn class(name: &str, more: &str) -> String {
    format!(
        r##"<rdf:Description rdf:about="#{name}"><rdf:type rdf:resource="http://www.w3.org/2000/01/rdf-schema#Class"/>{more}</rdf:Description>"##
    )
}
fn prop(name: &str, more: &str) -> String {
    format!(
        r##"<rdf:Description rdf:about="#{name}"><rdf:type rdf:resource="http://www.w3.org/1999/02/22-rdf-syntax-ns#Property"/>{more}</rdf:Description>"##
    )
}
fn kinds(d: &[Diagnostic]) -> Vec<DiagnosticKind> {
    d.iter().map(|d| d.kind).collect()
}
fn attr(s: &ProfileSet, iri: &str) -> AttrId {
    match s.property_by_iri(iri) {
        Some(PropertyId::Attribute(a)) => a,
        x => panic!("{iri}: {x:?}"),
    }
}
fn end(s: &ProfileSet, iri: &str) -> EndId {
    match s.property_by_iri(iri) {
        Some(PropertyId::End(e)) => e,
        x => panic!("{iri}: {x:?}"),
    }
}

#[test]
fn structure() {
    let (s, d) = load(&[src("eq", EQ), src("ssh", SSH)]).unwrap();
    assert_eq!(d, []);
    let c = |n: &str| s.class_by_iri(&format!("{NS}{n}")).unwrap();
    let (thing, line, pin) = (c("Thing"), c("Line"), c("Pin"));
    assert!(
        line.is_a(thing.id())
            && line.is_a(line.id())
            && !thing.is_a(line.id())
            && !line.is_a(pin.id())
    );
    assert_eq!(
        thing
            .descendants()
            .map(|c| c.local_name())
            .collect::<Vec<_>>(),
        ["Line", "Pin"]
    );
    assert_eq!(
        line.ancestors().map(|c| c.local_name()).collect::<Vec<_>>(),
        ["Thing"]
    );
    assert_eq!(thing.documentation(), Some("Root of everything."));
    assert_eq!(
        thing.source(),
        &SourceLocation {
            source: "eq".into(),
            line: 12
        }
    );
    assert_eq!(pin.stereotypes().collect::<Vec<_>>(), ["European"]);
    assert!(c("Address").is_compound() && !line.is_compound());
    // datatypes and enumerations are not classes, and their parts are not attributes
    assert!(
        s.class_by_iri(&format!("{NS}Resistance")).is_none()
            && s.class_by_iri(&format!("{NS}Color")).is_none()
    );
    assert_eq!(s.property_by_iri(&format!("{NS}Resistance.value")), None);

    // inherited first; the extension attribute keeps its own namespace
    let names: Vec<_> = line.all_attributes().map(|a| a.iri()).collect();
    let want = [
        &format!("{NS}Thing.name"),
        "http://example.org/ext#Thing.color",
        &format!("{NS}Line.address"),
        &format!("{NS}Line.r"),
    ];
    assert_eq!(names, want);
    let r = s.attribute(attr(&s, &format!("{NS}Line.r")));
    assert_eq!(r.datatype(), Datatype::Primitive(Primitive::Float));
    assert_eq!(
        r.unit(),
        Some(Unit {
            symbol: Some("ohm"),
            multiplier: None
        })
    );
    assert_eq!(
        s.attribute(attr(&s, want[2])).datatype(),
        Datatype::Compound(c("Address").id())
    );
    let Datatype::Enumeration(e) = s.attribute(attr(&s, want[1])).datatype() else {
        panic!()
    };
    // source order, not alphabetical
    assert_eq!(
        s.enumeration(e)
            .literals()
            .map(|l| l.local_name())
            .collect::<Vec<_>>(),
        ["Color.red", "Color.blue"]
    );
    assert_eq!(
        s.literal_by_iri(&format!("{NS}Color.red"))
            .unwrap()
            .enumeration()
            .id(),
        e
    );

    let to_line = s.end(end(&s, &format!("{NS}Pin.Line")));
    assert!(to_line.is_exchanged() && !to_line.opposite().is_exchanged());
    assert_eq!(to_line.opposite().iri(), format!("{NS}Line.Pins"));
    assert_eq!(to_line.opposite().opposite().id(), to_line.id());
    assert_eq!(
        to_line.id().association(),
        to_line.opposite().id().association()
    );
    assert_eq!(
        (to_line.declaring_class().id(), to_line.target_class().id()),
        (pin.id(), line.id())
    );
    assert!(
        s.namespaces().any(|n| n == ("ex", NS))
            && s.namespaces()
                .any(|n| n == ("ext", "http://example.org/ext#"))
    );
}

#[test]
fn usage_differs_between_profiles() {
    let (s, _) = load(&[src("eq", EQ), src("ssh", SSH)]).unwrap();
    let eq = s.profile_by_uri("http://example.org/EQ/1.2").unwrap();
    let ssh = s.profile_by_uri("http://example.org/SSH/1").unwrap();
    assert_eq!(
        (eq.keyword(), eq.title(), eq.version()),
        (Some("EQ"), "Equipment", Some("1.2.3"))
    );
    assert_eq!(
        (ssh.keyword(), ssh.title(), ssh.version()),
        (Some("SSH"), "SshProfile", None)
    );
    // stray space trimmed
    assert_eq!(
        ssh.uris().collect::<Vec<_>>(),
        ["http://example.org/SSH/1", "http://example.org/base/SSH/1"]
    );
    let line = s.class_by_iri(&format!("{NS}Line")).unwrap().id();
    assert_eq!(eq.class_usage(line), Some(ClassUsage::Concrete));
    assert_eq!(ssh.class_usage(line), Some(ClassUsage::Extended));
    let name = PropertyId::Attribute(attr(&s, &format!("{NS}Thing.name")));
    assert!(
        eq.multiplicity(name).unwrap().is_mandatory()
            && !ssh.multiplicity(name).unwrap().is_mandatory()
    );
    assert_eq!(ssh.attributes_of(line).count(), 1);
    assert_eq!(
        ssh.dependencies().map(|p| p.id()).collect::<Vec<_>>(),
        [eq.id()]
    );
    assert_eq!(eq.dependencies().count(), 0);
    // only the exchanged end has an owner
    let e = end(&s, &format!("{NS}Pin.Line"));
    assert_eq!(
        s.owners(PropertyId::End(e))
            .map(|p| p.id())
            .collect::<Vec<_>>(),
        [eq.id()]
    );
    assert_eq!(s.owners(PropertyId::End(e.opposite())).count(), 0);
    assert_eq!(s.owners(name).count(), 2);
}

#[test]
fn result_does_not_depend_on_file_order() {
    let dump = |f: &[Source]| {
        let mut v = vec![];
        load(f).unwrap().0.write_json(&mut v).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&v).unwrap();
        (
            v["attributes"].clone(),
            v["associationEnds"].clone(),
            v["enumerations"].clone(),
        )
    };
    assert_eq!(
        dump(&[src("a", EQ), src("b", SSH)]).1,
        dump(&[src("b", SSH), src("a", EQ)]).1
    );
    assert_eq!(
        dump(&[src("a", EQ), src("b", SSH)]),
        dump(&[src("b", SSH), src("a", EQ)])
    );
}

#[test]
fn repairs_are_reported() {
    let body = [
        class("A", ""),
        prop("A.x", r##"<cims:dataType rdf:resource="#Odd"/>"##),
        prop("orphan", r##"<cims:dataType rdf:resource="#Odd"/>"##),
        prop("A.B", r##"<rdfs:domain rdf:resource="#A"/><rdfs:range rdf:resource="#B"/><cims:AssociationUsed>Yes</cims:AssociationUsed>"##),
    ]
    .concat();
    let (s, d) = load(&[src("f", &rdfs(&body))]).unwrap();
    use DiagnosticKind::*;
    assert_eq!(
        kinds(&d),
        [
            UndefinedClass,
            MissingDomain,
            UnknownPrimitive,
            MissingDomain,
            MissingInverse
        ]
    );
    assert_eq!(d[0].iri, format!("{NS}B"));
    assert!(s.class_by_iri(&format!("{NS}B")).is_some());
    assert_eq!(s.property_by_iri(&format!("{NS}orphan")), None);
    let e = s.end(end(&s, &format!("{NS}A.B")));
    assert!(e.is_exchanged() && e.opposite().target_class().local_name() == "A");
}

#[test]
fn inheritance_cycle_does_not_hang() {
    let body = class("A", r##"<rdfs:subClassOf rdf:resource="#B"/>"##)
        + &class("B", r##"<rdfs:subClassOf rdf:resource="#A"/>"##);
    let (s, d) = load(&[src("f", &rdfs(&body))]).unwrap();
    assert_eq!(d.len(), 2);
    assert_eq!(s.classes().count(), 2);
}

#[test]
fn several_domains() {
    let d = r##"<d:domainIncludes xmlns:d="http://schema.org/" rdf:resource="#A"/><d:domainIncludes xmlns:d="http://schema.org/" rdf:resource="#B"/>"##;
    let s = class("String", "<cims:stereotype>Primitive</cims:stereotype>");
    let body = class("A", "")
        + &class("B", "")
        + &s
        + &prop(
            "note",
            &format!(r##"{d}<cims:dataType rdf:resource="#String"/>"##),
        );
    let (s, d) = load(&[src("f", &rdfs(&body))]).unwrap();
    assert_eq!(d, []);
    for c in s.classes() {
        assert_eq!(
            c.own_attributes()
                .map(|a| a.local_name())
                .collect::<Vec<_>>(),
            ["note"]
        );
    }
}

#[test]
fn errors() {
    let one = rdfs(
        &(class("A", "")
            + &class("B", "")
            + &prop(
                "A.x",
                r##"<rdfs:domain rdf:resource="#A"/><rdfs:range rdf:resource="#A"/>"##,
            )),
    );
    let two = rdfs(&prop("A.x", r##"<rdfs:range rdf:resource="#B"/>"##));
    let e = load(&[src("one", &one), src("two", &two)]).unwrap_err();
    assert!(
        matches!(&e, Error::Conflict { iri, .. } if iri.ends_with("A.x")),
        "{e}"
    );
    assert!(
        e.to_string().contains("one:") && e.to_string().contains("two:2"),
        "{e}"
    );
    let e = load(&[src(
        "bad",
        "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\n<oops></rdf:RDF>",
    )])
    .unwrap_err();
    assert!(
        matches!(&e, Error::Syntax { location, .. } if location.line == 3),
        "{e}"
    );
    assert!(matches!(
        load(&[Source::file("/no/such/file.rdf")]),
        Err(Error::Io { .. })
    ));
    assert!(matches!(load(&[]), Err(Error::NoFiles(_))));
    let mut r = Registry::new();
    r.load("x", &[src("eq", EQ)]).unwrap();
    assert!(matches!(
        r.load("x", &[src("eq", EQ)]),
        Err(Error::DuplicateName(_))
    ));
}

#[test]
fn detection() {
    let mut r = Registry::new();
    r.load("eq", &[src("eq", EQ)]).unwrap();
    let other = EQ
        .replace("example.org/cim", "example.org/other")
        .replace("example.org/EQ/1.2", "example.org/EQ/2");
    r.load("other", &[src("eq", &other)]).unwrap();
    let name = |r: &Registry, u: &[&str], n: &[&str]| r.detect(u, n).map(|s| s.name().to_owned());
    assert_eq!(
        name(&r, &["http://example.org/EQ/2"], &[NS]).as_deref(),
        Some("other")
    );
    assert_eq!(name(&r, &["http://unknown"], &[NS]).as_deref(), Some("eq"));
    assert_eq!(
        name(&r, &[], &["http://www.w3.org/1999/02/22-rdf-syntax-ns#"]),
        None
    );
    r.load("eq again", &[src("eq", EQ)]).unwrap();
    assert_eq!(name(&r, &["http://example.org/EQ/1.2"], &[]), None);
}

#[test]
fn one_sided_inverse_is_paired() {
    // x names the wrong end (a typo seen in the NC profiles), y names x
    let end = |n: &str, from: &str, to: &str, inv: &str, used: &str| {
        prop(
            n,
            &format!(
                r##"<rdfs:domain rdf:resource="#{from}"/><rdfs:range rdf:resource="#{to}"/><cims:inverseRoleName rdf:resource="#{inv}"/><cims:AssociationUsed>{used}</cims:AssociationUsed>"##
            ),
        )
    };
    let body = class("A", "")
        + &class("B", "")
        + &end("p", "A", "B", "q", "Yes")
        + &end("q", "B", "A", "p", "No")
        + &end("x", "B", "A", "p", "No")
        + &end("y", "A", "B", "x", "Yes");
    let (s, d) = load(&[src("f", &rdfs(&body))]).unwrap();
    assert_eq!(kinds(&d), [DiagnosticKind::MissingInverse]);
    assert_eq!(s.ends().len(), 4);
    let y = s.end(self::end(&s, &format!("{NS}y")));
    assert!(y.is_exchanged() && y.opposite().local_name() == "x");
}

#[test]
fn constraints_are_not_a_profile() {
    let shapes = rdfs(
        r##"<rdf:Description rdf:about="#Shapes"><rdf:type rdf:resource="http://www.w3.org/2002/07/owl#Ontology"/><keyword xmlns="http://www.w3.org/ns/dcat#">EQ</keyword></rdf:Description>
<rdf:Description rdf:about="#Line"><rdf:type rdf:resource="http://www.w3.org/ns/shacl#NodeShape"/></rdf:Description>"##,
    );
    assert!(is_constraints(shapes.as_bytes()));
    assert!(!is_constraints(EQ.as_bytes()));

    let (with, _) = load(&[src("eq", EQ), src("shapes", &shapes)]).unwrap();
    assert_eq!(with.profiles().len(), 1);
    assert!(matches!(
        load(&[src("shapes", &shapes)]),
        Err(Error::NoFiles(_))
    ));
}
