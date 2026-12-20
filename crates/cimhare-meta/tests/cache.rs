// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The cache of imported profiles.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_meta::*;
use std::fs;
use std::path::{Path, PathBuf};

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cache-{name}"));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    dir
}
fn load(sources: &[Source], cache: Option<&Path>) -> (String, Vec<Diagnostic>) {
    let mut r = Registry::new();
    let (set, d) = match cache {
        Some(dir) => r.load_cached("set", sources, dir).unwrap(),
        None => r.load("set", sources).unwrap(),
    };
    let mut json = vec![];
    set.write_json(&mut json).unwrap();
    // the lookups are not in the dump
    for c in set.classes() {
        assert_eq!(set.class_by_iri(c.iri()).unwrap().id(), c.id());
    }
    (String::from_utf8(json).unwrap(), d)
}
fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    v.sort();
    v
}
fn small(comment: &str) -> Vec<Source> {
    let data = format!(
        r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
            xmlns:rdfs="http://www.w3.org/2000/01/rdf-schema#" xml:base="http://x.org/a">
            <rdfs:Class rdf:about="#A"><rdfs:label>A</rdfs:label><rdfs:comment>{comment}</rdfs:comment>
              <rdfs:subClassOf rdf:resource="#Missing"/></rdfs:Class></rdf:RDF>"##
    );
    vec![Source::Bytes {
        name: "a.rdf".into(),
        data: data.into_bytes(),
    }]
}

#[test]
fn an_entry_gives_the_same_result_and_changes_with_the_files() {
    let dir = fresh_dir("same");
    let plain = load(&small("one"), None);
    assert!(!plain.1.is_empty(), "the fixture should have a diagnostic");
    assert_eq!(load(&small("one"), Some(&dir)), plain);
    assert_eq!(entries(&dir).len(), 1);
    assert_eq!(load(&small("one"), Some(&dir)), plain);
    assert_eq!(entries(&dir).len(), 1);
    assert_eq!(load(&small("two"), Some(&dir)), load(&small("two"), None));
    assert_eq!(entries(&dir).len(), 2);
}

#[test]
fn the_name_is_that_of_the_call() {
    let dir = fresh_dir("name");
    let mut r = Registry::new();
    r.load_cached("first", &small("x"), &dir).unwrap();
    let (set, _) = r.load_cached("second", &small("x"), &dir).unwrap();
    assert_eq!(set.name(), "second");
    assert!(r.get("first").is_some() && r.get("second").is_some());
}

#[test]
fn damaged_entries_are_replaced() {
    let dir = fresh_dir("damaged");
    let plain = load(&small("x"), Some(&dir));
    let entry = entries(&dir).remove(0);
    let good = fs::read(&entry).unwrap();
    let mut flipped = good.clone();
    flipped[good.len() / 2] ^= 1;
    for bad in [vec![], good[..good.len() - 1].to_vec(), flipped] {
        fs::write(&entry, bad).unwrap();
        assert_eq!(load(&small("x"), Some(&dir)), plain);
        assert_eq!(fs::read(&entry).unwrap(), good);
    }
    assert_eq!(entries(&dir).len(), 1, "no temporary file is left");
}

#[test]
fn a_directory_that_cannot_be_used_does_not_matter() {
    let file = fresh_dir("file");
    fs::write(&file, "in the way").unwrap();
    assert_eq!(load(&small("x"), Some(&file)), load(&small("x"), None));
    fs::remove_file(&file).unwrap();
}

#[test]
fn published_profiles() {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let dir = fresh_dir("published");
    for p in [
        "cgmes-2.4.15/CGMES/Original/RDFS",
        "cgmes-3.0/CGMES/RDFS",
        "ncp-2.5.0/NCP/RDFS",
    ] {
        let p = root.join("profiles").join(p);
        if !p.is_dir() {
            eprintln!("SKIPPED: {} not found, run ENTSOE/fetch", p.display());
            continue;
        }
        let sources = [Source::dir(p)];
        let plain = load(&sources, None);
        assert!(load(&sources, Some(&dir)) == plain, "first load");
        assert!(load(&sources, Some(&dir)) == plain, "second load");
        // a hit does not write the entry again
        let newest = || {
            entries(&dir)
                .iter()
                .map(|e| fs::metadata(e).unwrap().modified().unwrap())
                .max()
        };
        let before = newest();
        load(&sources, Some(&dir));
        assert_eq!(newest(), before, "the entry was not used");
    }
}
