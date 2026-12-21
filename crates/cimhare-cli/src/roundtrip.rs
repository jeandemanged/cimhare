// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! `cimhare roundtrip`

use crate::show::{self, SHOWN, count, number};
use crate::{Common, Failure, Outcome};
use cimhare::io::{self, Input, ReadOptions, Style, WriteOptions};
use cimhare::meta::{PropertyId, Registry};
use cimhare::store::{
    Dataset, Entry, Fragment, InstanceId, ObjectId, Statement, StatementValue, Value,
};
use clap::Args;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

#[derive(Args)]
pub(crate) struct Options {
    /// Files, zips or directories
    #[arg(required = true, value_name = "INPUT")]
    inputs: Vec<PathBuf>,
    /// Keep the written files: a directory, or a zip if it ends in .zip
    #[arg(long, value_name = "PATH")]
    out: Option<PathBuf>,
    /// Write in canonical style: the same bytes for the same content
    #[arg(long)]
    canonical: bool,
}

pub(crate) fn run(o: &Options, common: &Common, out: &mut dyn Write) -> Result<Outcome, Failure> {
    let mut l = common.read(&o.inputs)?;
    show::print_warnings(&l);
    let options = WriteOptions {
        style: match o.canonical {
            true => Style::Canonical,
            false => Style::Source,
        },
        ..WriteOptions::default()
    };
    if let Some(path) = &o.out {
        let zip = |x: &std::ffi::OsStr| x.eq_ignore_ascii_case("zip");
        // headers are kept as read: the files must give back what was read
        let options = WriteOptions {
            headers: io::Headers::Keep,
            check: io::Check::Off,
            ..options.clone()
        };
        match path.extension().is_some_and(zip) {
            true => io::write_zip(&mut l.dataset, path, &options)?,
            false => io::write_dir(&mut l.dataset, path, &options)?,
        };
    }
    let before = &l.dataset;
    let mut registry = Registry::new();
    registry.add(before.profile_set().clone())?;
    let check = |i: InstanceId| -> Result<Comparison, String> {
        let mut data = vec![];
        io::write_instance(before, i, &mut data, &options).map_err(|e| show::error(&e))?;
        let written = Input::Bytes {
            // the extension may be of another format, or of none
            name: format!(
                "{}.{}",
                before.instance(i).info().name,
                options.format.extensions()[0]
            ),
            data,
        };
        // what is odd in the files was said above
        let read = ReadOptions {
            profile_set: Some(before.profile_set().name().into()),
            threads: 1,
            ..ReadOptions::default()
        };
        let after = io::read(&registry, &[written], &read).map_err(|e| show::error(&e))?;
        Ok(compare(before, i, &after.dataset))
    };
    // file by file, so that there is never a second copy of the whole model
    let files: Vec<_> = before.instances().map(|i| i.id()).collect();
    let mut found = Comparison::default();
    for c in in_parallel(&files, common.threads, check) {
        let c = c?;
        found.statements += c.statements;
        found.differences.extend(c.differences);
    }
    report(&found, files.len(), common.json, out)
}

/// Files checked at once by default. Each needs memory for its text and a second copy of its data.
const AT_ONCE: usize = 4;

/// Runs `f` on all items, the results in order.
fn in_parallel<T: Copy + Sync, R: Send>(
    items: &[T],
    threads: usize,
    f: impl Fn(T) -> R + Sync,
) -> Vec<R> {
    let cores = || std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = if threads == 0 {
        cores().min(AT_ONCE)
    } else {
        threads
    };
    let next = AtomicUsize::new(0);
    let done = Mutex::new(vec![]);
    let work = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(item) = items.get(i) else { break };
        let r = f(*item);
        // a panic of another thread ends the program anyway
        done.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((i, r));
    };
    std::thread::scope(|s| {
        for _ in 0..threads.min(items.len()) {
            s.spawn(work);
        }
    });
    let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
    done.sort_by_key(|r| r.0);
    done.into_iter().map(|r| r.1).collect()
}

fn report(
    c: &Comparison,
    files: usize,
    json: bool,
    out: &mut dyn Write,
) -> Result<Outcome, Failure> {
    if json {
        let one = |d: &Difference| json!({ "file": d.file, "object": d.object, "lost": d.lost, "added": d.added });
        let differences: Vec<_> = c.differences.iter().map(one).collect();
        let v = json!({
            "files": files, "statements": c.statements, "differences": differences,
        });
        show::json(out, &v)?;
    } else {
        let what = format!(
            "{}, {}",
            count(files, "file", "files"),
            count(c.statements, "statement", "statements")
        );
        match c.differences.len() {
            0 => writeln!(out, "{what}: the same after writing and reading again")?,
            n => writeln!(
                out,
                "{what}: {} differ after writing and reading again",
                number(n)
            )?,
        }
        for d in c.differences.iter().take(SHOWN) {
            writeln!(out, "{}: {}", d.file, d.object)?;
            for (sign, all) in [("-", &d.lost), ("+", &d.added)] {
                for text in all {
                    writeln!(out, "  {sign} {text}")?;
                }
            }
        }
        show::more(out, c.differences.len())?;
    }
    Ok(match c.differences.is_empty() {
        true => Outcome::Fine,
        false => Outcome::Difference,
    })
}

#[derive(Default)]
struct Comparison {
    statements: usize,
    differences: Vec<Difference>,
}
/// What differs in one object or header.
struct Difference {
    file: String,
    object: String,
    lost: Vec<String>,
    added: Vec<String>,
}

/// Compares a file of a dataset with the only file of another one. Both have the same profile set.
fn compare(before: &Dataset, file: InstanceId, after: &Dataset) -> Comparison {
    let c = Comparer {
        before,
        after,
        ids: (0..after.object_count() as u32)
            .map(|i| before.object(&after.object_by_id(ObjectId::from_index(i)).iri()))
            .map(|o| o.map(|o| o.id()))
            .collect(),
    };
    let mut result = Comparison {
        statements: 0,
        differences: vec![],
    };
    let mut add = |file: &str, object: String, lost: Vec<String>, added: Vec<String>| {
        if !lost.is_empty() || !added.is_empty() {
            result.differences.push(Difference {
                file: file.into(),
                object,
                lost,
                added,
            });
        }
    };
    let a = before.instance(file);
    match after.instances().next() {
        Some(b) => {
            let file = a.info().name.as_str();
            // header
            let all: Vec<_> = a.header().map(Entry::Undeclared).collect();
            let others: Vec<_> = b.header().map(Entry::Undeclared).collect();
            result.statements += all.len() + usize::from(a.info().model.is_some());
            let (mut lost, mut added) = c.entries(&all, &others);
            if a.info().model != b.info().model {
                lost.extend(a.info().model.clone());
                added.extend(b.info().model.clone());
            }
            add(file, "header".into(), lost, added);
            // objects; one can have several fragments in a file
            let mut others: HashMap<ObjectId, Vec<Fragment<'_>>> = HashMap::new();
            let mut new = vec![];
            for f in b.fragments() {
                match c.ids[f.object().id().index()] {
                    Some(id) => others.entry(id).or_default().push(f),
                    None => new.push(f),
                }
            }
            for f in a.fragments() {
                let id = f.object().id();
                let entries: Vec<_> = f.entries().collect();
                result.statements += 1 + entries.iter().map(statements).sum::<usize>();
                let name = || show::object(before, id);
                let same_class = |o: &Fragment<'_>| o.class_iri() == f.class_iri();
                let other = others
                    .get_mut(&id)
                    .and_then(|all| Some(all.remove(all.iter().position(same_class)?)));
                match other {
                    None => add(
                        file,
                        name(),
                        vec![format!("the object, {}", f.class_iri())],
                        vec![],
                    ),
                    Some(o) => {
                        let (lost, added) = c.entries(&entries, &o.entries().collect::<Vec<_>>());
                        if !lost.is_empty() || !added.is_empty() {
                            add(file, name(), lost, added);
                        }
                    }
                }
            }
            new.extend(others.into_values().flatten());
            new.sort_by_key(|f| f.object().id());
            for f in new {
                let name = show::object(after, f.object().id());
                add(
                    file,
                    name,
                    vec![],
                    vec![format!("the object, {}", f.class_iri())],
                );
            }
        }
        _ => {
            add(
                &a.info().name,
                "file".into(),
                vec!["all of it".into()],
                vec![],
            );
        }
    }
    result
}
fn statements(e: &Entry<'_>) -> usize {
    fn nested(s: &Statement<'_>) -> usize {
        match &s.value {
            StatementValue::Nested(all) => 1 + all.iter().map(nested).sum::<usize>(),
            _ => 1,
        }
    }
    match e {
        Entry::Attribute {
            value: Value::Compound(c),
            ..
        } => 1 + c.entries().map(|e| statements(&e)).sum::<usize>(),
        Entry::Undeclared(s) => nested(s),
        _ => 1,
    }
}

struct Comparer<'d> {
    before: &'d Dataset,
    after: &'d Dataset,
    /// The object of `before` with the same identifier, for each of `after`.
    ids: Vec<Option<ObjectId>>,
}
impl Comparer<'_> {
    /// What is only in one of two lists, whatever the order.
    fn entries(&self, a: &[Entry<'_>], b: &[Entry<'_>]) -> (Vec<String>, Vec<String>) {
        // nearly always they are in the same order
        if a.len() == b.len() && a.iter().zip(b).all(|(a, b)| self.same(a, b)) {
            return (vec![], vec![]);
        }
        let mut rest: Vec<_> = b.iter().collect();
        let mut lost = vec![];
        for e in a {
            match rest.iter().position(|o| self.same(e, o)) {
                Some(i) => drop(rest.remove(i)),
                None => lost.push(text(self.before, e)),
            }
        }
        (lost, rest.iter().map(|e| text(self.after, e)).collect())
    }
    fn same(&self, a: &Entry<'_>, b: &Entry<'_>) -> bool {
        match (a, b) {
            (
                Entry::Attribute {
                    attribute: a,
                    value: v,
                    source_text: s,
                },
                Entry::Attribute {
                    attribute: b,
                    value: w,
                    source_text: t,
                },
            ) => a == b && s == t && self.same_value(*v, *w),
            (Entry::Reference { end: a, target: t }, Entry::Reference { end: b, target: u }) => {
                a == b && self.same_object(*t, *u)
            }
            (Entry::Undeclared(a), Entry::Undeclared(b)) => self.same_statement(a, b),
            _ => false,
        }
    }
    fn same_object(&self, a: ObjectId, b: ObjectId) -> bool {
        self.ids[b.index()] == Some(a)
    }
    fn same_value(&self, a: Value<'_>, b: Value<'_>) -> bool {
        match (a, b) {
            (Value::Compound(a), Value::Compound(b)) => {
                let (x, y): (Vec<_>, Vec<_>) = (a.entries().collect(), b.entries().collect());
                let (lost, added) = self.entries(&x, &y);
                a.class() == b.class() && lost.is_empty() && added.is_empty()
            }
            // also compares NaN and the sign of zero
            (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
            (a, b) => a == b,
        }
    }
    fn same_statement(&self, a: &Statement<'_>, b: &Statement<'_>) -> bool {
        a.predicate == b.predicate
            && match (&a.value, &b.value) {
                (StatementValue::Object(a), StatementValue::Object(b)) => self.same_object(*a, *b),
                (StatementValue::Nested(a), StatementValue::Nested(b)) => {
                    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| self.same_statement(a, b))
                }
                (a, b) => a == b,
            }
    }
}
fn text(ds: &Dataset, e: &Entry<'_>) -> String {
    let (name, value): (String, Json) = match e {
        Entry::Attribute {
            attribute,
            value,
            source_text,
        } => (
            show::property(ds, PropertyId::Attribute(*attribute)),
            source_text.map_or_else(|| show::value(ds, *value), |t| json!(t)),
        ),
        Entry::Reference { end, target } => (
            show::property(ds, PropertyId::End(*end)),
            show::reference(ds, *target),
        ),
        Entry::Undeclared(s) => (s.predicate.to_owned(), show::statement(ds, s)),
        e => (String::new(), json!(format!("{e:?}"))),
    };
    format!("{name}: {}", show::text(&value))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use cimhare::meta::Source;

    /// Reads one file with these objects.
    fn dataset(registry: &Registry, body: &str) -> Dataset {
        let data = format!(
            r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#"
            xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
            <md:FullModel rdf:about="urn:uuid:m"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>{body}</rdf:RDF>"##
        );
        let input = Input::Bytes {
            name: "m.xml".into(),
            data: data.into(),
        };
        let l = io::read(registry, &[input], &ReadOptions::default());
        l.unwrap().dataset
    }

    #[test]
    fn finds_every_difference() {
        let mut registry = Registry::new();
        let eq = Source::Bytes {
            name: "eq".into(),
            data: include_bytes!("../../../tests/data/rdfs/new-eq.rdf").to_vec(),
        };
        registry.load("test", &[eq]).unwrap();
        const LINE: &str = r##"<c:Line rdf:ID="_1"><c:Line.r>1.5</c:Line.r><c:Thing.name>a</c:Thing.name>
            <c:Line.address><c:Address><x:street>b</x:street></c:Address></c:Line.address><x:odd rdf:resource="#_1"/></c:Line>
            <c:Pin rdf:ID="_2"><c:Pin.Line rdf:resource="#_1"/></c:Pin><c:Strange rdf:ID="_3"/>"##;
        let before = dataset(&registry, LINE);
        let file = InstanceId::from_index(0);
        let check = |from: &str, to: &str| {
            assert!(LINE.contains(from), "{from}");
            let found = compare(
                &before,
                file,
                &dataset(&registry, &LINE.replacen(from, to, 1)),
            );
            let one = |d: Difference| format!("{} -{:?} +{:?}", d.object, d.lost, d.added);
            found.differences.into_iter().map(one).collect::<Vec<_>>()
        };
        assert!(check("", "").is_empty());
        // the order does not count
        assert!(
            check(
                "<c:Line.r>1.5</c:Line.r><c:Thing.name>a</c:Thing.name>",
                "<c:Thing.name>a</c:Thing.name><c:Line.r>1.5</c:Line.r>"
            )
            .is_empty()
        );
        let same = check(">1.5<", ">1.50001<");
        assert_eq!(same, [r#"Line _1 -["Line.r: 1.5"] +["Line.r: 1.50001"]"#]);
        assert_eq!(
            check("<c:Thing.name>a</c:Thing.name>", ""),
            [r#"Line _1 -["Thing.name: a"] +[]"#]
        );
        for (from, to) in [
            (">b<", ">c<"),
            ("x:odd rdf:resource=\"#_1\"", "x:odd rdf:resource=\"#_2\""),
            (
                "c:Pin.Line rdf:resource=\"#_1\"",
                "c:Pin.Line rdf:resource=\"#_4\"",
            ),
            ("<c:Strange rdf:ID=\"_3\"/>", ""),
            (
                "<c:Strange rdf:ID=\"_3\"/>",
                "<c:Strange rdf:ID=\"_3\"/><c:Pin rdf:ID=\"_5\"/>",
            ),
        ] {
            let found = check(from, to);
            assert_eq!(found.len(), 1, "{from} {to}: {found:?}");
        }
        // another class is another object
        assert_eq!(check("c:Strange", "c:Odd").len(), 2);
        assert_eq!(
            compare(&before, file, &before).statements,
            2 + 3 + 1 + 3 + 2
        );
    }
}
