// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Any bytes must load or give an error. Whatever loads must be consistent.
//! Run: `RUSTC_BOOTSTRAP=1 cargo fuzz run rdfs fuzz/corpus/rdfs tests/data/rdfs -- -max_total_time=60`
#![no_main]
use cimhare_meta::{Registry, Source};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let source = Source::Bytes {
        name: "fuzz".into(),
        data: data.to_vec(),
    };
    let Ok((set, _)) = Registry::new().load("fuzz", &[source]) else {
        return;
    };
    set.write_json(&mut std::io::sink()).unwrap();
    for c in set.classes() {
        assert!(c.is_a(c.id()));
        assert!(c.superclasses().all(|s| c.is_a(s.id()) || s.id() == c.id()));
        assert_eq!(set.class_by_iri(c.iri()).map(|x| x.id()), Some(c.id()));
    }
    for e in set.ends() {
        assert_eq!(e.opposite().opposite().id(), e.id());
        assert_ne!(e.is_exchanged(), e.opposite().is_exchanged());
        assert_eq!(e.declaring_class().id(), e.opposite().target_class().id());
    }
});
