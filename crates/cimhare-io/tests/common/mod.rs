// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Compares a loaded instance with what a plain RDF parser finds in the same file.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use cimhare_meta::*;
use cimhare_store::*;
use oxrdf::{NamedOrBlankNode, Term};
use oxrdfxml::RdfXmlParser;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

const BASE: &str = "http://base/x";
const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
/// (subject, predicate, object) with the number of times. Nested values have a path as subject.
/// References start with `<`.
pub type Triples = BTreeMap<(String, String, String), usize>;

pub fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"))
}

fn key(iri: &str) -> String {
    let s = iri
        .strip_prefix("urn:uuid:")
        .or(iri.strip_prefix(BASE).and_then(|s| s.strip_prefix('#')))
        .unwrap_or(iri);
    s.strip_prefix('_').unwrap_or(s).to_owned()
}
fn number(p: &ProfileSet, property: &str, text: &str) -> String {
    match p.property_by_iri(property) {
        Some(PropertyId::Attribute(a))
            if matches!(
                p.attribute(a).datatype(),
                Datatype::Primitive(Primitive::Float | Primitive::Decimal)
            ) =>
        {
            text.trim()
                .parse::<f64>()
                .map_or(text.to_owned(), |f| format!("{f:?}"))
        }
        _ => text.to_owned(),
    }
}

/// Triples of a file, without those of compounds' own types, which the profile set implies.
pub fn expected(p: &ProfileSet, data: &[u8]) -> Triples {
    triples(p, data, &key)
}
/// The same with all IRIs as a plain parser sees them.
pub fn exact(p: &ProfileSet, data: &[u8]) -> Triples {
    triples(p, data, &str::to_owned)
}
/// Triples of a Turtle or TriG file, all graphs together, as [`expected`] gives them.
pub fn expected_trig(p: &ProfileSet, data: &[u8]) -> Triples {
    let quads = oxttl::TriGParser::new()
        .with_base_iri(BASE)
        .unwrap()
        .for_slice(data)
        .map(|q| {
            let q = q.unwrap();
            (q.subject, q.predicate, q.object)
        });
    collect(p, quads, &key)
}
fn triples(p: &ProfileSet, data: &[u8], key: &dyn Fn(&str) -> String) -> Triples {
    let parsed = RdfXmlParser::new()
        .with_base_iri(BASE)
        .unwrap()
        .for_slice(data)
        .map(|t| {
            let t = t.unwrap();
            (t.subject, t.predicate, t.object)
        });
    collect(p, parsed, key)
}
fn collect(
    p: &ProfileSet,
    all: impl Iterator<Item = (NamedOrBlankNode, oxrdf::NamedNode, Term)>,
    key: &dyn Fn(&str) -> String,
) -> Triples {
    let mut subjects: HashMap<String, Vec<(String, Term)>> = HashMap::new();
    for (subject, predicate, object) in all {
        let s = match subject {
            NamedOrBlankNode::NamedNode(n) => n.into_string(),
            NamedOrBlankNode::BlankNode(b) => b.to_string(),
        };
        subjects
            .entry(s)
            .or_default()
            .push((predicate.into_string(), object));
    }
    let mut out = Triples::new();
    for (s, props) in subjects.iter().filter(|(s, _)| !s.starts_with("_:")) {
        walk(p, &key(s), props, &subjects, key, &mut out);
    }
    out
}
fn walk(
    p: &ProfileSet,
    path: &str,
    props: &[(String, Term)],
    subjects: &HashMap<String, Vec<(String, Term)>>,
    key: &dyn Fn(&str) -> String,
    out: &mut Triples,
) {
    for (q, o) in props {
        let v = match o {
            Term::NamedNode(n) if q == TYPE => format!("<{}", n.as_str()),
            Term::NamedNode(n) => format!("<{}", key(n.as_str())),
            Term::Literal(l) => {
                number(p, q, l.value()) + &l.language().map_or(String::new(), |l| format!("@{l}"))
            }
            Term::BlankNode(b) => {
                let path = format!("{path} {q}");
                let compound = matches!(p.property_by_iri(q), Some(PropertyId::Attribute(_)));
                let inner: Vec<_> = subjects
                    .get(&b.to_string())
                    .map_or(&[][..], |v| v)
                    .iter()
                    .filter(|(q, _)| !compound || q != TYPE)
                    .cloned()
                    .collect();
                walk(p, &path, &inner, subjects, key, out);
                continue;
            }
        };
        *out.entry((path.into(), q.clone(), v)).or_default() += 1;
    }
}

/// Triples of all instances, in order.
pub fn loaded(ds: &Dataset) -> Vec<Triples> {
    let p = ds.profile_set();
    let mut out: Vec<Triples> = vec![];
    for i in ds.instances() {
        let mut t = Triples::new();
        if let Some(m) = &i.info().model {
            let s = key(m);
            t.insert(
                (
                    s.clone(),
                    TYPE.into(),
                    "<http://iec.ch/TC57/61970-552/ModelDescription/1#FullModel".into(),
                ),
                1,
            );
            i.header().for_each(|h| statement(ds, &s, &h, &mut t));
        }
        out.push(t);
    }
    // ids have gaps once a file was removed
    let ids: Vec<_> = ds.instances().map(|i| i.id()).collect();
    let at = |i: InstanceId| ids.iter().position(|x| *x == i).unwrap();
    for table in ds.tables() {
        for (row, o) in table.objects().iter().enumerate() {
            let f = table.fragment(row);
            assert_eq!(f.object().id(), *o);
            let odd = |a| {
                table
                    .column(PropertyId::Attribute(a))
                    .and_then(|c| c.source_text(row))
            };
            fragment(p, ds, f, &odd, &mut out[at(table.instance().id())]);
        }
    }
    for f in ds
        .objects()
        .flat_map(|o| o.fragments())
        .filter(|f| f.class().is_none())
    {
        fragment(p, ds, f, &|_| None, &mut out[at(f.instance().id())]);
    }
    out
}
fn fragment<'d>(
    p: &ProfileSet,
    ds: &Dataset,
    f: Fragment<'d>,
    odd: &dyn Fn(AttrId) -> Option<&'d str>,
    t: &mut Triples,
) {
    let s = key(&f.object().iri());
    if !f.class_iri().is_empty() {
        *t.entry((s.clone(), TYPE.into(), format!("<{}", f.class_iri())))
            .or_default() += 1;
    }
    for (a, v) in f.attributes() {
        attribute(p, ds, &s, a, v, odd(a), t);
    }
    for (e, o) in f.references() {
        *t.entry((
            s.clone(),
            p.end(e).iri().into(),
            format!("<{}", key(&ds.object_by_id(o).iri())),
        ))
        .or_default() += 1;
    }
    f.undeclared().for_each(|u| statement(ds, &s, &u, t));
}
fn attribute(
    p: &ProfileSet,
    ds: &Dataset,
    path: &str,
    a: AttrId,
    v: Value<'_>,
    odd: Option<&str>,
    t: &mut Triples,
) {
    let q = p.attribute(a).iri();
    let v = match v {
        Value::Float(x) => format!("{x:?}"),
        Value::Integer(x) => odd.map_or(x.to_string(), str::to_owned),
        Value::Boolean(x) => odd.map_or(x.to_string(), str::to_owned),
        Value::Invalid(x) if matches!(p.attribute(a).datatype(), Datatype::Enumeration(_)) => {
            format!("<{x}")
        }
        Value::Text(x) | Value::Invalid(x) => x.to_owned(),
        Value::LangText { text, language } => format!("{text}@{language}"),
        Value::Literal(l) => format!("<{}", p.literal(l).iri()),
        Value::Compound(c) => {
            let path = format!("{path} {q}");
            c.values()
                .for_each(|(a, v)| attribute(p, ds, &path, a, v, None, t));
            return c.undeclared().for_each(|u| statement(ds, &path, &u, t));
        }
        x => panic!("{x:?}"),
    };
    *t.entry((path.into(), q.into(), v)).or_default() += 1;
}
fn statement(ds: &Dataset, path: &str, s: &Statement<'_>, t: &mut Triples) {
    let v = match &s.value {
        StatementValue::Object(o) => format!("<{}", key(&ds.object_by_id(*o).iri())),
        StatementValue::Iri(i) if s.predicate == TYPE => format!("<{i}"),
        StatementValue::Iri(i) => format!("<{}", key(i)),
        StatementValue::Text { text, language, .. } => {
            (*text).to_owned() + &language.map_or(String::new(), |l| format!("@{l}"))
        }
        StatementValue::Nested(v) => {
            let path = format!("{path} {}", s.predicate);
            return v.iter().for_each(|s| statement(ds, &path, s, t));
        }
        x => panic!("{x:?}"),
    };
    *t.entry((path.into(), s.predicate.into(), v)).or_default() += 1;
}

pub fn compare(name: &str, want: &Triples, got: &Triples) {
    if want != got {
        let missing: Vec<_> = want
            .iter()
            .filter(|(k, n)| got.get(*k) != Some(n))
            .take(4)
            .collect();
        let extra: Vec<_> = got
            .iter()
            .filter(|(k, n)| want.get(*k) != Some(n))
            .take(4)
            .collect();
        panic!("{name}: missing {missing:#?} extra {extra:#?}");
    }
}

/// A directory that does not exist yet.
pub fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("cimhare-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}
