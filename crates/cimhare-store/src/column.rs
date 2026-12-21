// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
use crate::core::{Cell, Col, Tab, Values, of_row};
use crate::{Dataset, Fragment, Instance, InstanceId, ObjectId, Value};
use cimhare_meta::{Class, ClassId, LiteralId, PropertyId};
use std::fmt;

/// All fragments of exactly one class in one instance. Subclasses have their own tables.
#[derive(Clone, Copy)]
pub struct Table<'d> {
    pub(crate) ds: &'d Dataset,
    pub(crate) at: u32,
    pub(crate) tab: &'d Tab,
    pub(crate) class: ClassId,
}

impl fmt::Debug for Table<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Table({} in {:?}, {} rows)",
            self.class().local_name(),
            self.instance(),
            self.tab.rows
        )
    }
}

impl<'d> Table<'d> {
    /// The instance.
    pub fn instance(self) -> Instance<'d> {
        Instance {
            ds: self.ds,
            id: InstanceId(self.tab.instance),
        }
    }
    /// The class.
    pub fn class(self) -> Class<'d> {
        self.ds.profiles.class(self.class)
    }
    /// The object of each row.
    pub fn objects(self) -> &'d [ObjectId] {
        &self.tab.objects
    }
    /// One fragment.
    ///
    /// # Panics
    /// If `row` is out of range.
    pub fn fragment(self, row: usize) -> Fragment<'d> {
        assert!(row < self.tab.objects.len(), "row {row} out of range");
        Fragment {
            ds: self.ds,
            table: self.at,
            row: row as u32,
        }
    }
    /// The column of an attribute, or of an end written in this instance. `None` if no row has it.
    pub fn column(self, property: PropertyId) -> Option<Column<'d>> {
        self.columns().find(|c| c.property() == property)
    }
    /// Columns that have at least one value.
    pub fn columns(self) -> impl Iterator<Item = Column<'d>> {
        self.tab
            .cols
            .iter()
            .filter(|c| !c.is_empty())
            .map(move |col| Column {
                ds: self.ds,
                col,
                rows: self.tab.rows,
            })
    }
}

/// One property for all rows of a [`Table`].
#[derive(Clone, Copy)]
pub struct Column<'d> {
    ds: &'d Dataset,
    col: &'d Col,
    rows: u32,
}

impl fmt::Debug for Column<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Column({:?}, {} rows)", self.property(), self.rows)
    }
}

impl<'d> Column<'d> {
    /// The attribute or end.
    pub fn property(self) -> PropertyId {
        self.col.property
    }
    /// The values, one per row.
    pub fn data(self) -> ColumnData<'d> {
        match &self.col.values {
            Values::Float(v) => ColumnData::Float(v),
            Values::Integer(v) => ColumnData::Integer(v),
            Values::Boolean(v) => ColumnData::Boolean(v),
            Values::Literal(v, _) => ColumnData::Literal(v),
            Values::Object(v) => ColumnData::Object(v),
            Values::Text(v) => {
                let (offsets, bytes) = self.ds.core.strings.raw();
                ColumnData::Text {
                    indices: v,
                    strings: Strings { offsets, bytes },
                }
            }
            Values::Cells(_) => ColumnData::Other,
        }
    }
    /// Bit `row % 64` of word `row / 64` is set if the row has a valid value, as in an Arrow
    /// validity bitmap. Rows without one contain an arbitrary value in [`data`](Self::data).
    pub fn validity(self) -> &'d [u64] {
        &self.col.present
    }
    /// Text of an integer or boolean that is not written the usual way, such as `007`. `None` for
    /// all other values. Only the first value of a row has it.
    pub fn source_text(self, row: usize) -> Option<&'d str> {
        let row = u32::try_from(row).ok()?;
        of_row(&self.col.source, row)
            .first()
            .map(|(_, s)| self.ds.core.strings.get(*s))
    }
    /// Whether every row has a valid value.
    pub fn is_full(self) -> bool {
        self.col.present.iter().map(|w| w.count_ones()).sum::<u32>() == self.rows
    }
    /// Values that do not fit one per row: second and further values of a row, and
    /// [`Value::Invalid`]. Usually empty. Not used for ends.
    pub fn extra_values(self) -> impl Iterator<Item = (usize, Value<'d>)> {
        self.col
            .extra
            .iter()
            .filter(|(_, c)| !matches!(c, Cell::Object(_)))
            .map(move |(r, c)| (*r as usize, self.ds.value(*c)))
    }
    /// Second and further references of a row. Usually empty.
    pub fn extra_references(self) -> impl Iterator<Item = (usize, ObjectId)> + 'd {
        self.col.extra.iter().filter_map(|(r, c)| match c {
            Cell::Object(o) => Some((*r as usize, *o)),
            _ => None,
        })
    }
}

/// Values of a [`Column`], borrowed from the store.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum ColumnData<'d> {
    /// `Float` and `Decimal`.
    Float(&'d [f64]),
    /// `Integer`.
    Integer(&'d [i64]),
    /// `Boolean`, one byte each as in NumPy. Arrow needs a packed copy.
    Boolean(&'d [bool]),
    /// Enumeration literals.
    Literal(&'d [LiteralId]),
    /// References.
    Object(&'d [ObjectId]),
    /// Text: index into a list of distinct strings, as in an Arrow dictionary array.
    Text {
        /// Index into `strings`, per row.
        indices: &'d [u32],
        /// Strings of the whole dataset.
        strings: Strings<'d>,
    },
    /// Compounds and text with language have no flat form; read them by row.
    Other,
}

/// Distinct strings of a dataset, in the layout of an Arrow string array.
#[derive(Clone, Copy, Debug)]
pub struct Strings<'d> {
    /// String `i` is `bytes[offsets[i]..offsets[i + 1]]`.
    pub offsets: &'d [u32],
    /// UTF-8.
    pub bytes: &'d [u8],
}
