// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Arrow tables for analytics: one row per object, one column per property or path.
//!
//! The layout is for reading, not for reading back: values are merged across files, and the dataset
//! cannot be rebuilt from it (the binary format does that). Every table starts with two columns:
//!
//! | Column | Arrow type |
//! | --- | --- |
//! | `iri` | `Utf8`, the identifier as the dataset keeps it |
//! | `class` | `Dictionary(Int32, Utf8)`, the local name of the class, or null if unknown |
//!
//! and one column per path, typed by the profiles only, never by the data:
//!
//! | Values | Arrow type |
//! | --- | --- |
//! | Float, Decimal | `Float64` |
//! | Integer | `Int64` |
//! | Boolean | `Boolean` |
//! | text, and every type kept as text | `LargeUtf8` |
//! | enumeration | `Dictionary(Int32, Utf8)`, the literal's local name, such as `UnitSymbol.s` |
//! | association | `Dictionary(Int32, Utf8)`, the target's IRI |
//!
//! Absent values, and values that are not valid for their type, are nulls.

use std::fs::OpenOptions;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow_array::builder::StringDictionaryBuilder;
use arrow_array::types::Int32Type;
use arrow_array::{
    ArrayRef, BooleanArray, Float64Array, Int64Array, LargeStringArray, RecordBatch, StringArray,
};
use arrow_buffer::{BooleanBuffer, Buffer, NullBuffer, OffsetBuffer, ScalarBuffer};
use arrow_schema::{ArrowError, DataType, Field, Schema};

use crate::columns::{self, Column, Values};
use crate::meta::{ClassId, Datatype, ProfileSet};
use crate::names::{self, NameError};
use crate::query::{Cell, Rows};
use crate::shacl::{Report, ValidationResult};
use crate::store::{Dataset, ObjectId};

/// Why a table or a file could not be made.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ExportError {
    /// A path does not fit the objects.
    #[error(transparent)]
    Name(#[from] NameError),
    /// Arrow refused the data or the file.
    #[error(transparent)]
    Arrow(#[from] ArrowError),
    /// A file cannot be written.
    #[error("{}: {source}", path.display())]
    Io {
        /// The path.
        path: PathBuf,
        /// The cause.
        source: std::io::Error,
    },
}

/// The columns that [`table`] gives without paths: every attribute of the class that is not a
/// compound, and every association end that files contain and that has at most one target, from the
/// root class down. Each as `(column name, path)`; the name is the short one (`r`) unless two
/// properties share it, then the local one (`ACLineSegment.r`).
pub fn default_columns(set: &ProfileSet, class: ClassId) -> Vec<(String, String)> {
    let class = set.class(class);
    let attributes = class
        .all_attributes()
        .filter(|a| !matches!(a.datatype(), Datatype::Compound(_)))
        .map(|a| a.iri());
    let ends = class
        .all_ends()
        .filter(|e| e.is_exchanged() && !names::is_many(set, e.id()))
        .map(|e| e.iri());
    let iris: Vec<&str> = attributes.chain(ends).collect();
    let mut columns = Vec::with_capacity(iris.len());
    for iri in &iris {
        let short = names::short(iri);
        let shared = iris.iter().filter(|i| names::short(i) == short).count() > 1;
        let name = if shared { names::local(iri) } else { short };
        if !columns.iter().any(|(n, _): &(String, String)| n == name) {
            columns.push((name.to_owned(), (*iri).to_owned()));
        }
    }
    columns
}

/// One table of the objects, with a column per path, named as given in `columns` as
/// `(column name, path)`. Paths are as in [`columns::read`], and `class` too.
///
/// # Errors
/// If a path does not fit the objects (see [`columns::read`]).
///
/// # Panics
/// If an object is not from this dataset and out of range.
pub fn table(
    ds: &Dataset,
    class: Option<ClassId>,
    objects: &[ObjectId],
    columns: &[(String, String)],
) -> Result<RecordBatch, ExportError> {
    let paths: Vec<&str> = columns.iter().map(|c| c.1.as_str()).collect();
    let read = columns::read(ds, class, objects, &paths)?;
    let set = ds.profile_set();
    let mut fields = vec![
        Field::new("iri", DataType::Utf8, false),
        Field::new("class", dictionary(), true),
    ];
    let iris: StringArray = objects
        .iter()
        .map(|o| Some(ds.object_by_id(*o).iri()))
        .collect();
    let mut classes = StringDictionaryBuilder::<Int32Type>::new();
    for o in objects {
        match ds.object_by_id(*o).class() {
            Some(c) => classes.append_value(c.local_name()),
            None => classes.append_null(),
        }
    }
    let mut arrays: Vec<ArrayRef> = vec![Arc::new(iris), Arc::new(classes.finish())];
    for ((name, _), column) in columns.iter().zip(read) {
        let array = array(ds, set, column)?;
        fields.push(Field::new(name, array.data_type().clone(), true));
        arrays.push(array);
    }
    Ok(RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays)?)
}

/// The result of a query, one column per variable. The type of a column depends on its values:
///
/// | Values | Arrow type |
/// | --- | --- |
/// | numbers | `Int64` if all are integers, otherwise `Float64` |
/// | Boolean | `Boolean` |
/// | objects and other IRIs | `Dictionary(Int32, Utf8)`, the IRI |
/// | enumeration | `Dictionary(Int32, Utf8)`, the literal's local name |
/// | anything else, also mixed | `LargeUtf8` |
///
/// # Errors
/// Only if Arrow refuses the data, which would be a bug.
pub fn query_table(ds: &Dataset, rows: &Rows) -> Result<RecordBatch, ExportError> {
    let (mut fields, mut arrays) = (vec![], vec![]);
    for (i, name) in rows.names.iter().enumerate() {
        let array = query_column(ds, rows, i);
        fields.push(Field::new(name, array.data_type().clone(), true));
        arrays.push(array);
    }
    let options = arrow_array::RecordBatchOptions::new().with_row_count(Some(rows.count));
    let schema = Arc::new(Schema::new(fields));
    Ok(RecordBatch::try_new_with_options(schema, arrays, &options)?)
}
fn query_column(ds: &Dataset, rows: &Rows, i: usize) -> ArrayRef {
    let cells = || rows.iter().map(|r| r[i].as_ref());
    let all = |f: fn(&Cell) -> bool| cells().flatten().all(f);
    if cells().flatten().next().is_none() {
        let empty: LargeStringArray = cells().map(|_| None::<&str>).collect();
        Arc::new(empty)
    } else if all(|c| matches!(c, Cell::Integer(_))) {
        let integer = |c: Option<&Cell>| match c {
            Some(Cell::Integer(x)) => Some(*x),
            _ => None,
        };
        Arc::new(cells().map(integer).collect::<Int64Array>())
    } else if all(|c| matches!(c, Cell::Integer(_) | Cell::Float(_))) {
        let float = |c: Option<&Cell>| match c {
            Some(Cell::Float(x)) => Some(*x),
            Some(Cell::Integer(x)) => Some(*x as f64),
            _ => None,
        };
        Arc::new(cells().map(float).collect::<Float64Array>())
    } else if all(|c| matches!(c, Cell::Boolean(_))) {
        let boolean = |c: Option<&Cell>| match c {
            Some(Cell::Boolean(x)) => Some(*x),
            _ => None,
        };
        Arc::new(cells().map(boolean).collect::<BooleanArray>())
    } else if all(|c| matches!(c, Cell::Object(_) | Cell::Iri(_) | Cell::Blank(_)))
        || all(|c| matches!(c, Cell::Literal(_)))
    {
        let mut b = StringDictionaryBuilder::<Int32Type>::new();
        for c in cells() {
            b.append_option(c.map(|c| c.text(ds)));
        }
        Arc::new(b.finish())
    } else {
        let text = |c: Option<&Cell>| c.map(|c| c.text(ds));
        Arc::new(cells().map(text).collect::<LargeStringArray>())
    }
}

/// The results of a validation, one row per result: `object`, `class`, `property`, `value`, `expected`, `severity`,
/// `message`, `constraint`, `shape`, `shape_name`, `shape_file` and `file`, all text; values that repeat are
/// `Dictionary(Int32, Utf8)`.
///
/// # Errors
/// Only if Arrow refuses the data, which would be a bug.
pub fn report_table(ds: &Dataset, report: &Report) -> Result<RecordBatch, ExportError> {
    type Get<'a> = Box<dyn Fn(ValidationResult<'_>) -> Option<String> + 'a>;
    let get = |f: fn(ValidationResult<'_>) -> Option<String>| Box::new(f) as Get<'_>;
    // with whether the values repeat
    let columns: [(&str, bool, Get<'_>); 12] = [
        ("object", false, Box::new(|r| Some(r.object(ds)))),
        ("class", true, get(|r| r.class().map(str::to_owned))),
        ("property", true, get(|r| r.property())),
        ("value", false, Box::new(|r| r.value().map(|v| v.text(ds)))),
        ("expected", true, get(|r| Some(r.expected()))),
        (
            "severity",
            true,
            get(|r| Some(r.severity().name().to_owned())),
        ),
        ("message", true, get(|r| Some(r.message()))),
        ("constraint", true, get(|r| Some(r.constraint().to_owned()))),
        ("shape", true, get(|r| Some(r.shape().iri().to_owned()))),
        (
            "shape_name",
            true,
            get(|r| Some(r.shape().name().to_owned())),
        ),
        (
            "shape_file",
            true,
            get(|r| Some(r.file().name().to_owned())),
        ),
        (
            "file",
            true,
            Box::new(|r| r.instance().map(|i| ds.instance(i).info().name.clone())),
        ),
    ];
    let (mut fields, mut arrays) = (vec![], vec![]);
    for (name, repeats, get) in columns {
        let values = report.results().map(get);
        let array: ArrayRef = match repeats {
            true => {
                let mut b = StringDictionaryBuilder::<Int32Type>::new();
                values.for_each(|v| b.append_option(v));
                Arc::new(b.finish())
            }
            false => Arc::new(values.collect::<LargeStringArray>()),
        };
        fields.push(Field::new(name, array.data_type().clone(), true));
        arrays.push(array);
    }
    Ok(RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays)?)
}

/// The table of the objects whose class is exactly `class`, with [`default_columns`].
///
/// # Errors
/// Only if Arrow refuses the data, which would be a bug.
pub fn class_table(ds: &Dataset, class: ClassId) -> Result<RecordBatch, ExportError> {
    let objects: Vec<ObjectId> = ds
        .objects()
        .filter(|o| o.class().is_some_and(|c| c.id() == class))
        .map(|o| o.id())
        .collect();
    table(
        ds,
        Some(class),
        &objects,
        &default_columns(ds.profile_set(), class),
    )
}

/// Writes one Arrow IPC file per class that has objects, `<local name of the class>.arrow`, into a
/// directory, made if needed. Existing files are not overwritten. Returns the files, sorted.
///
/// # Errors
/// If a file exists or cannot be written.
pub fn write_dir(ds: &Dataset, dir: &Path) -> Result<Vec<PathBuf>, ExportError> {
    let io = |path: &Path| {
        let path = path.to_owned();
        move |source| ExportError::Io { path, source }
    };
    std::fs::create_dir_all(dir).map_err(io(dir))?;
    let mut classes: Vec<ClassId> = ds
        .objects()
        .filter_map(|o| o.class())
        .map(|c| c.id())
        .collect();
    classes.sort_unstable();
    classes.dedup();
    let set = ds.profile_set();
    let mut names: Vec<(String, ClassId)> = classes
        .into_iter()
        .map(|c| (set.class(c).local_name().to_owned(), c))
        .collect();
    names.sort();
    let mut written = vec![];
    for (i, (name, class)) in names.iter().enumerate() {
        // two classes with one local name, from two namespaces
        let shared = names.iter().filter(|n| n.0 == *name).count() > 1;
        let file = match shared {
            true => format!("{name}-{i}.arrow"),
            false => format!("{name}.arrow"),
        };
        let path = dir.join(file);
        let batch = class_table(ds, *class)?;
        let out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io(&path))?;
        let mut w = arrow_ipc::writer::FileWriter::try_new(BufWriter::new(out), &batch.schema())?;
        w.write(&batch)?;
        w.finish()?;
        written.push(path);
    }
    Ok(written)
}

fn dictionary() -> DataType {
    DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8))
}

fn array(ds: &Dataset, set: &ProfileSet, c: Column) -> Result<ArrayRef, ArrowError> {
    let rows = match &c.values {
        Values::Float(v) => v.len(),
        Values::Integer(v) => v.len(),
        Values::Boolean(v) => v.len(),
        Values::Text { offsets, .. } => offsets.len().saturating_sub(1),
        Values::Literal(v) => v.len(),
        Values::Object(v) => v.len(),
    };
    let validity = BooleanBuffer::new(Buffer::from_vec(c.validity), 0, rows);
    let valid = |row: usize| validity.value(row);
    let nulls = NullBuffer::new(validity.clone());
    let nulls = Some(nulls).filter(|n| n.null_count() > 0);
    Ok(match c.values {
        Values::Float(v) => Arc::new(Float64Array::try_new(ScalarBuffer::from(v), nulls)?),
        Values::Integer(v) => Arc::new(Int64Array::try_new(ScalarBuffer::from(v), nulls)?),
        Values::Boolean(v) => Arc::new(BooleanArray::new(BooleanBuffer::from(v), nulls)),
        Values::Text { offsets, bytes } => Arc::new(LargeStringArray::try_new(
            OffsetBuffer::new(ScalarBuffer::from(offsets)),
            Buffer::from_vec(bytes),
            nulls,
        )?),
        Values::Literal(v) => {
            let mut b = StringDictionaryBuilder::<Int32Type>::new();
            for (row, l) in v.iter().enumerate() {
                match l.filter(|_| valid(row)) {
                    Some(l) => b.append_value(set.literal(l).local_name()),
                    None => b.append_null(),
                }
            }
            Arc::new(b.finish())
        }
        Values::Object(v) => {
            let mut b = StringDictionaryBuilder::<Int32Type>::new();
            for (row, o) in v.iter().enumerate() {
                match o.filter(|_| valid(row)) {
                    Some(o) => b.append_value(ds.object_by_id(o).iri()),
                    None => b.append_null(),
                }
            }
            Arc::new(b.finish())
        }
    })
}
