// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Tables and columns, shared by the builder of one instance and the finished dataset.

use crate::identity::{Identity, Interner};
use crate::{ObjectId, Spelling, StatementValue};
use cimhare_meta::{ClassId, Datatype, LiteralId, Primitive, ProfileSet, PropertyId};

impl ObjectId {
    /// Filler for empty cells.
    pub(crate) const NONE: ObjectId = ObjectId(u32::MAX);
}

/// One stored value. Numbers without a name are indexes of interned strings.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) enum Cell {
    #[default]
    Empty,
    Float(f64),
    Integer(i64),
    Boolean(bool),
    Text(u32),
    Lang(u32, u32),
    Literal(LiteralId),
    Invalid(u32),
    Compound {
        table: u32,
        row: u32,
    },
    Object(ObjectId),
}

#[derive(Clone)]
pub(crate) enum Values {
    Float(Vec<f64>),
    Integer(Vec<i64>),
    Boolean(Vec<bool>),
    /// With the filler for empty cells.
    Literal(Vec<LiteralId>, LiteralId),
    Object(Vec<ObjectId>),
    Text(Vec<u32>),
    Cells(Vec<Cell>),
}

/// Writes `x` at `row`, filling the gap before it.
fn put<T: Clone>(v: &mut Vec<T>, row: usize, x: T, filler: T) {
    if v.len() <= row {
        v.resize(row, filler);
        v.push(x);
    } else {
        v[row] = x;
    }
}

impl Values {
    pub(crate) fn new(property: PropertyId, profiles: &ProfileSet) -> Values {
        let PropertyId::Attribute(a) = property else {
            return Values::Object(vec![]);
        };
        match profiles.attribute(a).datatype() {
            Datatype::Primitive(p) => match p {
                Primitive::Float | Primitive::Decimal => Values::Float(vec![]),
                Primitive::Integer => Values::Integer(vec![]),
                Primitive::Boolean => Values::Boolean(vec![]),
                Primitive::LangString => Values::Cells(vec![]),
                _ => Values::Text(vec![]),
            },
            Datatype::Enumeration(e) => match profiles.enumeration(e).literals().next() {
                Some(l) => Values::Literal(vec![], l.id()),
                None => Values::Cells(vec![]),
            },
            Datatype::Compound(_) => Values::Cells(vec![]),
        }
    }
    /// Stores the value, or returns `false` if it is not of this type.
    fn put(&mut self, row: usize, cell: Cell) -> bool {
        match (self, cell) {
            (Values::Float(v), Cell::Float(x)) => put(v, row, x, f64::NAN),
            (Values::Integer(v), Cell::Integer(x)) => put(v, row, x, 0),
            (Values::Boolean(v), Cell::Boolean(x)) => put(v, row, x, false),
            (Values::Literal(v, filler), Cell::Literal(x)) => put(v, row, x, *filler),
            (Values::Object(v), Cell::Object(x)) => put(v, row, x, ObjectId::NONE),
            (Values::Text(v), Cell::Text(x)) => put(v, row, x, 0),
            (Values::Cells(_), Cell::Invalid(_) | Cell::Empty) => return false,
            (Values::Cells(v), x) => put(v, row, x, Cell::Empty),
            _ => return false,
        }
        true
    }
    fn get(&self, row: usize) -> Cell {
        match self {
            Values::Float(v) => Cell::Float(v[row]),
            Values::Integer(v) => Cell::Integer(v[row]),
            Values::Boolean(v) => Cell::Boolean(v[row]),
            Values::Literal(v, _) => Cell::Literal(v[row]),
            Values::Object(v) => Cell::Object(v[row]),
            Values::Text(v) => Cell::Text(v[row]),
            Values::Cells(v) => v[row],
        }
    }
    /// Gives all columns of a table the same length.
    fn fit(&mut self, rows: usize) {
        fn f<T: Clone>(v: &mut Vec<T>, rows: usize, filler: T) {
            v.resize(rows, filler);
            v.shrink_to_fit();
        }
        match self {
            Values::Float(v) => f(v, rows, f64::NAN),
            Values::Integer(v) => f(v, rows, 0),
            Values::Boolean(v) => f(v, rows, false),
            Values::Literal(v, filler) => f(v, rows, *filler),
            Values::Object(v) => f(v, rows, ObjectId::NONE),
            Values::Text(v) => f(v, rows, 0),
            Values::Cells(v) => f(v, rows, Cell::Empty),
        }
    }
}

/// Runs the same code on the list of any type, with its filler.
macro_rules! each {
    ($values:expr_2021, $v:ident, $filler:ident => $do:expr_2021) => {
        match $values {
            Values::Float($v) => {
                let $filler = f64::NAN;
                $do
            }
            Values::Integer($v) => {
                let $filler = 0;
                $do
            }
            Values::Boolean($v) => {
                let $filler = false;
                $do
            }
            Values::Literal($v, f) => {
                let $filler = *f;
                $do
            }
            Values::Object($v) => {
                let $filler = ObjectId::NONE;
                $do
            }
            Values::Text($v) => {
                let $filler = 0;
                $do
            }
            Values::Cells($v) => {
                let $filler = Cell::Empty;
                $do
            }
        }
    };
}

/// Removes the entries at `gone`, which is sorted.
fn remove_at<T: Copy>(v: &mut Vec<T>, gone: &[u32]) {
    let Some(first) = gone.first() else { return };
    let first = *first as usize;
    let (mut to, mut next) = (first, 0);
    for from in first..v.len() {
        if gone.get(next).is_some_and(|g| *g as usize == from) {
            next += 1;
        } else {
            v[to] = v[from];
            to += 1;
        }
    }
    v.truncate(to);
}
/// Undoes [`remove_at`], with fillers.
fn insert_at<T: Copy>(v: &mut Vec<T>, at: &[u32], filler: T) {
    let mut from = v.len();
    let mut left = at.len();
    v.resize(from + left, filler);
    for to in (0..v.len()).rev() {
        if left == 0 {
            break;
        }
        if at[left - 1] as usize == to {
            v[to] = filler;
            left -= 1;
        } else {
            from -= 1;
            v[to] = v[from];
        }
    }
}
/// New numbers for the rows of a sorted list, after [`remove_at`].
fn shift_down<T>(v: &mut [(u32, T)], gone: &[u32]) {
    for x in v {
        x.0 -= gone.partition_point(|g| *g < x.0) as u32;
    }
}
/// New numbers for the rows of a sorted list, after [`insert_at`].
fn shift_up<T>(v: &mut [(u32, T)], at: &[u32]) {
    let mut n = 0;
    for x in v {
        while at.get(n).is_some_and(|a| *a <= x.0 + n as u32) {
            n += 1;
        }
        x.0 += n as u32;
    }
}
/// Takes the part of a row-sorted list that belongs to `row`.
fn take_row<T>(v: &mut Vec<(u32, T)>, row: u32) -> Vec<T> {
    let start = v.partition_point(|x| x.0 < row);
    let n = v[start..].partition_point(|x| x.0 == row);
    if n == 0 {
        return vec![];
    }
    v.drain(start..start + n).map(|x| x.1).collect()
}
fn put_row<T>(v: &mut Vec<(u32, T)>, row: u32, new: Vec<T>) {
    if !new.is_empty() {
        let at = v.partition_point(|x| x.0 <= row);
        v.splice(at..at, new.into_iter().map(|x| (row, x)));
    }
}

/// Everything a column has for one row.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct RowCells {
    first: Option<Cell>,
    extra: Vec<Cell>,
    source: Option<u32>,
}
impl RowCells {
    pub fn one(cell: Cell) -> Self {
        RowCells {
            first: Some(cell),
            ..RowCells::default()
        }
    }
    pub fn references(to: impl IntoIterator<Item = ObjectId>) -> Self {
        let mut cells = to.into_iter().map(Cell::Object);
        RowCells {
            first: cells.next(),
            extra: cells.collect(),
            source: None,
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = Cell> + '_ {
        self.first.iter().chain(&self.extra).copied()
    }
    /// The source text of the first value, see [`Col::source`].
    pub fn source(&self) -> Option<u32> {
        self.source
    }
    pub fn with_source(self, source: Option<u32>) -> Self {
        RowCells { source, ..self }
    }
    pub fn from_cells(cells: Vec<Cell>) -> Self {
        let mut all = cells.into_iter();
        RowCells {
            first: all.next(),
            extra: all.collect(),
            source: None,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Col {
    pub property: PropertyId,
    pub values: Values,
    /// Bit set of the rows that have a value in `values`.
    pub present: Vec<u64>,
    /// Values that are not in `values`: more than one in a row, or not of the column type.
    /// Sorted by row once the table is finished.
    pub extra: Vec<(u32, Cell)>,
    /// Source text of integers and booleans that are not written the usual way, such as `007`.
    pub source: Vec<(u32, u32)>,
}

/// The part of a row-sorted list that belongs to `row`.
pub(crate) fn of_row<T>(v: &[(u32, T)], row: u32) -> &[(u32, T)] {
    let start = v.partition_point(|x| x.0 < row);
    let n = v[start..].partition_point(|x| x.0 == row);
    &v[start..start + n]
}

impl Col {
    pub fn has(&self, row: u32) -> bool {
        self.present
            .get(row as usize / 64)
            .is_some_and(|w| w >> (row % 64) & 1 == 1)
    }
    pub fn is_empty(&self) -> bool {
        self.extra.is_empty() && self.present.iter().all(|w| *w == 0)
    }
    /// Returns `true` if the value is the first of its row.
    pub fn push(&mut self, row: u32, cell: Cell) -> bool {
        if self.has(row) || !self.values.put(row as usize, cell) {
            self.extra.push((row, cell));
            return false;
        }
        let word = row as usize / 64;
        if self.present.len() <= word {
            self.present.resize(word + 1, 0);
        }
        self.present[word] |= 1 << (row % 64);
        true
    }
    /// Number of different values of the row that was filled last. Works before the table is finished.
    pub fn count_last(&self, row: u32) -> usize {
        let extra = self.extra.iter().rev().take_while(|e| e.0 == row);
        let extra: Vec<Cell> = extra.map(|e| e.1).collect();
        if extra.is_empty() {
            return 1;
        }
        let first = self.has(row).then(|| self.values.get(row as usize));
        let all: Vec<Cell> = extra.into_iter().rev().chain(first).collect();
        let is_new = |n: &usize| !all[..*n].contains(&all[*n]);
        (0..all.len()).filter(is_new).count()
    }
    /// Replaces all values of a row and returns the old ones. Needs a finished table, and values of
    /// the column type or what an earlier call returned.
    pub fn replace(&mut self, row: u32, new: RowCells) -> RowCells {
        let old = RowCells {
            first: self.has(row).then(|| self.values.get(row as usize)),
            extra: take_row(&mut self.extra, row),
            source: take_row(&mut self.source, row).pop(),
        };
        self.set_bit(row, false);
        // `each_reference` does not look at the validity
        each!(&mut self.values, v, filler => v[row as usize] = filler);
        let mut extra = new.extra;
        if let Some(cell) = new.first {
            if self.values.put(row as usize, cell) {
                self.set_bit(row, true);
            } else {
                extra.insert(0, cell);
            }
        }
        put_row(&mut self.extra, row, extra);
        put_row(&mut self.source, row, new.source.into_iter().collect());
        old
    }
    fn set_bit(&mut self, row: u32, on: bool) {
        let bit = 1 << (row % 64);
        let word = &mut self.present[row as usize / 64];
        *word = if on { *word | bit } else { *word & !bit };
    }
    fn resize(&mut self, rows: u32) {
        each!(&mut self.values, v, filler => v.resize(rows as usize, filler));
        self.present.resize((rows as usize).div_ceil(64), 0);
    }
    /// Applies `f` to the validity as one flag per row.
    fn flags(&mut self, rows: u32, f: impl FnOnce(&mut Vec<bool>)) {
        let mut flags: Vec<bool> = (0..rows).map(|r| self.has(r)).collect();
        f(&mut flags);
        self.present.clear();
        self.present.resize(flags.len().div_ceil(64), 0);
        for (r, _) in (0..).zip(&flags).filter(|(_, on)| **on) {
            self.set_bit(r, true);
        }
    }
    pub fn cells(&self, row: u32) -> impl Iterator<Item = Cell> + '_ {
        let first = self.has(row).then(|| self.values.get(row as usize));
        first
            .into_iter()
            .chain(of_row(&self.extra, row).iter().map(|e| e.1))
    }
    /// Everything in a row of a finished table.
    pub fn row(&self, row: u32) -> RowCells {
        RowCells {
            first: self.has(row).then(|| self.values.get(row as usize)),
            extra: of_row(&self.extra, row).iter().map(|e| e.1).collect(),
            source: of_row(&self.source, row).first().map(|s| s.1),
        }
    }
    fn finish(&mut self, rows: u32) {
        self.values.fit(rows as usize);
        self.present.resize((rows as usize).div_ceil(64), 0);
        self.present.shrink_to_fit();
        self.extra.sort_by_key(|e| e.0);
        self.extra.shrink_to_fit();
        self.source.sort_by_key(|e| e.0);
        self.source.shrink_to_fit();
    }
}

/// Undeclared or header property. Text is interned.
#[derive(Clone, Debug)]
pub(crate) struct Stmt {
    pub predicate: u32,
    pub value: StmtValue,
}
#[derive(Clone, Debug)]
pub(crate) enum StmtValue {
    Object(ObjectId),
    Iri(u32),
    Text(u32, Option<u32>, Option<u32>),
    Nested(Vec<Stmt>),
}

/// All fragments of one class in one instance, or the compound values of one class.
#[derive(Clone, Default)]
pub(crate) struct Tab {
    pub instance: u32,
    /// `None` if the profile set does not have the class.
    pub class: Option<ClassId>,
    /// Class IRI if `class` is `None`.
    pub class_iri: u32,
    pub rows: u32,
    /// Empty for compounds.
    pub objects: Vec<ObjectId>,
    pub spelling: Vec<Spelling>,
    pub cols: Vec<Col>,
    /// Sorted by row once finished.
    pub undeclared: Vec<(u32, Stmt)>,
    /// Where the next column is expected: objects usually list properties in the same order.
    next: usize,
}

impl Tab {
    pub fn new(class: Option<ClassId>, class_iri: u32) -> Tab {
        Tab {
            class,
            class_iri,
            ..Tab::default()
        }
    }
    pub fn add_row(&mut self) -> u32 {
        self.next = 0;
        self.rows += 1;
        self.rows - 1
    }
    pub fn col(&self, property: PropertyId) -> Option<&Col> {
        self.cols.iter().find(|c| c.property == property)
    }
    pub fn col_mut(&mut self, property: PropertyId, profiles: &ProfileSet) -> &mut Col {
        let at = if self
            .cols
            .get(self.next)
            .is_some_and(|c| c.property == property)
        {
            self.next
        } else {
            self.cols
                .iter()
                .position(|c| c.property == property)
                .unwrap_or_else(|| {
                    self.cols.push(Col {
                        property,
                        values: Values::new(property, profiles),
                        present: vec![],
                        extra: vec![],
                        source: vec![],
                    });
                    self.cols.len() - 1
                })
        };
        self.next = at + 1;
        &mut self.cols[at]
    }
    /// Adds a row without values to a finished table.
    pub fn push_row(&mut self, object: ObjectId, spelling: Spelling) -> u32 {
        self.objects.push(object);
        self.spelling.push(spelling);
        self.rows += 1;
        self.cols.iter_mut().for_each(|c| c.resize(self.rows));
        self.rows - 1
    }
    /// Removes the last row, which has no values.
    pub fn pop_row(&mut self) {
        self.objects.pop();
        self.spelling.pop();
        self.rows -= 1;
        self.cols.iter_mut().for_each(|c| c.resize(self.rows));
    }
    /// Removes rows without values. `gone` is sorted. Returns how they were spelled.
    pub fn remove_rows(&mut self, gone: &[u32]) -> Vec<Spelling> {
        let spelling = gone
            .iter()
            .filter_map(|r| self.spelling.get(*r as usize).copied())
            .collect();
        remove_at(&mut self.objects, gone);
        remove_at(&mut self.spelling, gone);
        shift_down(&mut self.undeclared, gone);
        for c in &mut self.cols {
            each!(&mut c.values, v, _filler => remove_at(v, gone));
            c.flags(self.rows, |v| remove_at(v, gone));
            shift_down(&mut c.extra, gone);
            shift_down(&mut c.source, gone);
        }
        self.rows -= gone.len() as u32;
        spelling
    }
    /// Undoes [`remove_rows`](Self::remove_rows). The rows have no object yet.
    pub fn insert_rows(&mut self, at: &[u32], spelling: &[Spelling]) {
        insert_at(&mut self.objects, at, ObjectId::NONE);
        insert_at(&mut self.spelling, at, Spelling::Id);
        for (r, s) in at.iter().zip(spelling) {
            self.spelling[*r as usize] = *s;
        }
        shift_up(&mut self.undeclared, at);
        for c in &mut self.cols {
            each!(&mut c.values, v, filler => insert_at(v, at, filler));
            c.flags(self.rows, |v| insert_at(v, at, false));
            shift_up(&mut c.extra, at);
            shift_up(&mut c.source, at);
        }
        self.rows += at.len() as u32;
    }
    pub fn take_undeclared(&mut self, row: u32) -> Vec<Stmt> {
        take_row(&mut self.undeclared, row)
    }
    pub fn put_undeclared(&mut self, row: u32, statements: Vec<Stmt>) {
        put_row(&mut self.undeclared, row, statements);
    }
    /// A column ready for [`Col::replace`] and reading, in a finished table.
    pub fn finished_col_mut(&mut self, property: PropertyId, profiles: &ProfileSet) -> &mut Col {
        let rows = self.rows;
        let c = self.col_mut(property, profiles);
        if c.present.is_empty() {
            c.finish(rows);
        }
        c
    }
    pub fn finish(&mut self) {
        self.objects.shrink_to_fit();
        self.spelling.shrink_to_fit();
        self.undeclared.sort_by_key(|u| u.0);
        self.undeclared.shrink_to_fit();
        for c in &mut self.cols {
            c.finish(self.rows);
        }
    }
}

#[derive(Default)]
pub(crate) struct Core {
    pub ids: Identity,
    pub strings: Interner,
    pub tables: Vec<Tab>,
    pub compounds: Vec<Tab>,
}

impl Core {
    pub fn statement(&mut self, predicate: &str, value: &StatementValue<'_>) -> Stmt {
        let predicate = self.strings.add(predicate);
        let value = match value {
            StatementValue::Object(o) => StmtValue::Object(*o),
            StatementValue::Iri(i) => StmtValue::Iri(self.strings.add(i)),
            StatementValue::Text {
                text,
                datatype,
                language,
            } => StmtValue::Text(
                self.strings.add(text),
                datatype.map(|d| self.strings.add(d)),
                language.map(|l| self.strings.add(l)),
            ),
            StatementValue::Nested(v) => StmtValue::Nested(
                v.iter()
                    .map(|s| self.statement(s.predicate, &s.value))
                    .collect(),
            ),
        };
        Stmt { predicate, value }
    }

    /// Adds the ids and strings of `part`.
    fn map(&mut self, part: &Core) -> Map {
        Map {
            objects: (0..part.ids.len() as u32)
                .map(|i| self.ids.intern_from(&part.ids, ObjectId(i)))
                .collect(),
            strings: (0..part.strings.len())
                .map(|i| self.strings.add(part.strings.get(i)))
                .collect(),
            compounds: self.compounds.len() as u32,
        }
    }
    /// For each table of compounds, which rows a value still refers to. Others are left by changes, as the
    /// journal can need them.
    pub fn used_compounds(&self) -> Vec<Vec<bool>> {
        let new = |t: &Tab| vec![false; t.rows as usize];
        let mut used: Vec<Vec<bool>> = self.compounds.iter().map(new).collect();
        let mut open = vec![];
        for c in self.tables.iter().flat_map(|t| &t.cols) {
            let own: &[Cell] = match &c.values {
                Values::Cells(v) => v,
                _ => &[],
            };
            open.extend(own.iter().chain(c.extra.iter().map(|e| &e.1)).copied());
        }
        while let Some(cell) = open.pop() {
            if let Cell::Compound { table, row } = cell
                && !std::mem::replace(&mut used[table as usize][row as usize], true)
            {
                let cols = &self.compounds[table as usize].cols;
                open.extend(cols.iter().flat_map(|c| c.cells(row)));
            }
        }
        used
    }
    /// Takes the ids, strings and compounds of `part`, and returns its tables, translated.
    pub fn absorb(&mut self, part: Core) -> Vec<Tab> {
        let map = self.map(&part);
        for mut t in part.compounds {
            map.table(&mut t);
            self.compounds.push(t);
        }
        let mut tables = part.tables;
        tables.iter_mut().for_each(|t| map.table(t));
        tables
    }

    /// Moves everything from `part` here, as instance `instance`. Returns its header, translated.
    pub fn merge(&mut self, part: Core, instance: u32, mut header: Vec<Stmt>) -> Vec<Stmt> {
        let map = if self.ids.len() == 0 && self.tables.is_empty() && self.strings.len() == 1 {
            // first part: take it as it is
            let (tables, compounds) = (std::mem::take(&mut self.tables), part.compounds);
            *self = Core {
                ids: part.ids,
                strings: part.strings,
                tables,
                compounds,
            };
            None
        } else {
            let map = self.map(&part);
            for mut t in part.compounds {
                map.table(&mut t);
                self.compounds.push(t);
            }
            Some(map)
        };
        for mut t in part.tables {
            t.instance = instance;
            if let Some(map) = &map {
                map.table(&mut t);
            }
            self.tables.push(t);
        }
        if let Some(map) = &map {
            header.iter_mut().for_each(|s| map.statement(s));
        }
        header
    }
}

/// From the ids of one instance to those of the dataset.
struct Map {
    objects: Vec<ObjectId>,
    strings: Vec<u32>,
    compounds: u32,
}
impl Map {
    fn string(&self, i: &mut u32) {
        *i = self.strings[*i as usize];
    }
    fn object(&self, o: &mut ObjectId) {
        if *o != ObjectId::NONE {
            *o = self.objects[o.index()];
        }
    }
    fn cell(&self, c: &mut Cell) {
        match c {
            Cell::Text(i) | Cell::Invalid(i) => self.string(i),
            Cell::Lang(a, b) => {
                self.string(a);
                self.string(b);
            }
            Cell::Compound { table, .. } => *table += self.compounds,
            Cell::Object(o) => self.object(o),
            Cell::Empty
            | Cell::Float(_)
            | Cell::Integer(_)
            | Cell::Boolean(_)
            | Cell::Literal(_) => {}
        }
    }
    fn statement(&self, s: &mut Stmt) {
        self.string(&mut s.predicate);
        match &mut s.value {
            StmtValue::Object(o) => self.object(o),
            StmtValue::Iri(i) => self.string(i),
            StmtValue::Text(t, d, l) => {
                self.string(t);
                d.iter_mut().chain(l).for_each(|i| self.string(i));
            }
            StmtValue::Nested(v) => v.iter_mut().for_each(|s| self.statement(s)),
        }
    }
    fn table(&self, t: &mut Tab) {
        self.string(&mut t.class_iri);
        t.objects.iter_mut().for_each(|o| self.object(o));
        t.undeclared.iter_mut().for_each(|(_, s)| self.statement(s));
        for c in &mut t.cols {
            match &mut c.values {
                Values::Object(v) => v.iter_mut().for_each(|o| self.object(o)),
                Values::Text(v) => v.iter_mut().for_each(|i| self.string(i)),
                Values::Cells(v) => v.iter_mut().for_each(|x| self.cell(x)),
                Values::Float(_)
                | Values::Integer(_)
                | Values::Boolean(_)
                | Values::Literal(..) => {}
            }
            c.extra.iter_mut().for_each(|(_, x)| self.cell(x));
            c.source.iter_mut().for_each(|(_, i)| self.string(i));
        }
    }
}

/// Parses text according to a datatype. The second result is `true` if an integer or boolean is
/// not written the usual way, so that its text has to be kept.
pub(crate) fn parse(
    text: &str,
    datatype: Datatype,
    profiles: &ProfileSet,
    strings: &mut Interner,
) -> (Cell, bool) {
    let t = text.trim_matches([' ', '\t', '\r', '\n']);
    let cell = match datatype {
        Datatype::Primitive(Primitive::Float | Primitive::Decimal) => float(t).map(Cell::Float),
        Datatype::Primitive(Primitive::Integer) => t.parse().ok().map(Cell::Integer),
        Datatype::Primitive(Primitive::Boolean) => match t {
            "true" | "1" => Some(Cell::Boolean(true)),
            "false" | "0" => Some(Cell::Boolean(false)),
            _ => None,
        },
        Datatype::Primitive(_) => Some(Cell::Text(strings.add(text))),
        Datatype::Enumeration(e) => profiles
            .literal_by_iri(t)
            .filter(|l| l.enumeration().id() == e)
            .map(|l| Cell::Literal(l.id())),
        Datatype::Compound(_) => None,
    };
    let odd = match cell {
        Some(Cell::Integer(i)) => text != i.to_string(),
        Some(Cell::Boolean(b)) => text != if b { "true" } else { "false" },
        _ => false,
    };
    (
        cell.unwrap_or_else(|| Cell::Invalid(strings.add(text))),
        odd,
    )
}

/// XML Schema spelling: Rust also accepts `inf`, `infinity` and `nan`.
fn float(t: &str) -> Option<f64> {
    match t {
        "INF" | "+INF" => Some(f64::INFINITY),
        "-INF" => Some(f64::NEG_INFINITY),
        "NaN" => Some(f64::NAN),
        _ if t
            .bytes()
            .any(|b| b.is_ascii_alphabetic() && !matches!(b, b'e' | b'E')) =>
        {
            None
        }
        _ => t.parse().ok(),
    }
}
