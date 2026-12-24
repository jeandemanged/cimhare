// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! A dataset without a file is the dataset that was read without it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use cimhare_io::*;
use cimhare_meta::{Registry, Source};
use cimhare_store::{Dataset, Object};
use common::*;
use std::path::{Path, PathBuf};

const MODEL: &str = "conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/\
    MicroGrid/MicroGid-BaseCase";

/// All that can be read, by file and object, without ids.
fn picture(ds: &Dataset) -> Vec<String> {
    fn iris<'a>(o: impl Iterator<Item = Object<'a>>) -> Vec<String> {
        let mut all: Vec<_> = o.map(|o| o.iri()).collect();
        all.sort();
        all
    }
    let mut out = vec![];
    for (i, t) in ds.instances().zip(loaded(ds)) {
        out.push(format!("{:?} {t:?}", i.info()));
    }
    out.push(format!("objects {:?}", iris(ds.objects())));
    out.push(format!("undefined {:?}", iris(ds.undefined())));
    out.push(format!("unresolved {:?}", iris(ds.unresolved())));
    let mut referrers: Vec<_> = ds
        .objects()
        .chain(ds.unresolved())
        .map(|o| {
            let mut by: Vec<_> = o.referrers().map(|(e, o)| (e, o.iri())).collect();
            by.sort();
            format!("{} {:?} {by:?}", o.iri(), o.class().map(|c| c.iri()))
        })
        .collect();
    referrers.sort();
    out.extend(referrers);
    out
}
fn same(what: &str, a: &[String], b: &[String]) {
    for (a, b) in a.iter().zip(b) {
        if a != b {
            let at = a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count();
            let near = |s: &str| {
                let part = s.as_bytes();
                let part = &part[at.saturating_sub(150)..(at + 150).min(part.len())];
                String::from_utf8_lossy(part).into_owned()
            };
            panic!("{what}:\n{}\n{}", near(a), near(b));
        }
    }
    assert_eq!(a.len(), b.len(), "{what}");
}
fn files() -> Option<Vec<PathBuf>> {
    let mut out = vec![];
    for d in ["MicroGrid-BE-MAS", "MicroGrid-BD-MAS"] {
        let dir = std::fs::read_dir(root().join(MODEL).join(d)).ok()?;
        let mut all: Vec<_> = dir.map(|f| f.unwrap().path()).collect();
        all.retain(|p| p.extension().is_some_and(|e| e == "xml"));
        all.sort();
        out.extend(all);
    }
    Some(out)
}
fn registry() -> Registry {
    let mut r = Registry::new();
    let dir = root().join("profiles/cgmes-3.0/CGMES/RDFS");
    r.load("3.0", &[Source::dir(dir)]).unwrap();
    r
}
fn load(r: &Registry, files: &[&PathBuf]) -> Dataset {
    let inputs: Vec<_> = files.iter().map(|f| Input::Path(f.to_path_buf())).collect();
    read(r, &inputs, &ReadOptions::default()).unwrap().dataset
}
fn more(ds: Dataset, file: &Path) -> Dataset {
    let done = read_more(ds, &[Input::Path(file.into())], &ReadOptions::default());
    done.unwrap().dataset
}

#[test]
fn each_file() {
    let Some(files) = files() else {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return;
    };
    let r = registry();
    let all: Vec<_> = files.iter().collect();
    let one = |at: usize| {
        let name = files[at].display().to_string();
        let mut others = all.clone();
        others.remove(at);
        let want = picture(&load(&r, &others));

        // with a commit, and without
        for recorded in [true, false] {
            let mut ds = load(&r, &all);
            let before = picture(&ds);
            if recorded {
                ds.checkpoint(None);
            }
            let id = ds.instances().nth(at).unwrap().id();
            let mut t = ds.edit();
            t.remove_instance(id).unwrap();
            t.commit().unwrap();
            same(&name, &want, &picture(&ds));
            if recorded {
                ds.undo().unwrap().unwrap();
                same(&name, &before, &picture(&ds));
                ds.redo().unwrap().unwrap();
                same(&name, &want, &picture(&ds));
            }

            #[cfg(feature = "arrow")]
            {
                let mut bytes = vec![];
                ds.write_binary(&mut bytes).unwrap();
                let set = std::sync::Arc::clone(ds.profile_set());
                same(
                    &name,
                    &want,
                    &picture(&Dataset::read_binary(set, &bytes).unwrap()),
                );
            }

            // writing it is an error; all the others are written
            let options = WriteOptions {
                instances: Some(vec![id]),
                ..WriteOptions::default()
            };
            let dir = std::env::temp_dir();
            let dir = dir.join(format!(
                "cimhare-remove-{}-{at}-{recorded}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            let refused = write_dir(&mut ds, dir.join("a"), &options);
            assert!(matches!(refused, Err(WriteError::Removed(n)) if n == name));
            let done = write_dir(&mut ds, dir.join("b"), &WriteOptions::default());
            assert_eq!(done.unwrap().files.len(), others.len());
            std::fs::remove_dir_all(&dir).unwrap();

            // read again, it comes last
            let ds = more(ds, &files[at]);
            let mut order = others.clone();
            order.push(&files[at]);
            same(&name, &picture(&load(&r, &order)), &picture(&ds));
        }
    };
    std::thread::scope(|s| {
        for at in 0..files.len() {
            let one = &one;
            s.spawn(move || one(at));
        }
    });
}

/// The files that a difference changes are found by id, whatever was removed before them.
#[test]
fn differences_after_a_removal() {
    let Some(files) = files() else {
        return;
    };
    let r = registry();
    let boundary = files
        .iter()
        .find(|f| f.to_string_lossy().contains("MicroGrid-BD-MAS"));
    let boundary = boundary.unwrap();
    let dir = root().join(MODEL).join("MicroGrid-BD-MAS-diff");
    let difference = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path());
    let difference: Vec<_> = difference
        .filter(|p| p.extension().is_some_and(|e| e == "xml"))
        .collect();
    let difference = [Input::Path(difference[0].clone())];
    let options = ReadOptions::default();
    let mut want = load(&r, &[boundary]);
    apply(&mut want, &difference, &options).unwrap();
    let want = picture(&want);

    let start = || {
        let mut ds = load(&r, &[&files[0], boundary]);
        let first = ds.instances().next().unwrap().id();
        let mut t = ds.edit();
        t.remove_instance(first).unwrap();
        t.commit().unwrap();
        ds
    };
    let mut ds = start();
    apply(&mut ds, &difference, &options).unwrap();
    same("apply", &want, &picture(&ds));
    // to a file read in the same call
    let mut ds = start();
    let second = ds.instances().next().unwrap().id();
    let mut t = ds.edit();
    t.remove_instance(second).unwrap();
    t.commit().unwrap();
    let inputs = [difference[0].clone(), Input::Path(boundary.clone())];
    let ds = read_more(ds, &inputs, &options).unwrap().dataset;
    same("read_more", &want, &picture(&ds));
}
