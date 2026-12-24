// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Changes of a dataset that can be undone.

use crate::core::{Cell, RowCells, Stmt, StmtValue, Tab, of_row};
use crate::dataset::{FileState, InstanceData, each_reference};
use crate::journal::{Op, Values};
use crate::{Dataset, InstanceId, InstanceInfo, ObjectId, Spelling};
use cimhare_meta::{ClassId, EndId, PropertyId};
use hashbrown::HashSet;
use std::collections::BTreeMap;

/// What is needed to undo one change. Each kind has an opposite, so that undoing gives what redoes.
pub(crate) enum Undo {
    /// The old values of a property.
    Cells {
        table: u32,
        row: u32,
        property: PropertyId,
        old: RowCells,
    },
    /// The undeclared statements of a row before.
    Undeclared {
        table: u32,
        row: u32,
        old: Vec<Stmt>,
    },
    /// A row was added at the end of a table.
    Added { table: u32 },
    /// A row is to come back at the end of a table: the opposite of `Added`.
    Pushed {
        table: u32,
        object: ObjectId,
        spelling: Spelling,
        undeclared: Vec<Stmt>,
    },
    /// A row without values lost its object.
    Dead {
        table: u32,
        row: u32,
        object: ObjectId,
        undeclared: Vec<Stmt>,
    },
    /// A row is to lose its object again: the opposite of `Dead`.
    Killed { table: u32, row: u32 },
    /// An instance was added at the end.
    Instance,
    /// An instance is to come back at the end: the opposite of `Instance`.
    Popped(Box<InstanceData>),
    /// Dead rows were taken out of a table.
    Removed {
        table: u32,
        rows: Vec<u32>,
        spelling: Vec<Spelling>,
    },
    /// Rows are to be taken out again: the opposite of `Removed`.
    Inserted { table: u32, rows: Vec<u32> },
    /// The tables of an instance before it was removed, or the empty ones that replace them.
    Tables(Vec<(u32, Tab)>),
    /// The state of an instance before.
    State { instance: u32, old: FileState },
    /// The model id and header of an instance before.
    Header {
        instance: u32,
        model: Option<String>,
        header: Vec<Stmt>,
        earlier: Vec<String>,
        shared: Vec<String>,
    },
}

/// A change that is not among those that callers see, but that a difference model needs.
#[derive(Debug)]
pub(crate) struct Other {
    pub object: ObjectId,
    pub instance: InstanceId,
    pub what: Unseen,
}
#[derive(Debug)]
pub(crate) enum Unseen {
    /// The undeclared statements of a row, before and after.
    Statements(Vec<Stmt>, Vec<Stmt>),
    /// The object got, or lost, a class that the profile set does not have: the number of its IRI.
    Class {
        iri: u32,
        added: bool,
        defines: bool,
    },
}

/// The changes since a point in time.
#[derive(Default)]
pub(crate) struct Log {
    pub undo: Vec<Undo>,
    /// Rows without an object that are still in their tables.
    dead: Vec<(u32, u32)>,
    /// The changes as callers see them, if the dataset collects them.
    pub ops: Vec<Op>,
    pub others: Vec<Other>,
}

impl std::fmt::Debug for Log {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Log({} changes)", self.undo.len())
    }
}

impl Dataset {
    /// Replaces the values of a property in one row, and keeps the referrers right.
    pub(crate) fn write(
        &mut self,
        log: &mut Log,
        (table, row): (u32, u32),
        property: PropertyId,
        new: RowCells,
    ) {
        let old = match self.journal.collecting() {
            true => {
                let copy = new.clone();
                let old = self.replace(table, row, property, new);
                self.note_write(log, (table, row), property, &old, copy);
                old
            }
            false => self.replace(table, row, property, new),
        };
        log.undo.push(Undo::Cells {
            table,
            row,
            property,
            old,
        });
        let instance = self.core.tables[table as usize].instance;
        self.touch(log, instance);
    }
    /// Replaces the undeclared statements of a row. They are not among the changes that callers see.
    pub(crate) fn write_undeclared(
        &mut self,
        log: &mut Log,
        (table, row): (u32, u32),
        new: Vec<Stmt>,
    ) {
        let copy = self.journal.collecting().then(|| new.clone());
        let old = self.replace_undeclared(table, row, new);
        if let Some(new) = copy {
            self.note_other(log, (table, row), Unseen::Statements(old.clone(), new));
        }
        log.undo.push(Undo::Undeclared { table, row, old });
        self.touch(log, self.core.tables[table as usize].instance);
    }
    fn note_other(&self, log: &mut Log, (table, row): (u32, u32), what: Unseen) {
        let tab = &self.core.tables[table as usize];
        log.others.push(Other {
            object: tab.objects[row as usize],
            instance: InstanceId(tab.instance),
            what,
        });
    }
    fn replace_undeclared(&mut self, table: u32, row: u32, new: Vec<Stmt>) -> Vec<Stmt> {
        let tab = &mut self.core.tables[table as usize];
        let old = tab.take_undeclared(row);
        tab.put_undeclared(row, new);
        old
    }
    /// Marks an instance as changed.
    pub(crate) fn touch(&mut self, log: &mut Log, instance: u32) {
        let state = self.instances[instance as usize].state;
        if !state.changed {
            self.set_state(
                log,
                instance,
                FileState {
                    changed: true,
                    ..state
                },
            );
        }
    }
    pub(crate) fn set_state(&mut self, log: &mut Log, instance: u32, new: FileState) {
        let state = &mut self.instances[instance as usize].state;
        if *state != new {
            log.undo.push(Undo::State {
                instance,
                old: *state,
            });
            *state = new;
        }
    }
    /// Replaces the model id and header of an instance.
    pub(crate) fn set_header(
        &mut self,
        log: &mut Log,
        instance: u32,
        model: Option<String>,
        header: Vec<Stmt>,
    ) {
        let data = &mut self.instances[instance as usize];
        let (earlier, shared) = (data.info.earlier.clone(), data.info.shared.clone());
        let model = std::mem::replace(&mut data.info.model, model);
        if let Some(m) = &model
            && data.info.model != model
            && !data.info.earlier.contains(m)
        {
            data.info.earlier.push(m.clone());
        }
        let header = std::mem::replace(&mut data.header, header);
        log.undo.push(Undo::Header {
            instance,
            model,
            header,
            earlier,
            shared,
        });
        if self.journal.collecting() {
            log.ops.push(Op::Header {
                instance: InstanceId(instance),
            });
        }
        self.touch(log, instance);
    }
    /// Remembers a difference that changed this instance and others.
    pub(crate) fn add_shared(&mut self, log: &mut Log, instance: u32, id: &str) {
        let data = &mut self.instances[instance as usize];
        log.undo.push(Undo::Header {
            instance,
            model: data.info.model.clone(),
            header: data.header.clone(),
            earlier: data.info.earlier.clone(),
            shared: data.info.shared.clone(),
        });
        data.info.shared.push(id.to_owned());
    }
    /// Records a write as values set, or links made and removed.
    fn note_write(
        &self,
        log: &mut Log,
        (table, row): (u32, u32),
        property: PropertyId,
        old: &RowCells,
        new: RowCells,
    ) {
        let tab = &self.core.tables[table as usize];
        let (object, instance) = (tab.objects[row as usize], InstanceId(tab.instance));
        match property {
            PropertyId::Attribute(attribute) => {
                if *old != new {
                    log.ops.push(Op::Set {
                        object,
                        attribute,
                        instance,
                        old: Values(old.clone()),
                        new: Values(new),
                    });
                }
            }
            PropertyId::End(end) => {
                let targets = |c: &RowCells| -> Vec<ObjectId> {
                    let all = c.iter().filter_map(|c| match c {
                        Cell::Object(o) => Some(o),
                        _ => None,
                    });
                    all.collect()
                };
                let (before, after) = (targets(old), targets(&new));
                for &target in before.iter().filter(|t| !after.contains(t)) {
                    log.ops.push(Op::Unlink {
                        object,
                        end,
                        target,
                        instance,
                    });
                }
                for &target in after.iter().filter(|t| !before.contains(t)) {
                    log.ops.push(Op::Link {
                        object,
                        end,
                        target,
                        instance,
                    });
                }
            }
        }
    }
    fn replace(&mut self, table: u32, row: u32, property: PropertyId, new: RowCells) -> RowCells {
        let object = |c| match c {
            Cell::Object(o) => Some(o),
            _ => None,
        };
        let tab = &mut self.core.tables[table as usize];
        let from = tab.objects[row as usize];
        let mut targets: Vec<_> = new.iter().filter_map(object).collect();
        let old = tab
            .finished_col_mut(property, &self.profiles)
            .replace(row, new);
        if let PropertyId::End(end) = property {
            targets.extend(old.iter().filter_map(object));
            targets.sort_unstable();
            targets.dedup();
            for to in targets {
                self.update_referrer(from, end, to);
            }
        }
        old
    }
    /// Makes the referrers of `to` agree with what the fragments of `from` say.
    fn update_referrer(&mut self, from: ObjectId, end: EndId, to: ObjectId) {
        let refers = self.refers(from, end, to).next().is_some();
        match (self.referrers_of(to).binary_search(&(end, from)), refers) {
            (Ok(at), false) => {
                self.referrers_mut(to).remove(at);
            }
            (Err(at), true) => self.referrers_mut(to).insert(at, (end, from)),
            (Ok(_), true) | (Err(_), false) => {}
        }
    }
    /// Rows in which `from` refers to `to`.
    pub(crate) fn refers(
        &self,
        from: ObjectId,
        end: EndId,
        to: ObjectId,
    ) -> impl Iterator<Item = (u32, u32)> + '_ {
        let fragments = self.fragments_of(from).iter().copied();
        fragments.filter(move |f| self.references(*f, end).any(|o| o == to))
    }
    /// Targets of an end in one row.
    pub(crate) fn references(
        &self,
        (table, row): (u32, u32),
        end: EndId,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        let col = self.core.tables[table as usize].col(PropertyId::End(end));
        let cells = col.into_iter().flat_map(move |c| c.cells(row));
        cells.filter_map(|c| match c {
            Cell::Object(o) => Some(o),
            _ => None,
        })
    }

    /// Adds a fragment. The object has none yet with this class in this instance. `defines` is only
    /// for the record.
    pub(crate) fn add_fragment(
        &mut self,
        log: &mut Log,
        (object, instance, class): (ObjectId, InstanceId, ClassId),
        spelling: Spelling,
        defines: bool,
    ) -> (u32, u32) {
        self.add_any_fragment(log, (object, instance, Some(class)), 0, spelling, defines)
    }
    /// The same, also for a class that the profile set does not have, given as the number of its IRI.
    pub(crate) fn add_any_fragment(
        &mut self,
        log: &mut Log,
        (object, instance, class): (ObjectId, InstanceId, Option<ClassId>),
        class_iri: u32,
        spelling: Spelling,
        defines: bool,
    ) -> (u32, u32) {
        // the order of `Dataset::new`
        let key = (instance.0, class.is_none(), class);
        let strings = &self.core.strings;
        let tables = &mut self.core.tables;
        let at = tables.partition_point(|t| {
            let order = (t.instance, t.class.is_none(), t.class).cmp(&key);
            let names = || strings.get(t.class_iri).cmp(strings.get(class_iri));
            order.then_with(names).is_lt()
        });
        let table = at as u32;
        let found = tables.get(at);
        let wanted = (instance.0, class, class_iri);
        if !found.is_some_and(|t| (t.instance, t.class, t.class_iri) == wanted) {
            // stays when the change is undone: tables without rows are not shown
            let mut tab = Tab::new(class, class_iri);
            tab.instance = instance.0;
            tables.insert(at, tab);
            self.shift_tables(table);
            log.shift_tables(table);
            self.journal.shift_tables(table);
        }
        let alone = self.fragments_of(object).is_empty();
        let row = self.core.tables[at].push_row(object, spelling);
        self.insert_fragment(object, (table, row));
        log.undo.push(Undo::Added { table });
        self.touch(log, instance.0);
        if self.journal.collecting() {
            log.ops.push(Op::Create {
                object,
                class,
                instance,
                defines,
                alone,
            });
            if class.is_none() {
                let what = Unseen::Class {
                    iri: class_iri,
                    added: true,
                    defines,
                };
                self.note_other(log, (table, row), what);
            }
        }
        (table, row)
    }
    fn insert_fragment(&mut self, object: ObjectId, place: (u32, u32)) {
        let fragments = self.fragments_mut(object);
        let at = fragments.partition_point(|f| f.0 < place.0);
        fragments.insert(at, place);
    }

    /// Removes a fragment with all it says. Its row stays until [`remove_dead`](Self::remove_dead).
    pub(crate) fn remove_fragment(&mut self, log: &mut Log, (table, row): (u32, u32)) {
        let tab = &self.core.tables[table as usize];
        let used = tab.cols.iter().filter(|c| c.cells(row).next().is_some());
        let used: Vec<_> = used.map(|c| c.property).collect();
        for property in used {
            self.write(log, (table, row), property, RowCells::default());
        }
        if self.journal.collecting() {
            let tab = &self.core.tables[table as usize];
            let instance = InstanceId(tab.instance);
            let defines = self.defines((table, row));
            let object = tab.objects[row as usize];
            log.ops.push(Op::Delete {
                object,
                class: tab.class,
                instance,
                defines,
                alone: self.fragments_of(object).len() == 1,
            });
            if tab.class.is_none() {
                let what = Unseen::Class {
                    iri: tab.class_iri,
                    added: false,
                    defines,
                };
                self.note_other(log, (table, row), what);
            }
            let said = of_row(&tab.undeclared, row).iter();
            let said: Vec<Stmt> = said.map(|(_, s)| s.clone()).collect();
            if !said.is_empty() {
                self.note_other(log, (table, row), Unseen::Statements(said, vec![]));
            }
        }
        let instance = self.core.tables[table as usize].instance;
        self.touch(log, instance);
        let object = self.kill(table, row);
        log.dead.push((table, row));
        log.undo.push(Undo::Dead {
            table,
            row,
            object: object.0,
            undeclared: object.1,
        });
    }
    /// Takes the object out of a row, which keeps no values.
    fn kill(&mut self, table: u32, row: u32) -> (ObjectId, Vec<Stmt>) {
        let tab = &mut self.core.tables[table as usize];
        let object = std::mem::replace(&mut tab.objects[row as usize], ObjectId::NONE);
        let undeclared = tab.take_undeclared(row);
        self.fragments_mut(object).retain(|f| *f != (table, row));
        self.forgotten.insert(object);
        (object, undeclared)
    }
    /// Takes removed fragments out of the tables.
    pub(crate) fn remove_dead(&mut self, log: &mut Log) {
        let mut by_table: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (table, row) in log.dead.drain(..) {
            by_table.entry(table).or_default().push(row);
        }
        for (table, mut rows) in by_table {
            rows.sort_unstable();
            let spelling = self.core.tables[table as usize].remove_rows(&rows);
            self.renumber(table, rows[0]);
            log.undo.push(Undo::Removed {
                table,
                rows,
                spelling,
            });
        }
    }
    /// Tells the objects of a table their rows, from `first` on.
    fn renumber(&mut self, table: u32, first: u32) {
        for row in first..self.core.tables[table as usize].rows {
            let object = self.core.tables[table as usize].objects[row as usize];
            if object != ObjectId::NONE {
                self.move_fragment(object, table, row);
            }
        }
    }

    /// Undoes everything in the log.
    pub(crate) fn roll_back(&mut self, log: &mut Log) {
        self.reverse(log, None);
    }
    /// Undoes everything in the log, and writes into `opposite` what redoes it.
    pub(crate) fn reverse(&mut self, log: &mut Log, mut opposite: Option<&mut Log>) {
        log.dead.clear();
        while let Some(change) = log.undo.pop() {
            let back = match change {
                Undo::Cells {
                    table,
                    row,
                    property,
                    old,
                } => {
                    let now = self.replace(table, row, property, old);
                    Undo::Cells {
                        table,
                        row,
                        property,
                        old: now,
                    }
                }
                Undo::Undeclared { table, row, old } => {
                    let old = self.replace_undeclared(table, row, old);
                    Undo::Undeclared { table, row, old }
                }
                Undo::Tables(mut tables) => {
                    self.swap_tables(&mut tables);
                    Undo::Tables(tables)
                }
                Undo::State { instance, old } => {
                    let state = &mut self.instances[instance as usize].state;
                    Undo::State {
                        instance,
                        old: std::mem::replace(state, old),
                    }
                }
                Undo::Header {
                    instance,
                    model,
                    header,
                    earlier,
                    shared,
                } => {
                    let data = &mut self.instances[instance as usize];
                    Undo::Header {
                        instance,
                        model: std::mem::replace(&mut data.info.model, model),
                        header: std::mem::replace(&mut data.header, header),
                        earlier: std::mem::replace(&mut data.info.earlier, earlier),
                        shared: std::mem::replace(&mut data.info.shared, shared),
                    }
                }
                Undo::Instance => match self.instances.pop() {
                    // its tables have no rows left, and are used again by the next one
                    Some(data) => Undo::Popped(Box::new(data)),
                    None => continue,
                },
                Undo::Popped(data) => {
                    self.instances.push(*data);
                    Undo::Instance
                }
                Undo::Added { table } => {
                    let tab = &mut self.core.tables[table as usize];
                    let place = (table, tab.rows - 1);
                    let object = tab.objects[place.1 as usize];
                    let spelling = tab.spelling[place.1 as usize];
                    let undeclared = tab.take_undeclared(place.1);
                    tab.pop_row();
                    self.fragments_mut(object).retain(|f| *f != place);
                    self.forgotten.insert(object);
                    Undo::Pushed {
                        table,
                        object,
                        spelling,
                        undeclared,
                    }
                }
                Undo::Pushed {
                    table,
                    object,
                    spelling,
                    undeclared,
                } => {
                    let tab = &mut self.core.tables[table as usize];
                    let row = tab.push_row(object, spelling);
                    tab.put_undeclared(row, undeclared);
                    self.insert_fragment(object, (table, row));
                    Undo::Added { table }
                }
                Undo::Dead {
                    table,
                    row,
                    object,
                    undeclared,
                } => {
                    let tab = &mut self.core.tables[table as usize];
                    tab.objects[row as usize] = object;
                    tab.put_undeclared(row, undeclared);
                    self.insert_fragment(object, (table, row));
                    Undo::Killed { table, row }
                }
                Undo::Killed { table, row } => {
                    let (object, undeclared) = self.kill(table, row);
                    Undo::Dead {
                        table,
                        row,
                        object,
                        undeclared,
                    }
                }
                Undo::Removed {
                    table,
                    rows,
                    spelling,
                } => {
                    self.core.tables[table as usize].insert_rows(&rows, &spelling);
                    self.renumber(table, rows[0]);
                    Undo::Inserted { table, rows }
                }
                Undo::Inserted { table, rows } => {
                    let spelling = self.core.tables[table as usize].remove_rows(&rows);
                    self.renumber(table, rows[0]);
                    Undo::Removed {
                        table,
                        rows,
                        spelling,
                    }
                }
            };
            if let Some(o) = opposite.as_deref_mut() {
                o.undo.push(back);
            }
        }
    }
    /// Adds an empty instance.
    pub(crate) fn add_instance(
        &mut self,
        log: &mut Log,
        info: InstanceInfo,
        header: Vec<Stmt>,
    ) -> InstanceId {
        let state = FileState {
            changed: true,
            published: false,
            removed: false,
        };
        self.instances.push(InstanceData {
            info,
            header,
            state,
        });
        log.undo.push(Undo::Instance);
        let instance = InstanceId((self.instances.len() - 1) as u32);
        if self.journal.collecting() {
            log.ops.push(Op::AddInstance { instance });
        }
        instance
    }
    /// Removes an instance with all it says. It keeps its number, name and header, so that what refers to
    /// it stays right.
    pub(crate) fn remove_instance(&mut self, log: &mut Log, instance: InstanceId) {
        self.remove_dead(log);
        let own = |t: &Tab| t.instance == instance.0 && t.rows > 0;
        let tables: Vec<u32> = (0..)
            .zip(&self.core.tables)
            .filter(|(_, t)| own(t))
            .map(|(at, _)| at)
            .collect();
        if self.journal.collecting() {
            self.note_removal(log, instance, &tables);
        }
        for t in &tables {
            self.forgotten
                .extend(&self.core.tables[*t as usize].objects);
        }
        each_reference(&self.core.tables, |t, _, _, to| {
            if t.instance == instance.0 {
                self.forgotten.insert(to);
            }
        });
        let empty = |t: u32| {
            let old = &self.core.tables[t as usize];
            let mut new = Tab::new(old.class, old.class_iri);
            new.instance = instance.0;
            (t, new)
        };
        let mut tables: Vec<_> = tables.into_iter().map(empty).collect();
        self.swap_tables(&mut tables);
        log.undo.push(Undo::Tables(tables));
        let state = self.instances[instance.index()].state;
        let removed = true;
        self.set_state(log, instance.0, FileState { removed, ..state });
        if self.journal.collecting() {
            log.ops.push(Op::RemoveInstance { instance });
        }
    }
    /// Exchanges whole tables, which is faster than going through their rows.
    fn swap_tables(&mut self, tables: &mut [(u32, Tab)]) {
        for (at, tab) in tables.iter_mut() {
            std::mem::swap(&mut self.core.tables[*at as usize], tab);
        }
        self.index();
        // undeclared properties are no referrers, so others that name the same object must be looked for
        let mut before = HashSet::new();
        tables.iter().for_each(|t| stated(&t.1, &mut before));
        let mut now = HashSet::new();
        if !before.is_empty() {
            self.core.tables.iter().for_each(|t| stated(t, &mut now));
        } else {
            let back = tables.iter().map(|t| &self.core.tables[t.0 as usize]);
            back.for_each(|t| stated(t, &mut now));
        }
        self.forgotten.extend(before.difference(&now));
        self.forgotten.retain(|o| !now.contains(o));
    }
    /// Records the removal of the rows of these tables of an instance.
    fn note_removal(&self, log: &mut Log, instance: InstanceId, tables: &[u32]) {
        for &table in tables {
            let tab = &self.core.tables[table as usize];
            for row in 0..tab.rows {
                for c in &tab.cols {
                    let old = c.row(row);
                    if old.iter().next().is_some() {
                        let new = RowCells::default();
                        self.note_write(log, (table, row), c.property, &old, new);
                    }
                }
                let object = tab.objects[row as usize];
                // the rows are taken in order, so earlier ones of this instance are gone
                let mut others = self.fragments_of(object).iter();
                let stays = |f: &(u32, u32)| {
                    let t = &self.core.tables[f.0 as usize];
                    t.instance != instance.0 || *f > (table, row)
                };
                log.ops.push(Op::Delete {
                    object,
                    class: tab.class,
                    instance,
                    defines: self.defines((table, row)),
                    alone: !others.any(stays),
                });
            }
        }
    }
    /// Whether a row defines its object.
    fn defines(&self, (table, row): (u32, u32)) -> bool {
        let tab = &self.core.tables[table as usize];
        let mut profiles = self.instance(InstanceId(tab.instance)).profiles();
        tab.spelling[row as usize] == Spelling::Id
            || tab.class.is_some_and(|c| profiles.any(|p| p.defines(c)))
    }
    /// Keeps the changes. The log can still undo them.
    pub(crate) fn keep(&mut self, log: &mut Log) {
        self.remove_dead(log);
        self.reindex_if_large();
    }
    pub(crate) fn reindex_if_large(&mut self) {
        // looking in two places costs time, and so does building the lists
        let edited = self.new_fragments.len() + self.new_referrers.len();
        if edited > 10_000.max(self.object_count() / 4) {
            self.index();
        }
    }
}

impl Log {
    pub(crate) fn shift_tables(&mut self, at: u32) {
        self.each_table(|t| *t += u32::from(*t >= at));
    }
    /// Runs `f` on every number of a table.
    pub(crate) fn each_table(&mut self, mut f: impl FnMut(&mut u32)) {
        for u in &mut self.undo {
            match u {
                Undo::Instance | Undo::Popped(_) | Undo::State { .. } | Undo::Header { .. } => {}
                Undo::Tables(all) => all.iter_mut().for_each(|t| f(&mut t.0)),
                Undo::Cells { table, .. }
                | Undo::Undeclared { table, .. }
                | Undo::Added { table }
                | Undo::Pushed { table, .. }
                | Undo::Dead { table, .. }
                | Undo::Killed { table, .. }
                | Undo::Removed { table, .. }
                | Undo::Inserted { table, .. } => f(table),
            }
        }
        self.dead.iter_mut().for_each(|d| f(&mut d.0));
    }
}

/// Adds the objects that undeclared properties of a table refer to.
fn stated(tab: &Tab, found: &mut HashSet<ObjectId>) {
    fn add(s: &Stmt, found: &mut HashSet<ObjectId>) {
        match &s.value {
            StmtValue::Object(o) => {
                found.insert(*o);
            }
            StmtValue::Nested(all) => all.iter().for_each(|s| add(s, found)),
            StmtValue::Iri(_) | StmtValue::Text(..) => {}
        }
    }
    tab.undeclared.iter().for_each(|(_, s)| add(s, found));
}
