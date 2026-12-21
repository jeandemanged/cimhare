// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Any bytes must give a dataset or an error, never a panic, and a dataset that was read must be
//! usable: every object found again by its IRI, every reference seen from both ends, every instance
//! written, and the binary file written again read back the same.
//! Seeds: files of `tests/data/cimxml` read with the profiles of `tests/data/rdfs/new-eq.rdf` and
//! saved as `fuzz/corpus/binary/<name>.chb`, for example with the Python `Dataset.write`.
//! Run: `RUSTC_BOOTSTRAP=1 cargo fuzz run binary fuzz/corpus/binary`
#![no_main]
use cimhare_io::{Input, ReadOptions, Style, WriteError, WriteOptions, read, write_instance};
use cimhare_meta::{Registry, Source};
use libfuzzer_sys::fuzz_target;
use std::sync::LazyLock;

static REGISTRY: LazyLock<Registry> = LazyLock::new(|| {
    let mut r = Registry::new();
    let data = include_bytes!("../../tests/data/rdfs/new-eq.rdf").to_vec();
    r.load(
        "test",
        &[Source::Bytes {
            name: "eq".into(),
            data,
        }],
    )
    .unwrap();
    r
});

fuzz_target!(|data: &[u8]| {
    let input = [Input::Bytes {
        name: "f.chb".into(),
        data: data.to_vec(),
    }];
    let options = ReadOptions {
        threads: 1,
        ..Default::default()
    };
    let Ok(l) = read(&REGISTRY, &input, &options) else {
        return;
    };
    let ds = &l.dataset;
    for o in ds.objects() {
        assert_eq!(ds.object(&o.iri()).map(|x| x.id()), Some(o.id()));
        for f in o.fragments() {
            f.attributes().for_each(drop);
            f.undeclared().for_each(drop);
            for (e, t) in f.references() {
                assert!(
                    ds.object_by_id(t)
                        .targets(e.opposite())
                        .any(|s| s.id() == o.id())
                );
            }
        }
    }
    for i in ds.instances() {
        for style in [Style::Source, Style::Canonical] {
            let mut out = vec![];
            match write_instance(
                ds,
                i.id(),
                &mut out,
                &WriteOptions {
                    style,
                    ..Default::default()
                },
            ) {
                Ok(()) | Err(WriteError::NotRepresentable { .. }) => {}
                Err(e) => panic!("{e}"),
            }
        }
    }
    let mut first = vec![];
    ds.write_binary(&mut first).unwrap();
    let input = [Input::Bytes {
        name: "again.chb".into(),
        data: first.clone(),
    }];
    let again = read(&REGISTRY, &input, &options).unwrap().dataset;
    let mut second = vec![];
    again.write_binary(&mut second).unwrap();
    assert!(
        first == second,
        "the binary file changes when read and written again"
    );
});
