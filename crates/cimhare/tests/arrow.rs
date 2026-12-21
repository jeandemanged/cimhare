// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The Arrow export on MicroGrid BE (CGMES 3.0).
#![cfg(feature = "arrow")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use arrow_array::Array;
use arrow_array::cast::AsArray;
use arrow_array::types::Int32Type;
use arrow_schema::DataType;
use cimhare::arrow::{class_table, default_columns, table, write_dir};
use cimhare::columns::{self, Values};
use cimhare::io::{Input, ReadOptions, read};
use cimhare::meta::*;
use cimhare::names;
use cimhare::store::*;
use std::path::PathBuf;

fn micro_grid() -> Option<Dataset> {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let be = root.join("conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/MicroGrid/MicroGid-BaseCase/MicroGrid-BE-MAS");
    if !be.exists() {
        eprintln!("SKIPPED: no test data, run ENTSOE/fetch");
        return None;
    }
    let mut registry = Registry::new();
    let rdfs = root.join("profiles/cgmes-3.0/CGMES/RDFS");
    registry.load("set", &[Source::dir(rdfs)]).unwrap();
    let files: Vec<_> = std::fs::read_dir(&be)
        .unwrap()
        .map(|e| Input::Path(e.unwrap().path()))
        .collect();
    let options = ReadOptions {
        profile_set: Some("set".into()),
        ..ReadOptions::default()
    };
    Some(read(&registry, &files, &options).unwrap().dataset)
}

#[test]
fn tables_agree_with_columns() {
    let Some(ds) = micro_grid() else { return };
    let set = ds.profile_set();
    let line = names::class(set, "ACLineSegment").unwrap().id();
    let columns = default_columns(set, line);
    let names: Vec<&str> = columns.iter().map(|c| c.0.as_str()).collect();
    for n in [
        "name",
        "mRID",
        "r",
        "x",
        "BaseVoltage",
        "EquipmentContainer",
    ] {
        assert!(names.contains(&n), "{n} in {names:?}");
    }
    let t = class_table(&ds, line).unwrap();
    let objects: Vec<ObjectId> = ds
        .objects()
        .filter(|o| o.class().is_some_and(|c| c.id() == line))
        .map(|o| o.id())
        .collect();
    assert!(objects.len() > 5);
    assert_eq!(t.num_rows(), objects.len());
    assert_eq!(t.schema().field(0).name(), "iri");
    let iris = t.column(0).as_string::<i32>();
    for (i, o) in objects.iter().enumerate() {
        assert_eq!(iris.value(i), ds.object_by_id(*o).iri());
    }
    let classes = t.column(1).as_dictionary::<Int32Type>();
    assert_eq!(
        classes.values().as_string::<i32>().value(0),
        "ACLineSegment"
    );
    let paths: Vec<&str> = columns.iter().map(|c| c.1.as_str()).collect();
    let read = columns::read(&ds, Some(line), &objects, &paths).unwrap();
    for (k, c) in read.iter().enumerate() {
        let a = t.column(k + 2);
        for row in 0..objects.len() {
            assert_eq!(
                a.is_valid(row),
                c.is_valid(row),
                "{} row {row}",
                columns[k].0
            );
        }
        match (&c.values, a.data_type()) {
            (Values::Float(v), DataType::Float64) => {
                let a = a.as_primitive::<arrow_array::types::Float64Type>();
                for (row, x) in v.iter().enumerate().filter(|(r, _)| c.is_valid(*r)) {
                    assert_eq!(a.value(row), *x);
                }
            }
            (Values::Text { .. }, DataType::LargeUtf8) => {}
            (Values::Integer(_), DataType::Int64) | (Values::Boolean(_), DataType::Boolean) => {}
            (Values::Object(v), DataType::Dictionary(..)) => {
                let a = a.as_dictionary::<Int32Type>();
                let values = a.values().as_string::<i32>();
                for (row, o) in v.iter().enumerate().filter(|(r, _)| c.is_valid(*r)) {
                    let key = a.keys().value(row) as usize;
                    assert_eq!(values.value(key), ds.object_by_id(o.unwrap()).iri());
                }
            }
            (Values::Literal(_), DataType::Dictionary(..)) => {}
            (v, t) => panic!("{}: {v:?} as {t}", columns[k].0),
        }
    }
    // a path through an association, and an error for one that does not exist
    let named = [(
        "voltage".to_owned(),
        "BaseVoltage/nominalVoltage".to_owned(),
    )];
    let t = table(&ds, Some(line), &objects, &named).unwrap();
    assert_eq!(t.schema().field(2).data_type(), &DataType::Float64);
    // the base voltages are in the boundary set, not loaded
    assert_eq!(t.column(2).null_count(), objects.len());
    let wrong = [("x".to_owned(), "nothing".to_owned())];
    assert!(table(&ds, Some(line), &objects, &wrong).is_err());
}

#[test]
fn files_per_class() {
    let Some(ds) = micro_grid() else { return };
    let dir = std::env::temp_dir().join(format!("cimhare-arrow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let files = write_dir(&ds, &dir).unwrap();
    let mut rows = 0;
    for f in &files {
        let reader =
            arrow_ipc::reader::FileReader::try_new(std::fs::File::open(f).unwrap(), None).unwrap();
        for b in reader {
            rows += b.unwrap().num_rows();
        }
    }
    let with_class = ds.objects().filter(|o| o.class().is_some()).count();
    assert_eq!(rows, with_class);
    assert!(files.iter().any(|f| f.ends_with("ACLineSegment.arrow")));
    // never overwritten
    assert!(write_dir(&ds, &dir).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
