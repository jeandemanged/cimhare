// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Columns on published models, compared with reading object by object. Skipped if not fetched.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare::columns::{self, Values};
use cimhare::io::{Input, ReadOptions, read};
use cimhare::meta::*;
use cimhare::names;
use cimhare::store::*;
use std::path::PathBuf;

/// Every single-valued property of every class, as a column and object by object.
fn check(profiles: &str, model: &str) {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let model = root.join(model);
    if !model.exists() {
        eprintln!("SKIPPED: {} not found, run ENTSOE/fetch", model.display());
        return;
    }
    let mut registry = Registry::new();
    let (set, _) = registry
        .load("set", &[Source::dir(root.join("profiles").join(profiles))])
        .unwrap();
    let ds = read(&registry, &[Input::path(model)], &ReadOptions::default())
        .unwrap()
        .dataset;
    let (mut values, mut missing) = (0, 0);
    for class in set.classes().filter(|c| !c.is_compound()) {
        let objects: Vec<_> = ds.objects_of(class.id()).map(|o| o.id()).collect();
        if objects.is_empty() {
            continue;
        }
        for (property, iri) in names::properties(class) {
            let Ok(c) = columns::read(&ds, Some(class.id()), &objects, &[iri]) else {
                continue;
            };
            let c = &c[0];
            for (i, o) in objects.iter().enumerate() {
                let o = ds.object_by_id(*o);
                let plain = match property {
                    PropertyId::Attribute(a) => {
                        o.get(a).filter(|v| !matches!(v, Value::Invalid(_)))
                    }
                    PropertyId::End(e) => {
                        let Values::Object(v) = &c.values else {
                            panic!("{iri}")
                        };
                        assert_eq!(v[i], o.target(e).map(|t| t.id()), "{iri}");
                        missing += usize::from(v[i].is_none());
                        values += usize::from(v[i].is_some());
                        assert_eq!(c.is_valid(i), v[i].is_some());
                        continue;
                    }
                };
                assert_eq!(c.is_valid(i), plain.is_some(), "{iri} {}", o.iri());
                missing += usize::from(plain.is_none());
                values += usize::from(plain.is_some());
                match (&c.values, plain) {
                    (Values::Float(v), None) => assert!(v[i].is_nan()),
                    (Values::Text { offsets, .. }, None) => assert_eq!(offsets[i], offsets[i + 1]),
                    (_, None) => {}
                    (Values::Float(v), Some(Value::Float(x))) => {
                        assert!(v[i].to_bits() == x.to_bits())
                    }
                    (Values::Integer(v), Some(Value::Integer(x))) => assert_eq!(v[i], x),
                    (Values::Boolean(v), Some(Value::Boolean(x))) => assert_eq!(v[i], x),
                    (Values::Literal(v), Some(Value::Literal(x))) => assert_eq!(v[i], Some(x)),
                    (
                        Values::Text { offsets, bytes },
                        Some(Value::Text(t) | Value::LangText { text: t, .. }),
                    ) => assert_eq!(
                        &bytes[offsets[i] as usize..offsets[i + 1] as usize],
                        t.as_bytes()
                    ),
                    (v, x) => panic!("{iri}: {v:?} {x:?}"),
                }
            }
        }
    }
    println!("{values} values, {missing} missing");
    assert!(values > 1000);
}

#[test]
fn micro_grid_2_4_15() {
    check(
        "cgmes-2.4.15/CGMES/Original/RDFS",
        "conformity/2.4.15/casv2/MicroGrid/Type4_T4/CGMES_v2.4.15_MicroGridTestConfiguration_T4_Assembled_NB_Complete_v2.zip",
    );
}
#[test]
#[ignore = "large"]
fn real_grid_2_4_15() {
    check(
        "cgmes-2.4.15/CGMES/Original/RDFS",
        "conformity/2.4.15/casv2/RealGrid/CGMES_v2.4.15_RealGridTestConfiguration_v2.zip",
    );
}
