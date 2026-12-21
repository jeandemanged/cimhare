// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Any bytes must load or give an error, strict mode must accept exactly what gives no warning, and
//! what was read must survive writing and reading again.
//! Run: `RUSTC_BOOTSTRAP=1 cargo fuzz run cimxml fuzz/corpus/cimxml tests/data/cimxml -- -dict=fuzz/cimxml.dict`
#![no_main]
use cimhare_io::{
    Input, Mode, ReadError, ReadOptions, Style, WriteError, WriteOptions, peek, read,
    write_instance,
};
use cimhare_meta::{Registry, Source};
use cimhare_store::{Dataset, InstanceId};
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
    let name = if data.starts_with(b"PK") {
        "f.zip"
    } else {
        "f.xml"
    };
    let input = [Input::Bytes {
        name: name.into(),
        data: data.to_vec(),
    }];
    let options = ReadOptions {
        profile_set: Some("test".into()),
        threads: 1,
        ..Default::default()
    };
    let tolerant = read(&REGISTRY, &input, &options);
    let strict = read(
        &REGISTRY,
        &input,
        &ReadOptions {
            mode: Mode::Strict,
            ..options.clone()
        },
    );
    let Ok(l) = tolerant else {
        assert!(strict.is_err());
        return;
    };
    match strict {
        Ok(_) => assert!(l.warnings.is_empty()),
        Err(ReadError::Strict(w)) => assert_eq!(w.message, l.warnings[0].message),
        Err(e) => panic!("{e}"),
    }
    peek(&input, &mut |_, _| {}).unwrap();
    for o in l.dataset.objects() {
        assert_eq!(l.dataset.object(&o.iri()).map(|x| x.id()), Some(o.id()));
        for f in o.fragments() {
            f.attributes().for_each(drop);
            f.undeclared().for_each(drop);
            for (e, t) in f.references() {
                assert!(
                    l.dataset
                        .object_by_id(t)
                        .targets(e.opposite())
                        .any(|s| s.id() == o.id())
                );
            }
        }
    }
    for i in l.dataset.instances() {
        let (Some(plain), Some(canonical)) = (
            write(&l.dataset, i.id(), Style::Source),
            write(&l.dataset, i.id(), Style::Canonical),
        ) else {
            continue;
        };
        for data in [&plain, &canonical] {
            let input = [Input::Bytes {
                name: "again.xml".into(),
                data: data.clone(),
            }];
            let again = read(&REGISTRY, &input, &options).unwrap().dataset;
            let j = again.instances().next().unwrap().id();
            let text = |d: &[u8]| String::from_utf8_lossy(d).into_owned();
            let c = write(&again, j, Style::Canonical).unwrap();
            assert!(
                c == canonical,
                "{}\n--- then\n{}",
                text(&canonical),
                text(&c)
            );
            let p = write(&again, j, Style::Source).unwrap();
            assert!(
                *data == canonical || p == plain,
                "{}\n--- then\n{}",
                text(&plain),
                text(&p)
            );
        }
    }
});

/// `None` for the few characters that the reader lets through and XML does not have.
fn write(ds: &Dataset, i: InstanceId, style: Style) -> Option<Vec<u8>> {
    let mut out = vec![];
    match write_instance(
        ds,
        i,
        &mut out,
        &WriteOptions {
            style,
            ..Default::default()
        },
    ) {
        Ok(()) => Some(out),
        Err(WriteError::NotRepresentable { message, .. }) if message.contains("no character") => {
            None
        }
        Err(e) => panic!("{e}"),
    }
}
