// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Any bytes must give shapes or problems, and these a report, never a panic or endless recursion.
//! Seeds: small shape files.
//! Run: `RUSTC_BOOTSTRAP=1 cargo fuzz run shacl fuzz/corpus/shacl`
#![no_main]
use cimhare_io::{Input, ReadOptions, read};
use cimhare_meta::{Registry, Source};
use cimhare_shacl::{Scope, Shapes, ValidateOptions, validate};
use cimhare_store::Dataset;
use libfuzzer_sys::fuzz_target;
use std::sync::{Arc, LazyLock};

static DATASET: LazyLock<Dataset> = LazyLock::new(|| {
    let mut r = Registry::new();
    let data = include_bytes!("../../tests/data/rdfs/new-eq.rdf").to_vec();
    let name = "eq".into();
    r.load("test", &[Source::Bytes { name, data }]).unwrap();
    let data = include_bytes!("../../tests/data/cimxml/forms.xml").to_vec();
    let name = "forms.xml".into();
    let input = [Input::Bytes { name, data }];
    read(&r, &input, &ReadOptions::default()).unwrap().dataset
});

fuzz_target!(|data: &[u8]| {
    let input = [Input::Bytes {
        name: "s.ttl".into(),
        data: data.to_vec(),
    }];
    let Ok(shapes) = Shapes::load(&input) else {
        return;
    };
    let options = ValidateOptions {
        scope: Some(Scope::Together),
        threads: 1,
        ..ValidateOptions::default()
    };
    let report = validate(&DATASET, &Arc::new(shapes), &options);
    for r in report.results() {
        let _ = (r.object(&DATASET), r.message(), r.expected(), r.property());
    }
});
