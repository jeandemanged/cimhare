// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Applies a difference: statements to take out of instances, and statements to put in.

use crate::core::{Cell, RowCells, Stmt, StmtValue, Tab};
use crate::edit::{Place, Transaction};
use crate::value::same_in_any_order;
use crate::{InstanceBuilder, InstanceId, ObjectId, Spelling, StatementValue, Value};
use cimhare_meta::{ClassId, ClassUsage, PropertyId};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

/// Where a difference does not fit the instances it is applied to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Misfit {
    /// What it is.
    pub kind: MisfitKind,
    /// IRI of the object.
    pub object: String,
    /// IRI of the property; `None` if it is about the object itself and its class.
    pub property: Option<String>,
    /// The value, or the class, that the difference removes or adds. Links are IRIs.
    pub value: Option<String>,
    /// What the instances have instead.
    pub found: Option<String>,
}

/// Kinds of [`Misfit`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum MisfitKind {
    /// The difference removes something that is not there, or changes an object that is not there.
    Missing,
    /// The difference adds a value where another one stays, and there can be only one.
    Occupied,
    /// The difference removes an object, but not everything that the instances say about it.
    Left,
}

impl fmt::Display for Misfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = self.property.as_deref().unwrap_or("class");
        let name = what.rsplit(['#', '/']).next().unwrap_or(what);
        let value = self.value.as_deref().unwrap_or("");
        let found = self.found.as_deref();
        write!(f, "{}: ", self.object)?;
        match (self.kind, &self.value) {
            (MisfitKind::Missing, None) => write!(f, "changed, but it is not in the model"),
            (MisfitKind::Missing, _) => {
                write!(f, "removes {name} {value:?}, but the model has ")?;
                match found {
                    Some(v) => write!(f, "{v:?}"),
                    None => write!(f, "none"),
                }
            }
            (MisfitKind::Occupied, _) => write!(
                f,
                "adds {name} {value:?}, but the model has {:?}",
                found.unwrap_or("")
            ),
            (MisfitKind::Left, _) => write!(
                f,
                "removed, but the model also has {name} {:?}",
                found.unwrap_or("")
            ),
        }
    }
}

/// Class that a difference gives to an object.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Class {
    /// None: `rdf:Description`, for an object that stays.
    Untold,
    Known(ClassId),
    /// IRI of a class that the profile set does not have.
    Unknown(u32),
}

/// What a difference says about an object.
struct Row {
    object: ObjectId,
    class: Class,
    spelling: Spelling,
    cells: Vec<(PropertyId, RowCells)>,
    statements: Vec<Stmt>,
}

fn rows(tables: Vec<Tab>) -> Vec<Row> {
    let mut out = vec![];
    for mut t in tables {
        let class = match (t.class, t.class_iri) {
            (Some(c), _) => Class::Known(c),
            (None, 0) => Class::Untold,
            (None, iri) => Class::Unknown(iri),
        };
        for row in 0..t.rows {
            let cells = t.cols.iter().map(|c| (c.property, c.row(row)));
            let cells = cells.filter(|c| c.1.iter().next().is_some()).collect();
            out.push(Row {
                object: t.objects[row as usize],
                class,
                spelling: t.spelling[row as usize],
                cells,
                statements: t.take_undeclared(row),
            });
        }
    }
    out
}

/// The values of a property while the difference is applied.
struct Pending {
    old: Vec<Cell>,
    now: Vec<Cell>,
    source: Option<u32>,
    /// Whether the values must be written even if they are the same, as the row is a new one.
    moved: bool,
}
/// The undeclared statements of an object while the difference is applied.
struct Loose {
    now: Vec<Stmt>,
    lost: Vec<Stmt>,
    changed: bool,
}

type Key = (ObjectId, InstanceId, PropertyId);

struct Patch<'t, 'd> {
    t: &'t mut Transaction<'d>,
    targets: &'t [InstanceId],
    cells: HashMap<Key, Pending>,
    /// In the order they were first needed, so that the journal is the same each time.
    order: Vec<Key>,
    statements: HashMap<(ObjectId, InstanceId), Loose>,
    statement_order: Vec<(ObjectId, InstanceId)>,
    /// Properties whose value was not the one to remove. A new one replaces it.
    unsure: HashSet<(ObjectId, PropertyId)>,
    /// The same for the predicates of undeclared statements.
    unsure_statements: HashSet<(ObjectId, u32)>,
    /// Classes that the difference takes out, also if it puts them in again.
    was: HashSet<(ObjectId, Class)>,
    misfits: Vec<Misfit>,
}

impl Patch<'_, '_> {
    fn same(&self, a: Cell, b: Cell) -> bool {
        match (a, b) {
            (Cell::Float(x), Cell::Float(y)) => x == y || x.is_nan() && y.is_nan(),
            (Cell::Compound { .. }, Cell::Compound { .. }) => {
                self.t.ds.value(a) == self.t.ds.value(b)
            }
            _ => a == b,
        }
    }
    fn text(&self, cell: Cell) -> String {
        if let Cell::Object(o) = cell {
            return self.t.ds.object_by_id(o).iri();
        }
        match self.t.ds.value(cell) {
            Value::Float(x) => x.to_string(),
            Value::Integer(x) => x.to_string(),
            Value::Boolean(x) => x.to_string(),
            Value::Text(t) | Value::Invalid(t) | Value::LangText { text: t, .. } => t.into(),
            Value::Literal(l) => self.t.ds.profiles.literal(l).iri().into(),
            Value::Compound(c) => {
                let all = c.values().map(|(a, v)| {
                    let name = self.t.ds.profiles.attribute(a).local_name();
                    format!("{name}: {v:?}")
                });
                all.collect::<Vec<_>>().join(", ")
            }
        }
    }
    fn statement_text(&self, s: &Stmt) -> String {
        match self.t.ds.statement(s).value {
            StatementValue::Object(o) => self.t.ds.object_by_id(o).iri(),
            StatementValue::Iri(i) => i.into(),
            StatementValue::Text { text, .. } => text.into(),
            nested @ StatementValue::Nested(_) => format!("{nested:?}"),
        }
    }
    fn misfit(
        &mut self,
        kind: MisfitKind,
        object: ObjectId,
        property: Option<String>,
        value: Option<String>,
        found: Option<String>,
    ) {
        let object = self.t.ds.object_by_id(object).iri();
        self.misfits.push(Misfit {
            kind,
            object,
            property,
            value,
            found,
        });
    }
    fn joined(&self, cells: &[Cell]) -> Option<String> {
        let all: Vec<_> = cells.iter().map(|c| self.text(*c)).collect();
        (!all.is_empty()).then(|| all.join(", "))
    }

    /// Fragments of the object in the targets.
    fn places(&self, object: ObjectId) -> Vec<(u32, u32)> {
        let all = self.t.ds.fragments_of(object).iter().copied();
        all.filter(|f| self.targets.contains(&self.instance_of(*f)))
            .collect()
    }
    fn instance_of(&self, place: (u32, u32)) -> InstanceId {
        InstanceId(self.t.ds.core.tables[place.0 as usize].instance)
    }
    fn class_of(&self, place: (u32, u32)) -> Class {
        let t = &self.t.ds.core.tables[place.0 as usize];
        match t.class {
            Some(c) => Class::Known(c),
            None => Class::Unknown(t.class_iri),
        }
    }
    fn class_text(&self, class: Class) -> Option<String> {
        match class {
            Class::Untold => None,
            Class::Known(c) => Some(self.t.ds.profiles.class(c).iri().into()),
            Class::Unknown(i) => Some(self.t.ds.core.strings.get(i).into()),
        }
    }
    fn rows_with(&self, (object, instance, property): Key) -> Vec<(u32, u32)> {
        let has = |f: &(u32, u32)| {
            let col = self.t.ds.core.tables[f.0 as usize].col(property);
            self.instance_of(*f) == instance && col.is_some_and(|c| c.cells(f.1).next().is_some())
        };
        self.places(object).into_iter().filter(has).collect()
    }
    fn pending(&mut self, key: Key) -> &mut Pending {
        if !self.cells.contains_key(&key) {
            let (mut old, mut source) = (vec![], None);
            for (table, row) in self.rows_with(key) {
                if let Some(c) = self.t.ds.core.tables[table as usize].col(key.2) {
                    let cells = c.row(row);
                    source = cells.source();
                    // a file can say it twice, with two classes
                    for c in cells.iter() {
                        if !old.iter().any(|o| self.same(*o, c)) {
                            old.push(c);
                        }
                    }
                }
            }
            self.order.push(key);
            let now = old.clone();
            let new = Pending {
                old,
                now,
                source,
                moved: false,
            };
            self.cells.insert(key, new);
        }
        self.cells.entry(key).or_insert_with(|| unreachable!())
    }
    fn loose(&mut self, object: ObjectId, instance: InstanceId) -> &mut Loose {
        let key = (object, instance);
        if !self.statements.contains_key(&key) {
            let mut now = vec![];
            for (table, row) in self.places(object) {
                if self.instance_of((table, row)) == instance {
                    let all = &self.t.ds.core.tables[table as usize].undeclared;
                    for (_, s) in crate::core::of_row(all, row) {
                        if !now.contains(s) {
                            now.push(s.clone());
                        }
                    }
                }
            }
            self.statement_order.push(key);
            let new = Loose {
                now,
                lost: vec![],
                changed: false,
            };
            self.statements.insert(key, new);
        }
        self.statements.entry(key).or_insert_with(|| unreachable!())
    }
    fn describing(&self, object: ObjectId) -> Vec<InstanceId> {
        let mut all: Vec<_> = self
            .places(object)
            .into_iter()
            .map(|p| self.instance_of(p))
            .collect();
        all.dedup();
        all
    }

    fn remove(&mut self, row: &Row) {
        let object = row.object;
        let here = self.describing(object);
        for (property, cells) in &row.cells {
            for cell in cells.iter() {
                let mut found = vec![];
                let mut done = false;
                // several files can say the same, but the difference says it once
                for &i in &here {
                    let p = self.pending((object, i, *property));
                    let (old, now) = (p.old.clone(), p.now.clone());
                    if let Some(at) = now.iter().position(|c| self.same(*c, cell)) {
                        let p = self.pending((object, i, *property));
                        p.now.remove(at);
                        p.source = None;
                        done = true;
                    } else {
                        // or it says it twice
                        done |= old.iter().any(|c| self.same(*c, cell));
                        found.extend(now);
                    }
                }
                if !done {
                    let name = self.t.name(*property);
                    let (value, found) = (self.text(cell), self.joined(&found));
                    self.unsure.insert((object, *property));
                    self.misfit(MisfitKind::Missing, object, Some(name), Some(value), found);
                }
            }
        }
        for s in &row.statements {
            let mut done = false;
            for &i in &here {
                let loose = self.loose(object, i);
                if let Some(at) = loose.now.iter().position(|x| x == s) {
                    let old = loose.now.remove(at);
                    loose.lost.push(old);
                    loose.changed = true;
                    done = true;
                } else {
                    done |= loose.lost.contains(s);
                }
            }
            if !done {
                let name = self.t.ds.core.strings.get(s.predicate).to_owned();
                let value = self.statement_text(s);
                let mut found = vec![];
                for &i in &here {
                    let now = self.loose(object, i).now.clone();
                    let same = now.iter().filter(|x| x.predicate == s.predicate);
                    found.extend(same.map(|x| self.statement_text(x)));
                }
                self.unsure_statements.insert((object, s.predicate));
                let found = (!found.is_empty()).then(|| found.join(", "));
                self.misfit(MisfitKind::Missing, object, Some(name), Some(value), found);
            }
        }
    }
    /// Gives the object another class where it has the class `from`. What it says stays.
    fn reclass(&mut self, object: ObjectId, from: Class, to: Class) {
        let (class, iri) = match to {
            Class::Known(c) => (Some(c), 0),
            Class::Unknown(i) => (None, i),
            Class::Untold => return,
        };
        // adding a row can move the tables, so the places are found again each time
        while let Some(place) = {
            let mut all = self.places(object).into_iter();
            all.find(|p| self.class_of(*p) == from)
        } {
            let i = self.instance_of(place);
            let table = &self.t.ds.core.tables[place.0 as usize];
            let spelling = table.spelling[place.1 as usize];
            let used = table.cols.iter();
            let used = used.filter(|c| c.cells(place.1).next().is_some());
            for p in used.map(|c| c.property).collect::<Vec<_>>() {
                self.pending((object, i, p)).moved = true;
            }
            self.loose(object, i).changed = true;
            let defines = match class {
                Some(c) => self.t.ds.instance(i).profiles().any(|p| p.defines(c)),
                None => spelling == Spelling::Id,
            };
            let (ds, log) = (&mut *self.t.ds, &mut self.t.log);
            ds.remove_fragment(log, place);
            let mut rest = self.places(object).into_iter();
            if rest.any(|p| self.instance_of(p) == i && self.class_of(p) == to) {
                continue;
            }
            let (ds, log) = (&mut *self.t.ds, &mut self.t.log);
            ds.add_any_fragment(log, (object, i, class), iri, spelling, defines);
        }
    }
    /// Removes the object from the targets.
    fn delete(&mut self, object: ObjectId) {
        for i in self.describing(object) {
            let mut properties = vec![];
            for (table, row) in self.places(object) {
                if self.instance_of((table, row)) == i {
                    let cols = &self.t.ds.core.tables[table as usize].cols;
                    let used = cols.iter().filter(|c| c.cells(row).next().is_some());
                    properties.extend(used.map(|c| c.property));
                }
            }
            // a file can describe it with two classes
            let mut seen = HashSet::new();
            properties.retain(|p| seen.insert(*p));
            for p in properties {
                let left = self.pending((object, i, p)).now.clone();
                self.cells.remove(&(object, i, p));
                if !left.is_empty() && !self.unsure.contains(&(object, p)) {
                    let (name, found) = (self.t.name(p), self.joined(&left));
                    self.misfit(MisfitKind::Left, object, Some(name), None, found);
                }
            }
            for s in self.loose(object, i).now.clone() {
                let name = self.t.ds.core.strings.get(s.predicate).to_owned();
                let found = self.statement_text(&s);
                self.misfit(MisfitKind::Left, object, Some(name), None, Some(found));
            }
            self.statements.remove(&(object, i));
        }
        for place in self.places(object) {
            self.t.ds.remove_fragment(&mut self.t.log, place);
        }
    }

    /// Where a new object of a class goes.
    fn target_for(&self, class: Class) -> InstanceId {
        let with = |f: &dyn Fn(ClassUsage) -> bool| {
            let Class::Known(c) = class else { return None };
            let mut all = self.targets.iter().copied();
            all.find(|i| {
                let mut used = self.t.ds.instance(*i).profiles();
                used.any(|p| p.class_usage(c).is_some_and(f))
            })
        };
        with(&|u| u == ClassUsage::Concrete)
            .or_else(|| with(&|u| u != ClassUsage::Abstract))
            .unwrap_or(self.targets[0])
    }
    /// Where a value goes that the targets do not have yet.
    fn target_of(&self, object: ObjectId, property: Option<PropertyId>) -> InstanceId {
        let here = self.describing(object);
        let defines = |i: &InstanceId| {
            let mut all = self.t.ds.object_by_id(object).fragments();
            all.any(|f| f.instance().id() == *i && f.defines())
        };
        // the file that defines the object first
        let mut all = self.targets.to_vec();
        if self.t.ds.object_by_id(object).class().is_none() {
            // another instance would not know its class
            all.retain(|i| here.contains(i));
        }
        all.sort_by_key(|i| (!defines(i), !here.contains(i)));
        let Some(property) = property else {
            return all[0];
        };
        let owners: Vec<_> = self
            .t
            .ds
            .profiles
            .owners(property)
            .map(|p| p.id())
            .collect();
        let owns = |i: &InstanceId| {
            let of = &self.t.ds.instance(*i).info().profiles;
            of.iter().any(|p| owners.contains(p))
        };
        let has = |i: &InstanceId| {
            let key = (object, *i, property);
            match self.cells.get(&key) {
                Some(p) => !p.old.is_empty() || !p.now.is_empty(),
                None => !self.rows_with(key).is_empty(),
            }
        };
        let first = |f: &dyn Fn(&InstanceId) -> bool| all.iter().copied().find(|i| f(i));
        first(&has).or_else(|| first(&owns)).unwrap_or(all[0])
    }

    /// Where a value goes: to each target that lost one or, if there can be only one, that has one.
    fn homes(&mut self, object: ObjectId, property: PropertyId, single: bool) -> Vec<InstanceId> {
        let (mut lost, mut has) = (vec![], vec![]);
        for i in self.describing(object) {
            let p = self.pending((object, i, property));
            if p.old.iter().any(|c| !p.now.contains(c)) {
                lost.push(i);
            }
            if !p.now.is_empty() {
                has.push(i);
            }
        }
        if single {
            has.extend(lost);
            has.sort_unstable();
            has.dedup();
            lost = has;
        }
        if lost.is_empty() {
            lost.push(self.target_of(object, Some(property)));
        }
        lost
    }

    fn add(&mut self, row: &Row) {
        let object = row.object;
        if row.class != Class::Untold {
            let places = self.places(object);
            let to = self.target_for(row.class);
            let defines = |i: InstanceId| match row.class {
                Class::Known(c) => self.t.ds.instance(i).profiles().any(|p| p.defines(c)),
                _ => false,
            };
            // a new object goes to the file that defines it, also if another one describes it already
            let new = !self.was.contains(&(object, row.class)) && defines(to);
            let there = |p: &(u32, u32)| {
                self.class_of(*p) == row.class && (!new || defines(self.instance_of(*p)))
            };
            if !places.iter().any(there) {
                let other = places.into_iter().find(|p| self.instance_of(*p) == to);
                if let Some(other) = other {
                    let found = self.class_text(self.class_of(other));
                    let value = self.class_text(row.class);
                    let old = self.class_of(other);
                    self.misfit(MisfitKind::Occupied, object, None, value, found);
                    self.reclass(object, old, row.class);
                } else {
                    let (class, iri, defines) = match row.class {
                        Class::Known(c) => {
                            let mut p = self.t.ds.instance(to).profiles();
                            (Some(c), 0, p.any(|p| p.defines(c)))
                        }
                        Class::Unknown(i) => (None, i, row.spelling == Spelling::Id),
                        Class::Untold => return,
                    };
                    let key = (object, to, class);
                    let (ds, log) = (&mut *self.t.ds, &mut self.t.log);
                    ds.add_any_fragment(log, key, iri, row.spelling, defines);
                }
            }
        } else if self.places(object).is_empty() {
            self.misfit(MisfitKind::Missing, object, None, None, None);
            if self.t.ds.object_by_id(object).class().is_none() {
                return;
            }
        }
        for (property, cells) in &row.cells {
            let single = self.t.is_single(*property);
            let homes = self.homes(object, *property, single);
            let each = homes.iter().flat_map(|i| cells.iter().map(|c| (*i, c)));
            let mut told = false;
            for (to, cell) in each {
                self.describe(object, to);
                let now = self.pending((object, to, *property)).now.clone();
                if now.iter().any(|c| self.same(*c, cell)) {
                    continue;
                }
                let replace = single && !now.is_empty();
                if replace && !told && !self.unsure.contains(&(object, *property)) {
                    told = true;
                    let name = self.t.name(*property);
                    let (value, found) = (self.text(cell), self.joined(&now));
                    self.misfit(MisfitKind::Occupied, object, Some(name), Some(value), found);
                }
                let p = self.pending((object, to, *property));
                if replace {
                    p.now.clear();
                }
                p.now.push(cell);
                p.source = cells.source().filter(|_| p.now.len() == 1);
            }
        }
        for s in &row.statements {
            let mut homes = self.describing(object);
            if self.unsure_statements.remove(&(object, s.predicate)) {
                for i in &homes {
                    let loose = self.loose(object, *i);
                    let mut same =
                        (0..loose.now.len()).filter(|k| loose.now[*k].predicate == s.predicate);
                    // several are a list, where the others stay
                    if let (Some(at), None) = (same.next(), same.next()) {
                        let old = loose.now.remove(at);
                        loose.lost.push(old);
                        loose.changed = true;
                    }
                }
            }
            homes.retain(|i| {
                let lost = &self.loose(object, *i).lost;
                lost.iter().any(|l| l.predicate == s.predicate)
            });
            if homes.is_empty() {
                homes.push(self.target_of(object, None));
            }
            for to in homes {
                self.describe(object, to);
                let loose = self.loose(object, to);
                if !loose.now.contains(s) {
                    loose.now.push(s.clone());
                    loose.changed = true;
                }
            }
        }
    }
    /// Makes an instance describe the object, whose class is known.
    fn describe(&mut self, object: ObjectId, instance: InstanceId) {
        if !self.describing(object).contains(&instance) {
            self.t.row(object, Place::New(instance));
        }
    }

    fn write(&mut self) {
        for key in std::mem::take(&mut self.order) {
            let Some(p) = self.cells.remove(&key) else {
                continue;
            };
            if p.old == p.now && !p.moved {
                continue;
            }
            let mut rows = self.rows_with(key);
            if rows.is_empty() && p.now.is_empty() {
                continue;
            }
            if rows.is_empty() {
                let place = self.t.place_in(key.1, key.0, key.2);
                rows.extend(place.into_iter().map(|p| self.t.row(key.0, p)));
            }
            let mut new = RowCells::from_cells(p.now).with_source(p.source);
            for row in rows {
                let cells = std::mem::take(&mut new);
                self.t.ds.write(&mut self.t.log, row, key.2, cells);
            }
        }
        for key in std::mem::take(&mut self.statement_order) {
            let Some(s) = self.statements.remove(&key).filter(|s| s.changed) else {
                continue;
            };
            let mut new = s.now;
            for row in self.places(key.0) {
                if self.instance_of(row) == key.1 {
                    let statements = std::mem::take(&mut new);
                    let log = &mut self.t.log;
                    self.t.ds.write_undeclared(log, row, statements);
                }
            }
        }
    }
}

impl Transaction<'_> {
    /// Applies a difference to instances: takes out the statements of `removed`, then puts in those of
    /// `added`. What is already there is not added again.
    ///
    /// - An object goes from the instances when its class is removed and it gets none. What other
    ///   instances say about it stays, and so do links to it: see
    ///   [`Dataset::unresolved`](crate::Dataset::unresolved).
    /// - If it gets another class, or keeps one, what the difference does not mention stays.
    /// - With several instances, each value goes to the one whose profile has it. A value that several of
    ///   them have changes in all.
    /// - An object without class, as `rdf:Description` gives, is one that stays.
    ///
    /// Returns where the difference does not fit. Everything else is applied then, and a value added
    /// replaces one that should not be there: drop the transaction to refuse it.
    ///
    /// Undeclared statements are applied, and undone, but are not among the changes of the journal.
    ///
    /// # Panics
    /// If a builder is for another profile set, or `instances` is empty.
    pub fn patch(
        &mut self,
        instances: &[InstanceId],
        removed: InstanceBuilder,
        added: InstanceBuilder,
    ) -> Vec<Misfit> {
        assert!(!instances.is_empty(), "no instance to patch");
        for b in [&removed, &added] {
            assert!(
                Arc::ptr_eq(&self.ds.profiles, b.profile_set()),
                "a difference for another profile set"
            );
        }
        let before = self.ds.core.ids.len();
        let removed = rows(self.ds.core.absorb(removed.into_core()));
        let added = rows(self.ds.core.absorb(added.into_core()));
        // until an instance names them they do not exist
        let new = (before..self.ds.core.ids.len()).map(|i| ObjectId(i as u32));
        self.ds.forgotten.extend(new);

        let told = |rows: &[Row]| -> HashSet<(ObjectId, Class)> {
            let all = rows.iter().map(|r| (r.object, r.class));
            all.filter(|r| r.1 != Class::Untold).collect()
        };
        let stays = told(&added);
        let mut p = Patch {
            t: self,
            targets: instances,
            cells: HashMap::new(),
            order: vec![],
            statements: HashMap::new(),
            statement_order: vec![],
            unsure: HashSet::new(),
            unsure_statements: HashSet::new(),
            was: told(&removed),
            misfits: vec![],
        };
        let mut classes: HashMap<ObjectId, Class> = HashMap::new();
        for r in added.iter().filter(|r| r.class != Class::Untold) {
            classes.entry(r.object).or_insert(r.class);
        }
        let mut gone = vec![];
        for row in &removed {
            p.remove(row);
            if row.class == Class::Untold {
                continue;
            }
            let places = p.places(row.object);
            if !places.iter().any(|x| p.class_of(*x) == row.class) {
                let found = places.first().and_then(|x| p.class_text(p.class_of(*x)));
                let value = p.class_text(row.class);
                p.misfit(MisfitKind::Missing, row.object, None, value, found);
            } else if !stays.contains(&(row.object, row.class)) {
                gone.push((row.object, row.class));
            }
        }
        let all: HashSet<_> = gone.iter().copied().collect();
        for (o, class) in gone {
            // the class that it gets, or another one that its file gives it and that stays
            let new = classes.get(&o).copied().or_else(|| {
                let places = p.places(o);
                let here = |x: &(u32, u32)| {
                    let mut own = places.iter().filter(|y| p.class_of(**y) == class);
                    own.any(|y| p.instance_of(*y) == p.instance_of(*x))
                };
                let mut rest = places.iter().filter(|x| here(x)).map(|x| p.class_of(*x));
                rest.find(|c| !all.contains(&(o, *c)))
            });
            match new {
                Some(new) => p.reclass(o, class, new),
                None => p.delete(o),
            }
        }
        for row in added.iter().filter(|r| r.class != Class::Untold) {
            p.add(row);
        }
        for row in added.iter().filter(|r| r.class == Class::Untold) {
            p.add(row);
        }
        p.write();
        p.misfits
    }
}

/// Whether two undeclared statements say the same, in any order inside a nested element. Text is interned, so numbers are enough.
impl PartialEq for Stmt {
    fn eq(&self, other: &Self) -> bool {
        let same = match (&self.value, &other.value) {
            (StmtValue::Object(a), StmtValue::Object(b)) => a == b,
            (StmtValue::Iri(a), StmtValue::Iri(b)) => a == b,
            (StmtValue::Text(a, b, c), StmtValue::Text(x, y, z)) => (a, b, c) == (x, y, z),
            (StmtValue::Nested(a), StmtValue::Nested(b)) => same_in_any_order(a, b, |x, y| x == y),
            _ => false,
        };
        self.predicate == other.predicate && same
    }
}
