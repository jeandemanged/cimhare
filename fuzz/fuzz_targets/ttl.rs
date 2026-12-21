// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Turtle and TriG: any bytes must load or give an error, strict mode must accept exactly what gives no
//! warning, and what was read must survive writing and reading again, in both formats.
//! Run: `RUSTC_BOOTSTRAP=1 cargo fuzz run ttl fuzz/corpus/ttl tests/data/ttl`
#![no_main]
use cimhare_io::{
    Format, Input, Mode, ReadError, ReadOptions, Style, WriteError, WriteOptions, read,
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
    let input = [Input::Bytes {
        name: "f.trig".into(),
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
        for format in [Format::TriG, Format::Turtle] {
            let name = format!("again.{}", format.extensions()[0]);
            let (Some(canonical), Some(plain)) = (
                write(&l.dataset, i.id(), format, Style::Canonical),
                write(&l.dataset, i.id(), format, Style::Source),
            ) else {
                continue;
            };
            // Written once, a subject described in two blocks becomes one: compare from there.
            let again = |data: &[u8]| {
                let input = [Input::Bytes {
                    name: name.clone(),
                    data: data.to_vec(),
                }];
                let l = read(&REGISTRY, &input, &options)
                    .unwrap_or_else(|e| panic!("{e}\n{}", String::from_utf8_lossy(data)));
                let j = l.dataset.instances().next().unwrap().id();
                write(&l.dataset, j, format, Style::Canonical).unwrap()
            };
            let text = |d: &[u8]| String::from_utf8_lossy(d).into_owned();
            let second = again(&canonical);
            for data in [&plain, &canonical, &second] {
                let c = again(&again(data));
                assert!(c == second, "{}\n--- then\n{}", text(&second), text(&c));
            }
        }
    }
});

/// `None` for an IRI that the reader repaired into one Turtle cannot write.
fn write(ds: &Dataset, i: InstanceId, format: Format, style: Style) -> Option<Vec<u8>> {
    let mut out = vec![];
    let o = WriteOptions {
        format,
        style,
        ..Default::default()
    };
    match write_instance(ds, i, &mut out, &o) {
        Ok(()) => Some(out),
        Err(WriteError::NotRepresentable { .. }) => None,
        Err(e) => panic!("{e}"),
    }
}
