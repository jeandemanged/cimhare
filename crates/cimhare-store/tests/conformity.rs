// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Loads the conformity models with a plain RDF parser, reads them back from the store and compares
//! the triples, the navigation in both directions and the columns. Skipped without test data.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_meta::*;
use cimhare_store::*;
use oxrdf::{NamedOrBlankNode, Term};
use oxrdfxml::RdfXmlParser;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const BASE: &str = "http://base/x";

type Triples = BTreeMap<(String, String, String), usize>;

/// The reader's view of one file.
struct Parsed {
    builder: InstanceBuilder,
    triples: Triples,
    /// (source, end, target)
    refs: Vec<(String, EndId, String)>,
}

/// `http://base/x#_a` and `urn:uuid:a` to `a`; written apart from the store's own rule.
fn key(iri: &str) -> String {
    let s = iri
        .strip_prefix("urn:uuid:")
        .or(iri.strip_prefix(BASE).and_then(|s| s.strip_prefix('#')))
        .unwrap_or(iri);
    s.strip_prefix('_').unwrap_or(s).to_owned()
}
fn is_object(iri: &str) -> bool {
    iri.starts_with("urn:uuid:") || iri.starts_with(BASE)
}
fn number(text: &str) -> String {
    text.trim()
        .parse::<f64>()
        .map_or(text.to_owned(), |f| format!("{f:?}"))
}
fn is_float(p: &ProfileSet, a: AttrId) -> bool {
    matches!(
        p.attribute(a).datatype(),
        Datatype::Primitive(Primitive::Float | Primitive::Decimal)
    )
}

fn parse(p: &Arc<ProfileSet>, file: &Path) -> Parsed {
    let data = std::fs::read(file).unwrap();
    let mut builder = InstanceBuilder::new(
        Arc::clone(p),
        InstanceInfo {
            name: file.display().to_string(),
            ..InstanceInfo::default()
        },
    );
    let text = String::from_utf8_lossy(&data);
    let defined: BTreeSet<&str> = text
        .split("rdf:ID=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .collect();
    // subject to its properties; compounds are blank nodes
    let mut order = vec![];
    let mut subjects: HashMap<String, Vec<(String, Term)>> = HashMap::new();
    for t in RdfXmlParser::new()
        .with_base_iri(BASE)
        .unwrap()
        .for_slice(&data)
    {
        let t = t.unwrap();
        let s = match t.subject {
            NamedOrBlankNode::NamedNode(n) => n.into_string(),
            NamedOrBlankNode::BlankNode(b) => b.to_string(),
        };
        subjects
            .entry(s.clone())
            .or_insert_with(|| {
                order.push(s);
                vec![]
            })
            .push((t.predicate.into_string(), t.object));
    }
    let mut out = Triples::new();
    let mut refs = vec![];
    for s in order.iter().filter(|s| !s.starts_with("_:")) {
        let props = &subjects[s];
        for class in props.iter().filter(|(q, _)| q == TYPE) {
            let Term::NamedNode(c) = &class.1 else {
                panic!()
            };
            *out.entry((key(s), TYPE.into(), c.as_str().into()))
                .or_default() += 1;
        }
        let Some((_, Term::NamedNode(c))) = props.iter().find(|(q, _)| q == TYPE) else {
            panic!("{s} has no type")
        };
        let id = s.strip_prefix(BASE).and_then(|s| s.strip_prefix('#'));
        let spelling = if id.is_some_and(|i| defined.contains(i)) {
            Spelling::Id
        } else {
            Spelling::AboutFragment
        };
        let row = match p.class_by_iri(c.as_str()) {
            Some(c) => builder.object(s.trim_start_matches(BASE), spelling, c.id()),
            None => builder.unknown_object(s.trim_start_matches(BASE), spelling, c.as_str()),
        };
        fill(
            p,
            &mut builder,
            row,
            &key(s),
            &key(s),
            props,
            &subjects,
            &mut out,
            &mut refs,
        );
    }
    Parsed {
        builder,
        triples: out,
        refs,
    }
}

#[allow(clippy::too_many_arguments)]
fn fill(
    p: &ProfileSet,
    b: &mut InstanceBuilder,
    row: RowId,
    object: &str,
    path: &str,
    props: &[(String, Term)],
    subjects: &HashMap<String, Vec<(String, Term)>>,
    out: &mut Triples,
    refs: &mut Vec<(String, EndId, String)>,
) {
    for (q, o) in props.iter().filter(|(q, _)| q != TYPE) {
        let mut add = |v: String| *out.entry((path.into(), q.clone(), v)).or_default() += 1;
        match (p.property_by_iri(q), o) {
            (Some(PropertyId::Attribute(a)), Term::Literal(l)) => {
                let ok = b.attribute(row, a, l.value());
                assert!(ok, "{q}: {l}");
                add(if is_float(p, a) {
                    number(l.value())
                } else {
                    l.value().into()
                });
            }
            (Some(PropertyId::Attribute(a)), Term::NamedNode(n)) => {
                b.attribute(row, a, n.as_str());
                add(n.as_str().into());
            }
            (Some(PropertyId::Attribute(a)), Term::BlankNode(n)) => {
                let inner = b.compound(row, a);
                let path = format!("{path} {q}");
                fill(
                    p,
                    b,
                    inner,
                    object,
                    &path,
                    &subjects[&n.to_string()],
                    subjects,
                    out,
                    refs,
                );
            }
            (Some(PropertyId::End(e)), Term::NamedNode(n)) => {
                let t = b.intern(n.as_str().trim_start_matches(BASE));
                b.reference(row, e, t);
                add(key(n.as_str()));
                refs.push((object.into(), e, key(n.as_str())));
            }
            (None, Term::NamedNode(n)) if is_object(n.as_str()) => {
                let t = b.intern(n.as_str().trim_start_matches(BASE));
                b.undeclared(row, q, StatementValue::Object(t));
                add(key(n.as_str()));
            }
            (None, Term::NamedNode(n)) => {
                b.undeclared(row, q, StatementValue::Iri(n.as_str()));
                add(n.as_str().into());
            }
            (None, Term::Literal(l)) => {
                b.undeclared(
                    row,
                    q,
                    StatementValue::Text {
                        text: l.value(),
                        datatype: None,
                        language: None,
                    },
                );
                add(l.value().into());
            }
            x => panic!("{q}: {x:?}"),
        }
    }
}

fn attribute_back(
    p: &ProfileSet,
    path: &str,
    a: AttrId,
    v: Value<'_>,
    odd: Option<&str>,
    out: &mut Triples,
) {
    let text = match v {
        Value::Float(x) => format!("{x:?}"),
        Value::Integer(x) => odd.map_or(x.to_string(), str::to_owned),
        Value::Boolean(x) => odd.map_or(x.to_string(), str::to_owned),
        Value::Text(t) | Value::Invalid(t) => t.to_owned(),
        Value::Literal(l) => p.literal(l).iri().to_owned(),
        Value::Compound(c) => {
            let path = format!("{path} {}", p.attribute(a).iri());
            return c
                .values()
                .for_each(|(a, v)| attribute_back(p, &path, a, v, None, out));
        }
        x => panic!("{x:?}"),
    };
    *out.entry((path.to_owned(), p.attribute(a).iri().to_owned(), text))
        .or_default() += 1;
}

/// Returns (triples, references) checked.
fn check(p: &Arc<ProfileSet>, files: &[PathBuf]) -> (usize, usize) {
    let mut loader = Loader::new(Arc::clone(p));
    let (mut want, mut refs) = (vec![], vec![]);
    for f in files {
        let x = parse(p, f);
        loader.add(x.builder);
        want.push(x.triples);
        refs.extend(x.refs);
    }
    let start = std::time::Instant::now();
    let (ds, problems) = loader.finish();
    let time = start.elapsed();
    let mut back: Vec<Triples> = vec![Triples::new(); files.len()];
    for f in ds.objects().flat_map(|o| o.fragments()) {
        let out = &mut back[f.instance().id().index()];
        let s = key(&f.object().iri());
        *out.entry((s.clone(), TYPE.into(), f.class_iri().into()))
            .or_default() += 1;
        for (a, v) in f.attributes() {
            let table = f
                .instance()
                .tables()
                .find(|t| Some(t.class().id()) == f.class().map(|c| c.id()));
            let odd = matches!(v, Value::Integer(_) | Value::Boolean(_)).then(|| {
                let t = table?;
                let row = t.objects().iter().position(|o| *o == f.object().id())?;
                t.column(PropertyId::Attribute(a))?.source_text(row)
            });
            attribute_back(p, &s, a, v, odd.flatten(), out);
        }
        for (e, t) in f.references() {
            *out.entry((
                s.clone(),
                p.end(e).iri().into(),
                key(&ds.object_by_id(t).iri()),
            ))
            .or_default() += 1;
        }
        for u in f.undeclared() {
            let v = match u.value {
                StatementValue::Object(o) => key(&ds.object_by_id(o).iri()),
                StatementValue::Iri(i) => i.to_owned(),
                StatementValue::Text { text, .. } => text.to_owned(),
                x => panic!("{x:?}"),
            };
            *out.entry((s.clone(), u.predicate.into(), v)).or_default() += 1;
        }
    }
    for (i, (a, b)) in want.iter().zip(&back).enumerate() {
        if a != b {
            let missing: Vec<_> = a
                .iter()
                .filter(|(k, n)| b.get(*k) != Some(n))
                .take(3)
                .collect();
            let extra: Vec<_> = b
                .iter()
                .filter(|(k, n)| a.get(*k) != Some(n))
                .take(3)
                .collect();
            panic!(
                "{}: missing {missing:#?} extra {extra:#?}",
                files[i].display()
            );
        }
    }

    // both directions, against a list made from the files only
    let mut nav: BTreeMap<(String, EndId), BTreeSet<String>> = BTreeMap::new();
    for (s, e, t) in &refs {
        nav.entry((s.clone(), *e)).or_default().insert(t.clone());
        nav.entry((t.clone(), e.opposite()))
            .or_default()
            .insert(s.clone());
    }
    let mut seen = 0;
    for o in ds.objects().chain(ds.unresolved()) {
        let k = key(&o.iri());
        for e in p.ends() {
            let got: Vec<_> = o.targets(e.id()).map(|t| key(&t.iri())).collect();
            if got.is_empty() {
                continue;
            }
            let set: BTreeSet<_> = got.iter().cloned().collect();
            assert_eq!(set.len(), got.len(), "repeated target");
            assert_eq!(Some(&set), nav.get(&(k.clone(), e.id())), "{k} {}", e.iri());
            seen += 1;
        }
    }
    assert_eq!(seen, nav.len());

    // the same number of values in the columns
    let cells: usize = ds
        .tables()
        .flat_map(|t| t.columns())
        .map(|c| {
            c.validity()
                .iter()
                .map(|w| w.count_ones() as usize)
                .sum::<usize>()
                + c.extra_values().count()
                + c.extra_references().count()
        })
        .sum();
    let read: usize = ds
        .objects()
        .flat_map(|o| o.fragments())
        .filter(|f| f.class().is_some())
        .map(|f| f.attributes().count() + f.references().count())
        .sum();
    assert_eq!(cells, read);
    let n = want.iter().flat_map(|t| t.values()).sum();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    problems
        .iter()
        .for_each(|p| *kinds.entry(format!("{:?}", p.kind)).or_default() += 1);
    println!(
        "{:>8} triples, {} files, finish {time:?}, unresolved {}, conflicts {}, problems {kinds:?}",
        n,
        files.len(),
        ds.unresolved().count(),
        ds.conflicts().count()
    );
    (n, refs.len())
}

fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"))
}
/// Directories below `dir` that contain `.xml` files, each with its files.
fn models(dir: &Path, out: &mut Vec<Vec<PathBuf>>) {
    let Ok(d) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files = vec![];
    for p in d.map(|e| e.unwrap().path()) {
        if p.is_dir() {
            models(&p, out);
        } else if p.extension().is_some_and(|e| e == "xml") {
            files.push(p);
        }
    }
    files.sort();
    if !files.is_empty() {
        out.push(files);
    }
}
fn run(profiles: &str, models_dir: &str, real: bool) {
    let dir = root().join("profiles").join(profiles);
    let mut all = vec![];
    models(&root().join(models_dir), &mut all);
    all.retain(|m| m[0].to_string_lossy().to_lowercase().contains("realgrid") == real);
    if !dir.is_dir() || all.is_empty() {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return;
    }
    let (p, _) = Registry::new().load("set", &[Source::dir(dir)]).unwrap();
    for m in &all {
        print!("{:70} ", m[0].parent().unwrap().display());
        let (triples, refs) = check(&p, m);
        assert!(triples > 0 && refs > 0);
    }
}

/// The CGMES 2.4.15 models are zips: two of them, unpacked once into Cargo's temporary folder.
fn unpacked_2_4_15() -> String {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cgmes-2.4.15");
    for (zip, dir) in [
        (
            "MicroGrid/BaseCase_BC/CGMES_v2.4.15_MicroGridTestConfiguration_BC_Assembled_v2.zip",
            "micro",
        ),
        (
            "RealGrid/CGMES_v2.4.15_RealGridTestConfiguration_v2.zip",
            "realgrid",
        ),
    ] {
        let to = out.join(dir);
        let Ok(f) = std::fs::File::open(root().join("conformity/2.4.15/casv2").join(zip)) else {
            continue;
        };
        if !to.is_dir() {
            zip::ZipArchive::new(f).unwrap().extract(&to).unwrap();
        }
    }
    out.display().to_string()
}
#[test]
fn cgmes_2_4_15() {
    run(
        "cgmes-2.4.15/CGMES/Original/RDFS",
        &unpacked_2_4_15(),
        false,
    );
}
#[test]
fn cgmes_3_0() {
    run("cgmes-3.0/CGMES/RDFS", "conformity/3.0", false);
}
/// Slow: run with `cargo test --release -- --ignored`.
#[test]
#[ignore]
fn real_grid() {
    run("cgmes-2.4.15/CGMES/Original/RDFS", &unpacked_2_4_15(), true);
    run("cgmes-3.0/CGMES/RDFS", "conformity/3.0", true);
}
