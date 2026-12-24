// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Applies every published difference model, and compares the result with one computed on the triples of a
//! plain RDF parser. Skipped without test data.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use cimhare_io::*;
use cimhare_meta::{ProfileSet, Registry, Source};
use cimhare_store::Dataset;
use common::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
/// Statements missing, objects unknown, and whether no published file is the result.
type Score = (usize, usize, bool);
/// A model, what a difference makes of it, and the published file that is the same.
type Best<'f> = (Score, Vec<&'f File>, Set, Option<&'f File>);
type Set = BTreeSet<(String, String, String)>;
struct File {
    name: String,
    data: Vec<u8>,
    id: String,
    difference: bool,
    statements: OnceLock<Set>,
}
impl File {
    fn statements(&self, p: &ProfileSet) -> &Set {
        self.statements
            .get_or_init(|| plain(expected(p, &self.data)))
    }
}

fn collect(dir: &Path, out: &mut Vec<File>) {
    let Ok(d) = std::fs::read_dir(dir) else {
        return;
    };
    let mut all: Vec<_> = d.map(|e| e.unwrap().path()).collect();
    all.sort();
    for p in all {
        // Windows has another separator
        let name = p.to_string_lossy().replace('\\', "/");
        match p.is_dir() {
            true => collect(&p, out),
            false if wanted(&name) => unpack(name, std::fs::read(&p).unwrap(), out),
            false => {}
        }
    }
}
fn wanted(name: &str) -> bool {
    let n = name.to_lowercase();
    (n.ends_with(".xml") || n.ends_with(".zip")) && !n.contains("realgrid") && !n.contains("/._")
}
fn unpack(name: String, data: Vec<u8>, out: &mut Vec<File>) {
    if name.to_lowercase().ends_with(".zip") {
        let mut z = zip::ZipArchive::new(Cursor::new(data)).unwrap();
        for i in 0..z.len() {
            let mut e = z.by_index(i).unwrap();
            let inner = format!("{name}!{}", e.name());
            if e.is_file() && wanted(&inner) {
                let mut v = vec![];
                e.read_to_end(&mut v).unwrap();
                drop(e);
                unpack(inner, v, out);
            }
        }
        return;
    }
    let text = String::from_utf8_lossy(&data);
    let difference = text.contains(":DifferenceModel ");
    let tag = [":FullModel ", ":DifferenceModel "][usize::from(difference)];
    let Some(at) = text.find(tag) else { return };
    let id = key(quoted(&text[at..], "about="));
    out.push(File {
        name,
        id,
        difference,
        data,
        statements: OnceLock::new(),
    });
}
/// The first value in quotes after `what`.
fn quoted<'t>(text: &'t str, what: &str) -> &'t str {
    let t = &text[text.find(what).unwrap() + what.len()..];
    let quote = t.chars().next().unwrap();
    t[1..].split(quote).next().unwrap()
}
fn key(id: &str) -> String {
    let id = id.trim_start_matches("urn:uuid:").trim_start_matches('#');
    id.trim_start_matches('_').to_owned()
}
fn supersedes(f: &File) -> Vec<String> {
    let text = String::from_utf8_lossy(&f.data);
    let all = text.split("Model.Supersedes ").skip(1);
    let all = all.filter(|t| t.trim_start().starts_with("rdf:resource"));
    all.map(|t| key(quoted(t, "resource="))).collect()
}

/// A part of a difference as a file of its own, with the namespaces of the whole.
fn part(f: &File, name: &str) -> Vec<u8> {
    let text = String::from_utf8_lossy(&f.data);
    let root = &text[text.find("<rdf:RDF").unwrap()..];
    let root = &root[..=root.find('>').unwrap()];
    let inner = text
        .find(&format!(":{name}"))
        .map(|at| {
            let t = &text[at..];
            let start = t.find('>').unwrap();
            match t[..start].ends_with('/') {
                true => "",
                false => &t[start + 1..t.find(&format!(":{name}>")).unwrap()],
            }
        })
        .unwrap_or("");
    // up to the `</dm` of the end tag
    let inner = inner.rfind("</").map_or("", |e| &inner[..e]);
    format!("{root}{inner}</rdf:RDF>").into_bytes()
}
/// Statements without those of headers.
fn plain(t: Triples) -> Set {
    let header = |x: &(String, String, String)| {
        x.1.contains("ModelDescription") || x.2.contains("ModelDescription")
    };
    t.into_keys().filter(|x| !header(x)).collect()
}
fn statements(ds: &Dataset) -> Set {
    loaded(ds).into_iter().flat_map(plain).collect()
}
fn input(f: &File) -> Input {
    Input::Bytes {
        name: f.name.clone(),
        data: f.data.clone(),
    }
}
/// Everything in a dataset, in an order that does not depend on the history.
fn picture(ds: &Dataset) -> Vec<(String, Option<String>, Triples)> {
    let all = ds.instances().zip(loaded(ds));
    all.map(|(i, t)| (i.info().name.clone(), i.info().model.clone(), t))
        .collect()
}

#[test]
fn conformity() {
    let profiles = root().join("profiles");
    let mut r = Registry::new();
    for (n, d) in [
        ("2.4.15", "cgmes-2.4.15/CGMES/Original/RDFS"),
        ("3.0", "cgmes-3.0/CGMES/RDFS"),
    ] {
        if !profiles.join(d).is_dir() {
            eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
            return;
        }
        r.load(n, &[Source::dir(profiles.join(d))]).unwrap();
    }
    let mut files = vec![];
    collect(&root().join("conformity"), &mut files);
    let mut seen = BTreeSet::new();
    files.retain(|f| seen.insert(f.data.clone()));
    let mut by_id: BTreeMap<&str, Vec<&File>> = BTreeMap::new();
    for f in files.iter().filter(|f| !f.difference) {
        by_id.entry(&f.id).or_default().push(f);
    }
    let [count, fit, published, equal, empty, next] = [const { AtomicUsize::new(0) }; 6];
    let differences: Vec<_> = files.iter().filter(|f| f.difference).collect();
    let one = |d: &File| {
        let number = count.fetch_add(1, Ordering::Relaxed);
        // files share ids by mistake: take those that fit best
        let mut combinations: Vec<Vec<&File>> = vec![vec![]];
        for id in supersedes(d) {
            let Some(all) = by_id.get(id.as_str()) else {
                continue;
            };
            let mut next = vec![];
            for c in &combinations {
                next.extend(all.iter().map(|f| [&c[..], &[*f]].concat()));
            }
            combinations = next;
        }
        combinations.retain(|c| !c.is_empty());
        let mut best: Option<Best<'_>> = None;
        let mut sides = None;
        for c in combinations {
            let inputs: Vec<_> = c.iter().map(|f| input(f)).collect();
            let set = read(&r, &inputs, &ReadOptions::default()).unwrap();
            let p = set.dataset.profile_set();
            let of = |name| plain(expected(p, &part(d, name)));
            let (reverse, forward) =
                sides.get_or_insert_with(|| (of("reverseDifferences"), of("forwardDifferences")));
            let base: Set = c.iter().flat_map(|f| f.statements(p).clone()).collect();
            let missing = reverse.difference(&base).count();
            let after = base.difference(reverse).chain(forward.iter());
            let after: Set = after.cloned().collect();
            let same = |f: &&File| *f.statements(p) == after;
            let mut versions = files.iter().filter(|f| !f.difference && is_3(f) == is_3(d));
            let same = versions.find(|f| profile(&f.name) == profile(&c[0].name) && same(f));
            let result = same.filter(|_| c.len() == 1);
            let typed = |s: &Set| -> BTreeSet<String> {
                let types = s.iter().filter(|x| x.1 == RDF_TYPE);
                types.map(|x| x.0.clone()).collect()
            };
            let known = &typed(&base) | &typed(forward);
            let subject = |x: &(String, String, String)| x.0.split(' ').next().unwrap().to_owned();
            let unknown = forward.iter().filter(|x| !known.contains(&subject(x)));
            let score = (missing, unknown.count(), result.is_none());
            if best.as_ref().is_none_or(|b| score < b.0) {
                best = Some((score, c, after, result));
            }
        }
        let ((missing, _, not_published), base, want, result) = best.expect(&d.name);
        let (reverse, _) = sides.unwrap();
        assert!(!reverse.is_empty() || missing == 0);
        published.fetch_add(usize::from(!not_published), Ordering::Relaxed);

        let inputs: Vec<_> = base.iter().map(|f| input(f)).collect();
        let mut options = ReadOptions::default();
        options.difference.to = base.iter().map(|f| f.name.clone()).collect();
        let mut ds = read(&r, &inputs, &options).unwrap().dataset;
        let before = picture(&ds);
        let mark = ds.checkpoint(None);
        let refused = apply(&mut ds, &[input(d)], &options);
        if missing > 0 {
            let Err(ReadError::Conflicts { conflicts, .. }) = refused else {
                panic!("{}: {refused:?}", d.name);
            };
            let n = conflicts.iter().filter(|c| c.kind == MisfitKind::Missing);
            assert!(n.count() > 0, "{}", d.name);
            assert_eq!(picture(&ds), before, "{}", d.name);
            options.difference.on_conflict = OnConflict::Ignore;
            let done = apply(&mut ds, &[input(d)], &options).unwrap();
            assert_eq!(done.conflicts.len(), conflicts.len());
            // only what else the base says about objects that go
            let got = statements(&ds);
            assert_eq!(got.difference(&want).next(), None, "{}", d.name);
            for lost in want.difference(&got) {
                let gone = |x: &&(String, String, String)| x.0 == lost.0 && x.1 == RDF_TYPE;
                assert!(!want.iter().any(|x| gone(&x)), "{}: {lost:?}", d.name);
            }
        } else {
            let done = refused.unwrap_or_else(|e| panic!("{}: {e}", d.name));
            assert_eq!(done.conflicts, [], "{}", d.name);
            assert_eq!(done.instances.len(), base.len());
            fit.fetch_add(1, Ordering::Relaxed);
            let got = statements(&ds);
            let (more, less): (Vec<_>, Vec<_>) = (
                got.difference(&want).collect(),
                want.difference(&got).collect(),
            );
            assert!(
                more.is_empty() && less.is_empty(),
                "{}: more {:?}\nless {:?}",
                d.name,
                &more[..more.len().min(5)],
                &less[..less.len().min(5)]
            );
        }
        if base.len() == 1 {
            let model = ds.instances().next().unwrap().info().model.clone();
            assert_eq!(key(&model.unwrap()), d.id);
        }
        let after = picture(&ds);
        ds.undo().unwrap().unwrap();
        assert_eq!(picture(&ds), before, "{}", d.name);
        ds.redo().unwrap().unwrap();
        assert_eq!(picture(&ds), after, "{}", d.name);
        assert_eq!(ds.history(mark).unwrap().count(), 1);

        // written again, both ways, it does the same to the base
        let ours = temp(&format!("difference-{number}"));
        let fresh = || read(&r, &inputs, &ReadOptions::default()).unwrap().dataset;
        let exact = WriteOptions {
            check: Check::Off,
            instances: Some(ds.instances().map(|i| i.id()).collect()),
            ..WriteOptions::default()
        };
        let old = fresh();
        let strict = ReadOptions::default();
        for (way, from) in [
            ("since", Base::Since(mark)),
            ("between", Base::Dataset(&old)),
        ] {
            let dir = ours.join(way);
            let report = write_differences(&mut ds, from, &dir, &exact);
            let report = report.unwrap_or_else(|e| panic!("{}: {way}: {e}", d.name));
            let written = report.files.iter().map(|f| Input::Path(dir.join(&f.name)));
            let written: Vec<_> = written.collect();
            let mut again = fresh();
            if !written.is_empty() {
                apply(&mut again, &written, &strict)
                    .unwrap_or_else(|e| panic!("{}: {way}: {e}", d.name));
            }
            assert!(statements(&again) == statements(&ds), "{}: {way}", d.name);
            if report.files.is_empty() {
                // four only take out what they put in again
                empty.fetch_add(1, Ordering::Relaxed);
            } else if way == "since" && base.len() == 1 && missing == 0 {
                // nothing had to be renewed: it is the published difference
                assert_eq!(key(report.files[0].id.as_ref().unwrap()), d.id);
                let own = std::fs::read(dir.join(&report.files[0].name)).unwrap();
                let own = File {
                    data: own,
                    name: String::new(),
                    id: String::new(),
                    difference: true,
                    statements: OnceLock::new(),
                };
                let p = ds.profile_set();
                let of = |f: &File, n| plain(expected(p, &part(f, n)));
                let sides = ["reverseDifferences", "forwardDifferences"];
                let [(r1, r2), (f1, f2)] = sides.map(|n| (of(d, n), of(&own, n)));
                // but for what it takes out and puts in again
                let both: Set = r1.intersection(&f1).cloned().collect();
                let less = |s: Set| -> Set { s.difference(&both).cloned().collect() };
                let (r1, f1) = (less(r1), less(f1));
                if (&r1, &f1) == (&r2, &f2) {
                    equal.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        // from one published file to the other, without the published difference
        if let Some(result) = result {
            let mut new = read(&r, &[input(result)], &strict).unwrap().dataset;
            let id = new.instances().next().unwrap().id();
            let one = WriteOptions {
                instances: Some(vec![id]),
                ..exact
            };
            let dir = ours.join("files");
            let report = write_differences(&mut new, Base::Dataset(&old), &dir, &one).unwrap();
            let mut again = fresh();
            for f in &report.files {
                apply(&mut again, &[Input::Path(dir.join(&f.name))], &strict).unwrap();
            }
            assert!(statements(&again) == *result.statements(new.profile_set()));
        }
        if ours.exists() {
            std::fs::remove_dir_all(&ours).unwrap();
        }

        // the same in one read
        let mut all = vec![input(d)];
        all.extend(base.iter().map(|f| input(f)));
        let l = read(&r, &all, &options).unwrap();
        assert_eq!(picture(&l.dataset), after, "{}", d.name);
    };
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) {
            s.spawn(|| {
                while let Some(d) = differences.get(next.fetch_add(1, Ordering::Relaxed)) {
                    one(d);
                }
            });
        }
    });
    let [count, fit, published] = [count, fit, published].map(AtomicUsize::into_inner);
    println!("{count} differences, {fit} fit, {published} give a published file");
    assert_eq!((count, fit, published), (56, 49, 22));
    // the other three change two files each
    assert_eq!((equal.into_inner(), empty.into_inner()), (42, 2 * 4));
}
/// Whether a file is of CGMES 3.0, not 2.4.15.
fn is_3(f: &File) -> bool {
    f.name.contains("conformity/3.0")
}
/// The profile of a file, by the letters in its name.
fn profile(name: &str) -> Option<&'static str> {
    let last = name.rsplit(['/', '!']).next().unwrap().to_uppercase();
    let all = ["EQ", "SSH", "TP", "SV", "GL", "DL", "DY", "OP", "SC"];
    all.into_iter().find(|p| last.contains(&format!("_{p}")))
}
