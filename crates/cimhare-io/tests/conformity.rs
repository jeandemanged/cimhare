// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Reads and writes every published model and compares the triples with a plain RDF parser. Skipped without
//! test data.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use cimhare_io::*;
use cimhare_meta::{Registry, Source};
use cimhare_store::{Dataset, Instance, InstanceId};
use common::*;
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// Models: the files of one directory, or one zip.
fn models(dir: &Path, out: &mut Vec<Vec<PathBuf>>) {
    let Ok(d) = std::fs::read_dir(dir) else {
        return;
    };
    let mut all: Vec<_> = d.map(|e| e.unwrap().path()).collect();
    all.sort();
    let mut files = vec![];
    for p in all {
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        match ext.as_str() {
            _ if p.is_dir() => models(&p, out),
            "xml" => files.push(p),
            "zip" => out.push(vec![p]),
            _ => {}
        }
    }
    if !files.is_empty() {
        out.push(files);
    }
}
/// Content of the model files in an input, in order.
fn contents(name: &str, data: Vec<u8>, out: &mut Vec<Vec<u8>>) {
    if !name.to_lowercase().ends_with(".zip") {
        return out.push(data);
    }
    let mut z = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    for i in 0..z.len() {
        let mut e = z.by_index(i).unwrap();
        let n = e.name().to_lowercase();
        if e.is_file() && (n.ends_with(".xml") || n.ends_with(".zip")) && !n.contains("/._") {
            let mut v = vec![];
            e.read_to_end(&mut v).unwrap();
            drop(e);
            contents(&n, v, out);
        }
    }
}

fn is_difference(data: &[u8]) -> bool {
    let start = &data[..data.len().min(5000)];
    String::from_utf8_lossy(start).contains(":DifferenceModel")
}

/// Repairs `rdf:resource="#_a#_b"`, which the plain parser refuses: one element per reference.
fn split_joined(data: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(data) else {
        return data.into();
    };
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let parts = line
            .split_once("rdf:resource=\"#_")
            .and_then(|(a, r)| Some((a, r.split_once('"')?)));
        match parts {
            Some((before, (ids, after))) if ids.contains("#_") => {
                for id in ids.split("#_") {
                    out += &format!("{before}rdf:resource=\"#_{id}\"{after}");
                }
            }
            _ => out += line,
        }
    }
    out.into_bytes()
}

fn write(ds: &Dataset, i: InstanceId, style: Style) -> Vec<u8> {
    let mut out = vec![];
    let options = WriteOptions {
        style,
        ..WriteOptions::default()
    };
    write_instance(ds, i, &mut out, &options).unwrap();
    out
}
/// Writes an instance in both styles and checks the triples, and that writing what was written gives
/// the same bytes. Returns whether identifiers changed, which is an error unless one was `odd`.
fn round_trip(
    r: &Registry,
    ds: &Dataset,
    i: Instance<'_>,
    source: &[u8],
    want: &Triples,
    odd: bool,
) -> bool {
    let (set, name) = (ds.profile_set(), &i.info().name);
    let plain = write(ds, i.id(), Style::Source);
    let same = exact(set, source) == exact(set, &plain);
    assert!(same || odd, "{name}: other triples");
    let canonical = write(ds, i.id(), Style::Canonical);
    for data in [&plain, &canonical] {
        compare(name, want, &expected(set, data));
        let input = Input::Bytes {
            name: "x.xml".into(),
            data: data.clone(),
        };
        let options = ReadOptions {
            profile_set: Some(set.name().into()),
            ..ReadOptions::default()
        };
        let again = read(r, &[input], &options).unwrap().dataset;
        let j = again.instances().next().unwrap().id();
        assert!(
            write(&again, j, Style::Canonical) == canonical,
            "{name}: canonical differs"
        );
        assert!(
            *data == canonical || write(&again, j, Style::Source) == plain,
            "{name}: differs"
        );
    }
    // Turtle and TriG: the same triples, and read back, the same CIM/XML
    for format in [Format::Turtle, Format::TriG] {
        let mut out = vec![];
        let options = WriteOptions {
            format,
            ..WriteOptions::default()
        };
        write_instance(ds, i.id(), &mut out, &options).unwrap();
        compare(name, want, &expected_trig(set, &out));
        let input = Input::Bytes {
            name: format!(
                "x.{}",
                if format == Format::TriG {
                    "trig"
                } else {
                    "ttl"
                }
            ),
            data: out,
        };
        let options = ReadOptions {
            profile_set: Some(set.name().into()),
            ..ReadOptions::default()
        };
        let again = read(r, &[input], &options).unwrap().dataset;
        let j = again.instances().next().unwrap().id();
        assert!(
            write(&again, j, Style::Canonical) == canonical,
            "{name}: canonical differs after {format:?}"
        );
    }
    !same
}

/// Saves the dataset in the binary format, reads it back, and checks that every instance is written
/// the same, in both styles, with the same name and model.
#[cfg(feature = "arrow")]
fn binary_round_trip(r: &Registry, ds: &Dataset) {
    let mut data = vec![];
    ds.write_binary(&mut data).unwrap();
    let input = Input::Bytes {
        name: "saved.chb".into(),
        data,
    };
    let back = read(r, &[input], &ReadOptions::default()).unwrap().dataset;
    assert_eq!(back.profile_set().name(), ds.profile_set().name());
    assert_eq!(back.object_count(), ds.object_count());
    let pairs = ds.instances().zip(back.instances());
    assert_eq!(ds.instances().len(), back.instances().len());
    for (a, b) in pairs {
        let name = &a.info().name;
        assert_eq!(name, &b.info().name);
        assert_eq!(a.info().model, b.info().model);
        for style in [Style::Source, Style::Canonical] {
            assert!(
                write(ds, a.id(), style) == write(&back, b.id(), style),
                "{name}: differs after the binary format"
            );
        }
    }
}

fn run(real: bool) {
    let dirs = vec![root().join("conformity")];
    check(dirs, &|name| name.contains("realgrid") == real);
}
fn check(dirs: Vec<PathBuf>, keep: &dyn Fn(&str) -> bool) {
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
    let mut all = vec![];
    dirs.iter().for_each(|d| models(d, &mut all));
    all.retain(|m| keep(&m[0].to_string_lossy().to_lowercase()));
    let (mut files, mut triples, mut differences, mut changed) = (0, 0, 0, 0);
    let mut kinds: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for m in &all {
        // difference models have tests of their own
        let mut plain = vec![];
        for p in m {
            let mut data = vec![];
            contents(&p.to_string_lossy(), std::fs::read(p).unwrap(), &mut data);
            match data.iter().any(|d| is_difference(d)) {
                true => differences += 1,
                false => plain.push(Input::path(p)),
            }
        }
        if plain.is_empty() {
            continue;
        }
        let l = read(&r, &plain, &ReadOptions::default()).unwrap_or_else(|e| panic!("{e}"));
        let mut data = vec![];
        for i in &plain {
            if let Input::Path(p) = i {
                contents(&p.to_string_lossy(), std::fs::read(p).unwrap(), &mut data);
            }
        }
        #[cfg(feature = "arrow")]
        binary_round_trip(&r, &l.dataset);
        let got = loaded(&l.dataset);
        assert_eq!(got.len(), data.len());
        for ((d, t), i) in data.iter().zip(&got).zip(l.dataset.instances()) {
            let want = expected(l.dataset.profile_set(), &split_joined(d));
            compare(&i.info().name, &want, t);
            let odd = l.warnings.iter().any(|w| {
                w.location.source == i.info().name && w.kind == WarningKind::OddIdentifier
            });
            changed += usize::from(round_trip(&r, &l.dataset, i, &split_joined(d), &want, odd));
            files += 1;
            triples += want.values().sum::<usize>();
        }
        for w in &l.warnings {
            let e = kinds
                .entry(format!("{:?}", w.kind))
                .or_insert_with(|| (0, w.to_string()));
            e.0 += w.count;
        }
    }
    println!(
        "{files} files, {triples} triples, {differences} inputs with difference models, {changed} files with repaired identifiers; warnings {kinds:#?}"
    );
    assert!(files > 0);
}

#[test]
fn small_models() {
    run(false);
}
/// Slow: run with `cargo test --release -- --ignored`.
#[test]
#[ignore]
fn real_grid() {
    run(true);
}
/// Any other models: set `CIMHARE_MODELS` to a directory, and run with `-- --ignored`. Only names
/// and the triples that differ are printed, so the models' content stays out of the output.
#[test]
#[ignore]
fn own_models() {
    if let Some(dir) = std::env::var_os("CIMHARE_MODELS") {
        check(vec![PathBuf::from(dir)], &|_| true);
    }
}
