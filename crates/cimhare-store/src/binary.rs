// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The binary format: a whole dataset in one Arrow IPC file, with the feature `arrow`.
//!
//! The file has one record batch of one row. Each column is a list that holds one array of the
//! store: interned strings, object keys, and the tables with their columns, as the store keeps them.
//! Element ids of the profile set are written as numbers, so the file opens only with a profile set
//! of the same [fingerprint](ProfileSet::fingerprint). The journal is not saved.

use crate::core::{Cell, Col, Core, Stmt, StmtValue, Tab, Values};
use crate::dataset::{FileState, InstanceData};
use crate::journal::Journal;
use crate::{BINARY_VERSION, BinaryError, Dataset, InstanceInfo, ObjectId, Spelling};
use arrow_array::types::{Float64Type, Int64Type, UInt8Type, UInt32Type, UInt64Type};
use arrow_array::{
    Array, ArrayRef, ArrowPrimitiveType, BooleanArray, FixedSizeBinaryArray, ListArray,
    PrimitiveArray, RecordBatch, StringArray,
};
use arrow_buffer::{Buffer, OffsetBuffer, ScalarBuffer};
use arrow_ipc::convert::try_fb_to_schema;
use arrow_ipc::reader::{FileDecoder, read_footer_length};
use arrow_ipc::writer::FileWriter;
use arrow_ipc::{Block, MetadataVersion, root_as_footer};
use arrow_schema::{ArrowError, DataType, Field, Schema};
use cimhare_meta::{AttrId, ClassId, EndId, LiteralId, ProfileId, ProfileSet, PropertyId};
use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

const VERSION_KEY: &str = "cimhare.binary";
const FINGERPRINT_KEY: &str = "cimhare.fingerprint";
const PROFILES_KEY: &str = "cimhare.profiles";
/// No string, class or object.
const NONE: u32 = u32::MAX;
/// Marks an association end in a property number.
const END: u32 = 1 << 31;
/// Deepest nesting of statements in a file.
const DEPTH: usize = 64;

impl From<ArrowError> for BinaryError {
    fn from(e: ArrowError) -> Self {
        match e {
            ArrowError::IoError(_, e) => BinaryError::Io(e),
            e => BinaryError::Arrow(e.to_string()),
        }
    }
}

fn damaged(what: impl Into<String>) -> BinaryError {
    BinaryError::Damaged(what.into())
}

fn property_number(p: PropertyId) -> u32 {
    match p {
        PropertyId::Attribute(a) => a.index(),
        PropertyId::End(e) => END | e.index(),
    }
}

fn spelling_number(s: Spelling) -> u8 {
    match s {
        Spelling::Id => 0,
        Spelling::AboutFragment => 1,
        Spelling::AboutUrn => 2,
        Spelling::AboutIri => 3,
    }
}

fn values_kind(v: &Values) -> u8 {
    match v {
        Values::Float(_) => 0,
        Values::Integer(_) => 1,
        Values::Boolean(_) => 2,
        Values::Literal(..) => 3,
        Values::Object(_) => 4,
        Values::Text(_) => 5,
        Values::Cells(_) => 6,
    }
}

fn count(n: usize, what: &'static str) -> Result<u32, BinaryError> {
    u32::try_from(n).map_err(|_| BinaryError::TooLarge(what))
}

#[derive(Default)]
struct Cells {
    tag: Vec<u8>,
    a: Vec<u64>,
    b: Vec<u32>,
    /// New numbers of the rows of compounds, by table.
    rows: Arc<Vec<Vec<u32>>>,
}
impl Cells {
    fn push(&mut self, c: Cell) {
        let (tag, a, b) = match c {
            Cell::Empty => (0, 0, 0),
            Cell::Float(x) => (1, x.to_bits(), 0),
            Cell::Integer(x) => (2, x as u64, 0),
            Cell::Boolean(x) => (3, u64::from(x), 0),
            Cell::Text(s) => (4, u64::from(s), 0),
            Cell::Lang(s, l) => (5, u64::from(s), l),
            Cell::Literal(l) => (6, u64::from(l.index()), 0),
            Cell::Invalid(s) => (7, u64::from(s), 0),
            Cell::Compound { table, row } => {
                (8, u64::from(table), self.rows[table as usize][row as usize])
            }
            Cell::Object(o) => (9, u64::from(o.0), 0),
        };
        self.tag.push(tag);
        self.a.push(a);
        self.b.push(b);
    }
    fn arrays(self, prefix: &str, out: &mut Vec<(String, ArrayRef)>) {
        out.push((format!("{prefix}_tag"), prim::<UInt8Type>(self.tag)));
        out.push((format!("{prefix}_a"), prim::<UInt64Type>(self.a)));
        out.push((format!("{prefix}_b"), prim::<UInt32Type>(self.b)));
    }
}

#[derive(Default)]
struct Stmts {
    row: Vec<u32>,
    predicate: Vec<u32>,
    kind: Vec<u8>,
    a: Vec<u32>,
    b: Vec<u32>,
    c: Vec<u32>,
}
impl Stmts {
    /// In preorder: a nested statement gives the number of its children, which follow it.
    fn push(&mut self, row: u32, s: &Stmt) -> Result<(), BinaryError> {
        let (kind, a, b, c) = match &s.value {
            StmtValue::Object(o) => (0, o.0, NONE, NONE),
            StmtValue::Iri(i) => (1, *i, NONE, NONE),
            StmtValue::Text(t, d, l) => (2, *t, d.unwrap_or(NONE), l.unwrap_or(NONE)),
            StmtValue::Nested(v) => (3, count(v.len(), "statements")?, NONE, NONE),
        };
        self.row.push(row);
        self.predicate.push(s.predicate);
        self.kind.push(kind);
        self.a.push(a);
        self.b.push(b);
        self.c.push(c);
        if let StmtValue::Nested(v) = &s.value {
            for x in v {
                self.push(row, x)?;
            }
        }
        Ok(())
    }
    fn arrays(self, prefix: &str, out: &mut Vec<(String, ArrayRef)>) {
        out.push((format!("{prefix}_row"), prim::<UInt32Type>(self.row)));
        out.push((
            format!("{prefix}_predicate"),
            prim::<UInt32Type>(self.predicate),
        ));
        out.push((format!("{prefix}_kind"), prim::<UInt8Type>(self.kind)));
        out.push((format!("{prefix}_a"), prim::<UInt32Type>(self.a)));
        out.push((format!("{prefix}_b"), prim::<UInt32Type>(self.b)));
        out.push((format!("{prefix}_c"), prim::<UInt32Type>(self.c)));
    }
}

fn prim<T: ArrowPrimitiveType>(v: Vec<T::Native>) -> ArrayRef {
    Arc::new(PrimitiveArray::<T>::new(ScalarBuffer::from(v), None))
}

/// The strings `0..len` of a list given by its offsets.
fn string_array(offsets: &[u32], text: &[u8]) -> Result<ArrayRef, BinaryError> {
    let too_large = || BinaryError::TooLarge("more than 2 GiB of text");
    let offsets: Vec<i32> = offsets
        .iter()
        .map(|o| i32::try_from(*o).map_err(|_| too_large()))
        .collect::<Result<_, _>>()?;
    let offsets = OffsetBuffer::new(ScalarBuffer::from(offsets));
    Ok(Arc::new(StringArray::try_new(
        offsets,
        Buffer::from(text),
        None,
    )?))
}

impl Dataset {
    /// Writes the whole dataset in the binary format: an Arrow IPC file that only cimhare reads,
    /// and only with the same profiles. The journal is not saved: checkpoints, history and undo
    /// start again after reading.
    pub fn write_binary(&self, out: impl Write) -> Result<(), BinaryError> {
        let core = &self.core;
        let mut a: Vec<(String, ArrayRef)> = vec![];
        let mut put = |name: &str, array: ArrayRef| a.push((name.to_owned(), array));

        let (offsets, text) = core.strings.raw();
        put("strings", string_array(offsets, text)?);

        let n = core.ids.len();
        let mut uuids = Vec::with_capacity(n * 16);
        let mut names: Vec<Option<&str>> = Vec::with_capacity(n);
        for o in (0..count(n, "objects")?).map(ObjectId) {
            match core.ids.key(o) {
                Ok(u) => {
                    uuids.extend(u);
                    names.push(None);
                }
                Err(name) => {
                    uuids.extend([0; 16]);
                    names.push(Some(name));
                }
            }
        }
        let uuids = FixedSizeBinaryArray::try_new(16, Buffer::from_vec(uuids), None)?;
        put("object_uuid", Arc::new(uuids));
        put("object_name", Arc::new(StringArray::from(names)));
        let mut forgotten: Vec<u32> = self.forgotten.iter().map(|o| o.0).collect();
        forgotten.sort_unstable();
        put("forgotten", prim::<UInt32Type>(forgotten));

        let mut t = TableArrays::default();
        // compounds that no value has any more, for example of a difference, are left out
        let used = core.used_compounds();
        let number = |used: &Vec<bool>| {
            let mut next = 0;
            let number = |u: &bool| {
                next += u32::from(*u);
                next.saturating_sub(1)
            };
            used.iter().map(number).collect()
        };
        t.cells.rows = Arc::new(used.iter().map(number).collect());
        t.extra.rows = Arc::clone(&t.cells.rows);
        // removed instances are left out, and the others numbered again
        let kept: Vec<u32> = self.instances().map(|i| i.id().0).collect();
        for tab in &core.tables {
            // an undone load leaves empty tables of instances that are gone
            if let Ok(number) = kept.binary_search(&tab.instance) {
                t.push(0, number as u32, tab)?;
            }
        }
        for (tab, used) in core.compounds.iter().zip(&used) {
            let gone = (0..).zip(used).filter(|u| !u.1);
            let gone: Vec<u32> = gone.map(|u| u.0).collect();
            if gone.is_empty() {
                t.push(1, tab.instance, tab)?;
            } else {
                let mut tab = tab.clone();
                tab.undeclared.retain(|u| used[u.0 as usize]);
                for c in &mut tab.cols {
                    c.extra.retain(|e| used[e.0 as usize]);
                    c.source.retain(|e| used[e.0 as usize]);
                }
                tab.remove_rows(&gone);
                t.push(1, tab.instance, &tab)?;
            }
        }
        t.arrays(&mut a);

        let mut i = InstanceArrays::default();
        for k in &kept {
            i.push(&self.instances[*k as usize])?;
        }
        i.arrays(&mut a);

        let fields: Vec<Field> = a
            .iter()
            .map(|(name, array)| Field::new(name, list_type(array.data_type()), false))
            .collect();
        let metadata = HashMap::from([
            (VERSION_KEY.to_owned(), BINARY_VERSION.to_string()),
            (
                FINGERPRINT_KEY.to_owned(),
                format!("{:032x}", self.profiles.fingerprint()),
            ),
            (PROFILES_KEY.to_owned(), self.profiles.name().to_owned()),
        ]);
        let schema = Arc::new(Schema::new_with_metadata(fields, metadata));
        let columns = a
            .into_iter()
            .map(|(_, array)| one_row(array))
            .collect::<Result<Vec<_>, _>>()?;
        let batch = RecordBatch::try_new(schema.clone(), columns)?;
        let mut w = FileWriter::try_new(out, &schema)?;
        w.write(&batch)?;
        w.finish()?;
        Ok(())
    }

    /// Reads a file that [`write_binary`](Self::write_binary) wrote, with a profile set of the same
    /// fingerprint. The file is checked: a damaged one gives an error, never a broken dataset.
    pub fn read_binary(profiles: Arc<ProfileSet>, data: &[u8]) -> Result<Dataset, BinaryError> {
        let (schema, block) = footer(data)?;
        let meta = schema.metadata();
        let version = meta.get(VERSION_KEY);
        if version != Some(&BINARY_VERSION.to_string()) {
            return Err(BinaryError::Version {
                found: version.cloned().unwrap_or_else(|| "none".to_owned()),
                expected: BINARY_VERSION,
            });
        }
        let fingerprint = format!("{:032x}", profiles.fingerprint());
        if meta.get(FINGERPRINT_KEY) != Some(&fingerprint) {
            return Err(BinaryError::Profiles(profiles.name().to_owned()));
        }
        // one aligned copy, which the arrays use without copying again
        let (start, len) = block.1;
        let buffer = Buffer::from(&data[start..start + len]);
        let decoder = FileDecoder::new(Arc::new(schema), block.2);
        let batch = decoder
            .read_record_batch(&block.0, &buffer)?
            .ok_or_else(|| damaged("no record batch"))?;
        let (core, instances, forgotten) = Decoder::new(&batch, &profiles)?.parts()?;
        Ok(Dataset::new(
            profiles,
            core,
            instances,
            forgotten,
            Journal::default(),
        ))
    }
}

/// The record batch of a file.
type Batch = (Block, (usize, usize), MetadataVersion);

/// The schema and the only record batch of an Arrow IPC file: its block, moved to the start of its
/// bytes, and where these bytes are. Arrow trusts the sizes in the footer, so they are checked here
/// against the file.
fn footer(data: &[u8]) -> Result<(Schema, Batch), BinaryError> {
    let not_arrow = || BinaryError::Arrow("not an Arrow IPC file".into());
    if data.len() < 18 || !data.starts_with(b"ARROW1") {
        return Err(not_arrow());
    }
    let mut trailer = [0; 10];
    trailer.copy_from_slice(&data[data.len() - 10..]);
    let footer_len = read_footer_length(trailer)?;
    let end = data.len() - 10;
    let start = end.checked_sub(footer_len).ok_or_else(not_arrow)?;
    let footer =
        root_as_footer(&data[start..end]).map_err(|e| BinaryError::Arrow(e.to_string()))?;
    let schema = try_fb_to_schema(footer.schema().ok_or_else(not_arrow)?)?;
    if footer.dictionaries().is_some_and(|d| !d.is_empty()) {
        return Err(damaged("dictionaries"));
    }
    let blocks = footer
        .recordBatches()
        .ok_or_else(|| damaged("no record batch"))?;
    if blocks.len() != 1 {
        return Err(damaged("not one record batch"));
    }
    let b = blocks.get(0);
    let size = |x: i64| usize::try_from(x).map_err(|_| damaged("block"));
    let offset = size(b.offset())?;
    let meta = size(i64::from(b.metaDataLength()))?;
    // Arrow reads the first 8 bytes of the metadata without checking
    if meta < 8 {
        return Err(damaged("block"));
    }
    let len = meta
        .checked_add(size(b.bodyLength())?)
        .ok_or_else(|| damaged("block"))?;
    if offset.checked_add(len).is_none_or(|e| e > start) {
        return Err(damaged("block out of the file"));
    }
    let block = Block::new(0, b.metaDataLength(), b.bodyLength());
    Ok((schema, (block, (offset, len), footer.version())))
}

fn list_type(item: &DataType) -> DataType {
    DataType::List(Arc::new(Field::new_list_field(item.clone(), true)))
}

/// A list array of one row that holds `values`.
fn one_row(values: ArrayRef) -> Result<ArrayRef, BinaryError> {
    let len = i32::try_from(values.len()).map_err(|_| BinaryError::TooLarge("array"))?;
    let field = Arc::new(Field::new_list_field(values.data_type().clone(), true));
    let offsets = OffsetBuffer::new(ScalarBuffer::from(vec![0, len]));
    Ok(Arc::new(ListArray::try_new(field, offsets, values, None)?))
}

#[derive(Default)]
struct TableArrays {
    kind: Vec<u8>,
    instance: Vec<u32>,
    class: Vec<u32>,
    class_iri: Vec<u32>,
    rows: Vec<u32>,
    cols: Vec<u32>,
    undeclared: Vec<u32>,
    objects: Vec<u32>,
    spelling: Vec<u8>,
    col_property: Vec<u32>,
    col_kind: Vec<u8>,
    col_len: Vec<u32>,
    col_present: Vec<u32>,
    col_extra: Vec<u32>,
    col_source: Vec<u32>,
    floats: Vec<f64>,
    integers: Vec<i64>,
    booleans: Vec<bool>,
    numbers: Vec<u32>,
    cells: Cells,
    present: Vec<u64>,
    extra_row: Vec<u32>,
    extra: Cells,
    source_row: Vec<u32>,
    source_text: Vec<u32>,
    stmts: Stmts,
}

impl TableArrays {
    fn push(&mut self, kind: u8, instance: u32, tab: &Tab) -> Result<(), BinaryError> {
        self.kind.push(kind);
        self.instance.push(instance);
        self.class.push(tab.class.map_or(NONE, |c| c.index()));
        self.class_iri.push(tab.class_iri);
        self.rows.push(tab.rows);
        self.cols.push(count(tab.cols.len(), "columns")?);
        self.undeclared
            .push(count(tab.undeclared.len(), "statements")?);
        if kind == 0 {
            if tab.objects.len() != tab.rows as usize || tab.spelling.len() != tab.rows as usize {
                return Err(damaged("a table with rows that were not removed"));
            }
            self.objects.extend(tab.objects.iter().map(|o| o.0));
            self.spelling
                .extend(tab.spelling.iter().map(|s| spelling_number(*s)));
        }
        for c in &tab.cols {
            self.col_property.push(property_number(c.property));
            self.col_kind.push(values_kind(&c.values));
            let len = match &c.values {
                Values::Float(v) => {
                    self.floats.extend(v);
                    v.len()
                }
                Values::Integer(v) => {
                    self.integers.extend(v);
                    v.len()
                }
                Values::Boolean(v) => {
                    self.booleans.extend(v);
                    v.len()
                }
                Values::Literal(v, _) => {
                    self.numbers.extend(v.iter().map(|l| l.index()));
                    v.len()
                }
                Values::Object(v) => {
                    self.numbers.extend(v.iter().map(|o| o.0));
                    v.len()
                }
                Values::Text(v) => {
                    self.numbers.extend(v);
                    v.len()
                }
                Values::Cells(v) => {
                    v.iter().for_each(|c| self.cells.push(*c));
                    v.len()
                }
            };
            self.col_len.push(count(len, "values")?);
            self.col_present.push(count(c.present.len(), "values")?);
            self.present.extend(&c.present);
            self.col_extra.push(count(c.extra.len(), "values")?);
            for (row, cell) in &c.extra {
                self.extra_row.push(*row);
                self.extra.push(*cell);
            }
            self.col_source.push(count(c.source.len(), "values")?);
            for (row, text) in &c.source {
                self.source_row.push(*row);
                self.source_text.push(*text);
            }
        }
        for (row, s) in &tab.undeclared {
            self.stmts.push(*row, s)?;
        }
        Ok(())
    }

    fn arrays(self, out: &mut Vec<(String, ArrayRef)>) {
        let mut put = |name: &str, array: ArrayRef| out.push((name.to_owned(), array));
        put("table_kind", prim::<UInt8Type>(self.kind));
        put("table_instance", prim::<UInt32Type>(self.instance));
        put("table_class", prim::<UInt32Type>(self.class));
        put("table_class_iri", prim::<UInt32Type>(self.class_iri));
        put("table_rows", prim::<UInt32Type>(self.rows));
        put("table_cols", prim::<UInt32Type>(self.cols));
        put("table_undeclared", prim::<UInt32Type>(self.undeclared));
        put("objects", prim::<UInt32Type>(self.objects));
        put("spelling", prim::<UInt8Type>(self.spelling));
        put("col_property", prim::<UInt32Type>(self.col_property));
        put("col_kind", prim::<UInt8Type>(self.col_kind));
        put("col_len", prim::<UInt32Type>(self.col_len));
        put("col_present", prim::<UInt32Type>(self.col_present));
        put("col_extra", prim::<UInt32Type>(self.col_extra));
        put("col_source", prim::<UInt32Type>(self.col_source));
        put("floats", prim::<Float64Type>(self.floats));
        put("integers", prim::<Int64Type>(self.integers));
        put("booleans", Arc::new(BooleanArray::from(self.booleans)));
        put("numbers", prim::<UInt32Type>(self.numbers));
        put("present", prim::<UInt64Type>(self.present));
        put("extra_row", prim::<UInt32Type>(self.extra_row));
        put("source_row", prim::<UInt32Type>(self.source_row));
        put("source_text", prim::<UInt32Type>(self.source_text));
        self.cells.arrays("cell", out);
        self.extra.arrays("extra", out);
        self.stmts.arrays("stmt", out);
    }
}

#[derive(Default)]
struct InstanceArrays {
    name: Vec<String>,
    model: Vec<Option<String>>,
    base: Vec<Option<String>>,
    urn: Vec<bool>,
    changed: Vec<bool>,
    published: Vec<bool>,
    profiles: Vec<u32>,
    profile: Vec<u32>,
    prefixes: Vec<u32>,
    aliases: Vec<u32>,
    prefix: Vec<String>,
    namespace: Vec<String>,
    earlier: Vec<u32>,
    shared: Vec<u32>,
    other_model: Vec<String>,
    header: Vec<u32>,
    stmts: Stmts,
}

impl InstanceArrays {
    fn push(&mut self, inst: &InstanceData) -> Result<(), BinaryError> {
        let info = &inst.info;
        self.name.push(info.name.clone());
        self.model.push(info.model.clone());
        self.base.push(info.base.clone());
        self.urn.push(info.urn_references);
        self.changed.push(inst.state.changed);
        self.published.push(inst.state.published);
        self.profiles.push(count(info.profiles.len(), "profiles")?);
        self.profile.extend(info.profiles.iter().map(|p| p.index()));
        self.prefixes.push(count(info.prefixes.len(), "prefixes")?);
        for (p, n) in &info.prefixes {
            self.prefix.push(p.clone());
            self.namespace.push(n.clone());
        }
        // namespace pairs follow the prefixes of the instance in the same arrays
        self.aliases.push(count(info.aliases.len(), "aliases")?);
        for (p, n) in &info.aliases {
            self.prefix.push(p.clone());
            self.namespace.push(n.clone());
        }
        self.earlier.push(count(info.earlier.len(), "models")?);
        self.shared.push(count(info.shared.len(), "models")?);
        let others = info.earlier.iter().chain(&info.shared);
        self.other_model.extend(others.cloned());
        self.header.push(count(inst.header.len(), "statements")?);
        for s in &inst.header {
            self.stmts.push(0, s)?;
        }
        Ok(())
    }

    fn arrays(self, out: &mut Vec<(String, ArrayRef)>) {
        let mut put = |name: &str, array: ArrayRef| out.push((name.to_owned(), array));
        put("instance_name", Arc::new(StringArray::from(self.name)));
        put("instance_model", Arc::new(StringArray::from(self.model)));
        put("instance_base", Arc::new(StringArray::from(self.base)));
        put("instance_urn", Arc::new(BooleanArray::from(self.urn)));
        put(
            "instance_changed",
            Arc::new(BooleanArray::from(self.changed)),
        );
        put(
            "instance_published",
            Arc::new(BooleanArray::from(self.published)),
        );
        put("instance_profiles", prim::<UInt32Type>(self.profiles));
        put("profile", prim::<UInt32Type>(self.profile));
        put("instance_prefixes", prim::<UInt32Type>(self.prefixes));
        put("instance_aliases", prim::<UInt32Type>(self.aliases));
        put("prefix", Arc::new(StringArray::from(self.prefix)));
        put("namespace", Arc::new(StringArray::from(self.namespace)));
        put("instance_earlier", prim::<UInt32Type>(self.earlier));
        put("instance_shared", prim::<UInt32Type>(self.shared));
        put("other_model", Arc::new(StringArray::from(self.other_model)));
        put("instance_header", prim::<UInt32Type>(self.header));
        self.stmts.arrays("header", out);
    }
}

type Parts = (Core, Vec<InstanceData>, hashbrown::HashSet<ObjectId>);

/// The arrays of a file, taken in order.
struct Decoder<'a> {
    batch: &'a RecordBatch,
    profiles: &'a ProfileSet,
    strings: u32,
    objects: u32,
    instances: u32,
    literals: u32,
}

/// A list read from the front.
struct Seq<T> {
    v: Vec<T>,
    at: usize,
    name: &'static str,
}
impl<T: Copy> Seq<T> {
    fn new(v: Vec<T>, name: &'static str) -> Self {
        Seq { v, at: 0, name }
    }
    fn take(&mut self, n: usize) -> Result<&[T], BinaryError> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.v.len());
        let end = end.ok_or_else(|| damaged(format!("{} too short", self.name)))?;
        let s = &self.v[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn one(&mut self) -> Result<T, BinaryError> {
        Ok(self.take(1)?[0])
    }
    fn done(&self) -> Result<(), BinaryError> {
        if self.at == self.v.len() {
            Ok(())
        } else {
            Err(damaged(format!("{} too long", self.name)))
        }
    }
}

struct CellSeq {
    tag: Seq<u8>,
    a: Seq<u64>,
    b: Seq<u32>,
}

struct StmtSeq {
    row: Seq<u32>,
    predicate: Seq<u32>,
    kind: Seq<u8>,
    a: Seq<u32>,
    b: Seq<u32>,
    c: Seq<u32>,
}

impl<'a> Decoder<'a> {
    fn new(batch: &'a RecordBatch, profiles: &'a ProfileSet) -> Result<Self, BinaryError> {
        let mut d = Decoder {
            batch,
            profiles,
            strings: 0,
            objects: 0,
            instances: 0,
            literals: 0,
        };
        d.literals = count(
            profiles.enumerations().map(|e| e.literals().len()).sum(),
            "literals",
        )?;
        Ok(d)
    }

    fn child(&self, name: &str) -> Result<ArrayRef, BinaryError> {
        let col = self
            .batch
            .column_by_name(name)
            .ok_or_else(|| damaged(format!("no {name}")))?;
        let list = col
            .as_any()
            .downcast_ref::<ListArray>()
            .filter(|l| l.len() == 1)
            .ok_or_else(|| damaged(format!("{name} is not a list of one row")))?;
        Ok(list.value(0))
    }
    fn prim<T: ArrowPrimitiveType>(
        &self,
        name: &'static str,
    ) -> Result<Seq<T::Native>, BinaryError> {
        let a = self.child(name)?;
        let p = a
            .as_any()
            .downcast_ref::<PrimitiveArray<T>>()
            .filter(|p| p.null_count() == 0)
            .ok_or_else(|| damaged(format!("{name} has another type")))?;
        Ok(Seq::new(p.values().to_vec(), name))
    }
    fn bools(&self, name: &'static str) -> Result<Seq<bool>, BinaryError> {
        let a = self.child(name)?;
        let b = a
            .as_any()
            .downcast_ref::<BooleanArray>()
            .filter(|p| p.null_count() == 0)
            .ok_or_else(|| damaged(format!("{name} has another type")))?;
        Ok(Seq::new(b.values().iter().collect(), name))
    }
    fn strings_of(&self, name: &'static str) -> Result<StringArray, BinaryError> {
        let a = self.child(name)?;
        let s = a
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or_else(|| damaged(format!("{name} has another type")))?;
        Ok(s.clone())
    }
    fn cells(&self, prefix: &'static str) -> Result<CellSeq, BinaryError> {
        let [t, a, b] = match prefix {
            "cell" => ["cell_tag", "cell_a", "cell_b"],
            _ => ["extra_tag", "extra_a", "extra_b"],
        };
        Ok(CellSeq {
            tag: self.prim::<UInt8Type>(t)?,
            a: self.prim::<UInt64Type>(a)?,
            b: self.prim::<UInt32Type>(b)?,
        })
    }
    fn stmts(&self, prefix: &'static str) -> Result<StmtSeq, BinaryError> {
        let names: [&'static str; 6] = match prefix {
            "stmt" => [
                "stmt_row",
                "stmt_predicate",
                "stmt_kind",
                "stmt_a",
                "stmt_b",
                "stmt_c",
            ],
            _ => [
                "header_row",
                "header_predicate",
                "header_kind",
                "header_a",
                "header_b",
                "header_c",
            ],
        };
        Ok(StmtSeq {
            row: self.prim::<UInt32Type>(names[0])?,
            predicate: self.prim::<UInt32Type>(names[1])?,
            kind: self.prim::<UInt8Type>(names[2])?,
            a: self.prim::<UInt32Type>(names[3])?,
            b: self.prim::<UInt32Type>(names[4])?,
            c: self.prim::<UInt32Type>(names[5])?,
        })
    }

    fn string(&self, i: u32) -> Result<u32, BinaryError> {
        if i < self.strings {
            Ok(i)
        } else {
            Err(damaged("string out of range"))
        }
    }
    fn object(&self, o: u32) -> Result<ObjectId, BinaryError> {
        if o < self.objects {
            Ok(ObjectId(o))
        } else {
            Err(damaged("object out of range"))
        }
    }
    fn literal(&self, l: u32) -> Result<LiteralId, BinaryError> {
        if l < self.literals {
            Ok(LiteralId::from_index(l))
        } else {
            Err(damaged("literal out of range"))
        }
    }
    fn property(&self, p: u32) -> Result<PropertyId, BinaryError> {
        let (n, is_end) = (p & !END, p & END != 0);
        let p = if is_end {
            (n < count(self.profiles.ends().len(), "ends")?)
                .then(|| PropertyId::End(EndId::from_index(n)))
        } else {
            (n < count(self.profiles.attributes().len(), "attributes")?)
                .then(|| PropertyId::Attribute(AttrId::from_index(n)))
        };
        p.ok_or_else(|| damaged("property out of range"))
    }

    fn cell(&self, s: &mut CellSeq, compounds: &[u32]) -> Result<Cell, BinaryError> {
        let (tag, a, b) = (s.tag.one()?, s.a.one()?, s.b.one()?);
        let small = || u32::try_from(a).map_err(|_| damaged("cell out of range"));
        Ok(match tag {
            0 => Cell::Empty,
            1 => Cell::Float(f64::from_bits(a)),
            2 => Cell::Integer(a as i64),
            3 => Cell::Boolean(a != 0),
            4 => Cell::Text(self.string(small()?)?),
            5 => Cell::Lang(self.string(small()?)?, self.string(b)?),
            6 => Cell::Literal(self.literal(small()?)?),
            7 => Cell::Invalid(self.string(small()?)?),
            8 => {
                let table = small()?;
                match compounds.get(table as usize) {
                    Some(rows) if b < *rows => Cell::Compound { table, row: b },
                    _ => return Err(damaged("compound out of range")),
                }
            }
            9 => Cell::Object(self.object(small()?)?),
            _ => return Err(damaged("unknown cell")),
        })
    }

    fn stmt(&self, s: &mut StmtSeq, depth: usize) -> Result<(u32, Stmt), BinaryError> {
        if depth > DEPTH {
            return Err(damaged("statements nested too deep"));
        }
        let row = s.row.one()?;
        let predicate = self.string(s.predicate.one()?)?;
        let (kind, a, b, c) = (s.kind.one()?, s.a.one()?, s.b.one()?, s.c.one()?);
        let opt = |x: u32| (x != NONE).then(|| self.string(x)).transpose();
        let value = match kind {
            0 => StmtValue::Object(self.object(a)?),
            1 => StmtValue::Iri(self.string(a)?),
            2 => StmtValue::Text(self.string(a)?, opt(b)?, opt(c)?),
            3 => {
                let mut v = Vec::with_capacity((a as usize).min(64));
                for _ in 0..a {
                    v.push(self.stmt(s, depth + 1)?.1);
                }
                StmtValue::Nested(v)
            }
            _ => return Err(damaged("unknown statement")),
        };
        Ok((row, Stmt { predicate, value }))
    }

    fn parts(mut self) -> Result<Parts, BinaryError> {
        let profiles = self.profiles;
        let mut core = Core::default();
        let strings = self.strings_of("strings")?;
        if strings.null_count() > 0 || strings.is_empty() || !strings.value(0).is_empty() {
            return Err(damaged("strings"));
        }
        for i in 1..strings.len() {
            if core.strings.add(strings.value(i)) as usize != i {
                return Err(damaged("strings repeat"));
            }
        }
        self.strings = core.strings.len();

        let uuids = self.child("object_uuid")?;
        let uuids = uuids
            .as_any()
            .downcast_ref::<FixedSizeBinaryArray>()
            .filter(|u| u.value_length() == 16)
            .ok_or_else(|| damaged("object_uuid"))?;
        let names = self.strings_of("object_name")?;
        if uuids.len() != names.len() {
            return Err(damaged("object keys"));
        }
        for i in 0..names.len() {
            let key = if names.is_null(i) {
                let mut u = [0; 16];
                u.copy_from_slice(uuids.value(i));
                Ok(u)
            } else {
                Err(names.value(i))
            };
            if core.ids.add_key(key).index() != i {
                return Err(damaged("objects repeat"));
            }
        }
        self.objects = count(core.ids.len(), "objects")?;
        let mut forgotten = hashbrown::HashSet::new();
        let mut f = self.prim::<UInt32Type>("forgotten")?;
        for o in f.take(f.v.len())?.to_vec() {
            forgotten.insert(self.object(o)?);
        }

        let mut kind = self.prim::<UInt8Type>("table_kind")?;
        let mut rows = self.prim::<UInt32Type>("table_rows")?;
        let n = kind.v.len();
        if rows.v.len() != n {
            return Err(damaged("tables"));
        }
        let compounds: Vec<u32> = (0..n)
            .filter(|i| kind.v[*i] == 1)
            .map(|i| rows.v[i])
            .collect();
        // each row of a compound is a value somewhere, so the rows cannot outnumber the values
        let values = self.child("cell_tag")?.len() + self.child("extra_tag")?.len();
        if compounds.iter().map(|r| *r as usize).sum::<usize>() > values {
            return Err(damaged("more compounds than values"));
        }
        let instances = self.strings_of("instance_name")?;
        self.instances = count(instances.len(), "instances")?;

        let mut instance = self.prim::<UInt32Type>("table_instance")?;
        let mut class = self.prim::<UInt32Type>("table_class")?;
        let mut class_iri = self.prim::<UInt32Type>("table_class_iri")?;
        let mut cols = self.prim::<UInt32Type>("table_cols")?;
        let mut undeclared = self.prim::<UInt32Type>("table_undeclared")?;
        let mut objects = self.prim::<UInt32Type>("objects")?;
        let mut spelling = self.prim::<UInt8Type>("spelling")?;
        let mut col_property = self.prim::<UInt32Type>("col_property")?;
        let mut col_kind = self.prim::<UInt8Type>("col_kind")?;
        let mut col_len = self.prim::<UInt32Type>("col_len")?;
        let mut col_present = self.prim::<UInt32Type>("col_present")?;
        let mut col_extra = self.prim::<UInt32Type>("col_extra")?;
        let mut col_source = self.prim::<UInt32Type>("col_source")?;
        let mut floats = self.prim::<Float64Type>("floats")?;
        let mut integers = self.prim::<Int64Type>("integers")?;
        let mut booleans = self.bools("booleans")?;
        let mut numbers = self.prim::<UInt32Type>("numbers")?;
        let mut cells = self.cells("cell")?;
        let mut present = self.prim::<UInt64Type>("present")?;
        let mut extra_row = self.prim::<UInt32Type>("extra_row")?;
        let mut extra = self.cells("extra")?;
        let mut source_row = self.prim::<UInt32Type>("source_row")?;
        let mut source_text = self.prim::<UInt32Type>("source_text")?;
        let mut stmts = self.stmts("stmt")?;
        let classes = count(profiles.classes().len(), "classes")?;

        for _ in 0..n {
            let k = kind.one()?;
            let row_count = rows.one()?;
            let c = class.one()?;
            let c = match c {
                NONE => None,
                c if c < classes => Some(ClassId::from_index(c)),
                _ => return Err(damaged("class out of range")),
            };
            let mut tab = Tab::new(c, self.string(class_iri.one()?)?);
            tab.instance = instance.one()?;
            if tab.instance >= self.instances {
                return Err(damaged("instance out of range"));
            }
            tab.rows = row_count;
            if k == 0 {
                for o in objects.take(row_count as usize)?.to_vec() {
                    tab.objects.push(self.object(o)?);
                }
                for s in spelling.take(row_count as usize)? {
                    tab.spelling.push(match s {
                        0 => Spelling::Id,
                        1 => Spelling::AboutFragment,
                        2 => Spelling::AboutUrn,
                        3 => Spelling::AboutIri,
                        _ => return Err(damaged("spelling")),
                    });
                }
            } else if k != 1 {
                return Err(damaged("table kind"));
            }
            for _ in 0..cols.one()? {
                let property = self.property(col_property.one()?)?;
                let mut values = Values::new(property, profiles);
                if values_kind(&values) != col_kind.one()? {
                    return Err(damaged("column of another type"));
                }
                let len = col_len.one()? as usize;
                if len > row_count as usize {
                    return Err(damaged("column longer than its table"));
                }
                match &mut values {
                    Values::Float(v) => *v = floats.take(len)?.to_vec(),
                    Values::Integer(v) => *v = integers.take(len)?.to_vec(),
                    Values::Boolean(v) => *v = booleans.take(len)?.to_vec(),
                    Values::Literal(v, _) => {
                        for l in numbers.take(len)?.to_vec() {
                            v.push(self.literal(l)?);
                        }
                    }
                    Values::Object(v) => {
                        for o in numbers.take(len)?.to_vec() {
                            v.push(if o == NONE {
                                ObjectId::NONE
                            } else {
                                self.object(o)?
                            });
                        }
                    }
                    Values::Text(v) => {
                        for s in numbers.take(len)?.to_vec() {
                            v.push(self.string(s)?);
                        }
                    }
                    Values::Cells(v) => {
                        for _ in 0..len {
                            v.push(self.cell(&mut cells, &compounds)?);
                        }
                    }
                }
                let words = col_present.one()? as usize;
                if words > (row_count as usize).div_ceil(64) {
                    return Err(damaged("validity longer than its table"));
                }
                let bits = present.take(words)?.to_vec();
                let mut col = Col {
                    property,
                    values,
                    present: bits,
                    extra: vec![],
                    source: vec![],
                };
                for _ in 0..col_extra.one()? {
                    let row = extra_row.one()?;
                    let cell = self.cell(&mut extra, &compounds)?;
                    if row >= row_count {
                        return Err(damaged("value out of its table"));
                    }
                    col.extra.push((row, cell));
                }
                for _ in 0..col_source.one()? {
                    let (row, text) = (source_row.one()?, source_text.one()?);
                    if row >= row_count {
                        return Err(damaged("value out of its table"));
                    }
                    col.source.push((row, self.string(text)?));
                }
                tab.cols.push(col);
            }
            for _ in 0..undeclared.one()? {
                let (row, s) = self.stmt(&mut stmts, 0)?;
                if row >= row_count {
                    return Err(damaged("statement out of its table"));
                }
                tab.undeclared.push((row, s));
            }
            tab.finish();
            if k == 0 {
                core.tables.push(tab);
            } else {
                core.compounds.push(tab);
            }
        }
        for seq_done in [
            kind.done(),
            rows.done(),
            instance.done(),
            class.done(),
            class_iri.done(),
            cols.done(),
            undeclared.done(),
            objects.done(),
            spelling.done(),
            col_property.done(),
            col_kind.done(),
            col_len.done(),
            col_present.done(),
            col_extra.done(),
            col_source.done(),
            floats.done(),
            integers.done(),
            booleans.done(),
            numbers.done(),
            cells.tag.done(),
            cells.a.done(),
            cells.b.done(),
            present.done(),
            extra_row.done(),
            extra.tag.done(),
            extra.a.done(),
            extra.b.done(),
            source_row.done(),
            source_text.done(),
            stmts.row.done(),
            stmts.predicate.done(),
            stmts.kind.done(),
            stmts.a.done(),
            stmts.b.done(),
            stmts.c.done(),
        ] {
            seq_done?;
        }

        let instance_data = self.instances_data(&instances)?;
        Ok((core, instance_data, forgotten))
    }

    fn instances_data(&self, names: &StringArray) -> Result<Vec<InstanceData>, BinaryError> {
        let model = self.strings_of("instance_model")?;
        let base = self.strings_of("instance_base")?;
        let mut urn = self.bools("instance_urn")?;
        let mut changed = self.bools("instance_changed")?;
        let mut published = self.bools("instance_published")?;
        let mut profile_count = self.prim::<UInt32Type>("instance_profiles")?;
        let mut profile = self.prim::<UInt32Type>("profile")?;
        let mut prefix_count = self.prim::<UInt32Type>("instance_prefixes")?;
        let mut alias_count = self.prim::<UInt32Type>("instance_aliases")?;
        let prefix = self.strings_of("prefix")?;
        let namespace = self.strings_of("namespace")?;
        let mut earlier = self.prim::<UInt32Type>("instance_earlier")?;
        let mut shared = self.prim::<UInt32Type>("instance_shared")?;
        let other = self.strings_of("other_model")?;
        let mut header = self.prim::<UInt32Type>("instance_header")?;
        let mut stmts = self.stmts("header")?;
        let n = names.len();
        if names.null_count() > 0
            || model.len() != n
            || base.len() != n
            || prefix.len() != namespace.len()
            || prefix.null_count() + namespace.null_count() + other.null_count() > 0
        {
            return Err(damaged("instances"));
        }
        let profiles = count(self.profiles.profiles().len(), "profiles")?;
        let mut next_prefix = 0;
        let mut others = other.iter().flatten();
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let text = |a: &StringArray| (!a.is_null(i)).then(|| a.value(i).to_owned());
            let mut info = InstanceInfo {
                name: names.value(i).to_owned(),
                model: text(&model),
                base: text(&base),
                urn_references: urn.one()?,
                ..InstanceInfo::default()
            };
            for p in profile.take(profile_count.one()? as usize)? {
                if *p >= profiles {
                    return Err(damaged("profile out of range"));
                }
                info.profiles.push(ProfileId::from_index(*p));
            }
            for aliases in [false, true] {
                let n = if aliases {
                    &mut alias_count
                } else {
                    &mut prefix_count
                }
                .one()?;
                for _ in 0..n {
                    if next_prefix >= prefix.len() {
                        return Err(damaged("prefixes"));
                    }
                    let pair = (
                        prefix.value(next_prefix).to_owned(),
                        namespace.value(next_prefix).to_owned(),
                    );
                    if aliases {
                        &mut info.aliases
                    } else {
                        &mut info.prefixes
                    }
                    .push(pair);
                    next_prefix += 1;
                }
            }
            for (n, ids) in [
                (earlier.one()?, &mut info.earlier),
                (shared.one()?, &mut info.shared),
            ] {
                for _ in 0..n {
                    let id = others.next().ok_or_else(|| damaged("models"))?;
                    ids.push(id.to_owned());
                }
            }
            let mut h = vec![];
            for _ in 0..header.one()? {
                h.push(self.stmt(&mut stmts, 0)?.1);
            }
            out.push(InstanceData {
                info,
                header: h,
                state: FileState {
                    changed: changed.one()?,
                    published: published.one()?,
                    removed: false,
                },
            });
        }
        for d in [
            urn.done(),
            changed.done(),
            published.done(),
            profile_count.done(),
            profile.done(),
            prefix_count.done(),
            alias_count.done(),
            header.done(),
            stmts.row.done(),
            stmts.predicate.done(),
            stmts.kind.done(),
            stmts.a.done(),
            stmts.b.done(),
            stmts.c.done(),
        ] {
            d?;
        }
        if next_prefix != prefix.len() {
            return Err(damaged("prefixes"));
        }
        Ok(out)
    }
}
