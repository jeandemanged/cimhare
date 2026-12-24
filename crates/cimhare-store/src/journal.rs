// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Committed changes: checkpoints, history, net effect, undo and redo.
//!
//! Changes are recorded only while a [`Checkpoint`] is held, from the oldest one on. Undo moves back, as
//! `git reset`: the undone commits are kept aside for redo until a new change drops them.

use crate::change::{Log, Other, Undo};
use crate::core::{Cell, RowCells};
use crate::{Dataset, EditError, InstanceId, ObjectId, Spelling, Value};
use cimhare_meta::{AttrId, ClassId, EndId, PropertyId};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::time::SystemTime;

/// The values of an attribute in one instance, before or after a change. Usually one, or none.
#[derive(Clone, PartialEq, Default)]
pub struct Values(pub(crate) RowCells);

impl Values {
    /// The values, read from the dataset.
    pub fn get<'a, 'd: 'a>(&'a self, ds: &'d Dataset) -> impl Iterator<Item = Value<'d>> + 'a {
        self.0.iter().map(move |c| ds.value(c))
    }
    /// Whether there is no value.
    pub fn is_empty(&self) -> bool {
        self.0.iter().next().is_none()
    }
}
impl fmt::Debug for Values {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.iter()).finish()
    }
}

/// One change, as callers see it. A link is recorded once, on the end that instances write.
///
/// A deletion comes after the changes that removed the values and links of the object, so the old
/// values are there.
#[derive(Clone, PartialEq, Debug)]
#[non_exhaustive]
pub enum Op {
    /// An empty instance was added.
    AddInstance {
        /// The new instance.
        instance: InstanceId,
    },
    /// An instance was removed. It comes after the changes that removed what it said.
    RemoveInstance {
        /// The instance.
        instance: InstanceId,
    },
    /// The model id or header of an instance changed. Both are read from the dataset.
    Header {
        /// The instance.
        instance: InstanceId,
    },
    /// An instance describes the object now.
    Create {
        /// The object.
        object: ObjectId,
        /// Its class there; `None` if the profile set does not have it.
        class: Option<ClassId>,
        /// The instance.
        instance: InstanceId,
        /// Whether the instance defines the object (`rdf:ID`), and not only adds to it.
        defines: bool,
        /// Whether no instance described the object before: see [`existence`].
        alone: bool,
    },
    /// An instance no longer describes the object.
    Delete {
        /// The object.
        object: ObjectId,
        /// Its class there.
        class: Option<ClassId>,
        /// The instance.
        instance: InstanceId,
        /// Whether the instance defined the object.
        defines: bool,
        /// Whether no other instance describes the object after.
        alone: bool,
    },
    /// The values of an attribute in one instance changed.
    Set {
        /// The object.
        object: ObjectId,
        /// The attribute.
        attribute: AttrId,
        /// The instance.
        instance: InstanceId,
        /// Before.
        old: Values,
        /// After.
        new: Values,
    },
    /// A link was made.
    Link {
        /// The object that writes it.
        object: ObjectId,
        /// The end, as written.
        end: EndId,
        /// The target.
        target: ObjectId,
        /// The instance that writes it.
        instance: InstanceId,
    },
    /// A link was removed.
    Unlink {
        /// The object that wrote it.
        object: ObjectId,
        /// The end, as written.
        end: EndId,
        /// The target.
        target: ObjectId,
        /// The instance that wrote it.
        instance: InstanceId,
    },
}

impl Op {
    /// The change that does the opposite.
    pub fn opposite(&self) -> Op {
        match self.clone() {
            Op::AddInstance { instance } => Op::RemoveInstance { instance },
            Op::RemoveInstance { instance } => Op::AddInstance { instance },
            Op::Header { instance } => Op::Header { instance },
            Op::Create {
                object,
                class,
                instance,
                defines,
                alone,
            } => Op::Delete {
                object,
                class,
                instance,
                defines,
                alone,
            },
            Op::Delete {
                object,
                class,
                instance,
                defines,
                alone,
            } => Op::Create {
                object,
                class,
                instance,
                defines,
                alone,
            },
            Op::Set {
                object,
                attribute,
                instance,
                old,
                new,
            } => Op::Set {
                object,
                attribute,
                instance,
                old: new,
                new: old,
            },
            Op::Link {
                object,
                end,
                target,
                instance,
            } => Op::Unlink {
                object,
                end,
                target,
                instance,
            },
            Op::Unlink {
                object,
                end,
                target,
                instance,
            } => Op::Link {
                object,
                end,
                target,
                instance,
            },
        }
    }
    /// The object it is about, if any.
    pub fn object(&self) -> Option<ObjectId> {
        match self {
            Op::AddInstance { .. } | Op::RemoveInstance { .. } | Op::Header { .. } => None,
            Op::Create { object, .. }
            | Op::Delete { object, .. }
            | Op::Set { object, .. }
            | Op::Link { object, .. }
            | Op::Unlink { object, .. } => Some(*object),
        }
    }
    /// The target of a link made or removed.
    pub fn target(&self) -> Option<ObjectId> {
        match self {
            Op::Link { target, .. } | Op::Unlink { target, .. } => Some(*target),
            _ => None,
        }
    }
    /// The property it is about, if any.
    pub fn property(&self) -> Option<PropertyId> {
        match self {
            Op::Set { attribute, .. } => Some(PropertyId::Attribute(*attribute)),
            Op::Link { end, .. } | Op::Unlink { end, .. } => Some(PropertyId::End(*end)),
            _ => None,
        }
    }
    /// The instance it is about.
    pub fn instance(&self) -> InstanceId {
        match self {
            Op::AddInstance { instance }
            | Op::RemoveInstance { instance }
            | Op::Header { instance }
            | Op::Create { instance, .. }
            | Op::Delete { instance, .. }
            | Op::Set { instance, .. }
            | Op::Link { instance, .. }
            | Op::Unlink { instance, .. } => *instance,
        }
    }
}

/// What made a commit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum CommitKind {
    /// A transaction.
    Edit,
    /// Files read with recording asked for.
    Load,
}

/// One committed transaction, or one recorded load.
#[derive(Debug)]
pub struct Commit {
    /// 1, 2, … for the life of the dataset, also for commits that were not recorded. Never used twice.
    pub number: u64,
    /// When it was committed.
    pub time: SystemTime,
    /// What the caller said about it.
    pub message: Option<String>,
    /// What made it.
    pub kind: CommitKind,
    /// The changes, in order.
    pub ops: Vec<Op>,
    /// See [`Dataset::classes_in`], right after the commit: an object can have another class later.
    pub classes: Vec<(ObjectId, ClassId)>,
    /// What `ops` does not have.
    pub(crate) others: Vec<Other>,
    /// Undoes it; for an undone commit, redoes it.
    log: Log,
    /// Number of instances before and after.
    instances: (usize, usize),
}

/// A position in the journal of one dataset. Copy it freely; [`Dataset::release`] ends it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Checkpoint(u64);
impl Checkpoint {
    /// Its number, which no other checkpoint of the dataset has.
    pub fn number(self) -> u64 {
        self.0
    }
}

/// One step of [`Dataset::undo_to`]: a commit undone or redone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// The commit with this number was undone.
    Undo(u64),
    /// The commit with this number was redone.
    Redo(u64),
}

#[derive(Debug)]
struct Mark {
    id: u64,
    /// The state after all commits numbered below.
    position: u64,
    /// Instances with a lower id were there.
    instances: u32,
    label: Option<String>,
    valid: bool,
}

/// The committed changes of a dataset.
#[derive(Debug)]
pub struct Journal {
    /// Number of the next commit.
    next: u64,
    /// The state is after all commits numbered below.
    head: u64,
    /// Applied and recorded, oldest first.
    commits: Vec<Commit>,
    /// Undone and kept for redo, the next to redo last.
    undone: Vec<Commit>,
    marks: Vec<Mark>,
    next_mark: u64,
    listening: bool,
    /// The last commit, when it is not recorded but someone listens; with the load before it, if one
    /// call made both.
    latest: Vec<Commit>,
    /// See [`Dataset::prepare_load`].
    load: Option<Load>,
}

/// Files that were read, before they are recorded.
#[derive(Debug)]
struct Load {
    log: Log,
    classes: Vec<(ObjectId, ClassId)>,
    message: Option<String>,
    instances: (usize, usize),
}

impl Default for Journal {
    fn default() -> Self {
        Journal {
            next: 1,
            head: 1,
            commits: vec![],
            undone: vec![],
            marks: vec![],
            next_mark: 0,
            listening: false,
            latest: vec![],
            load: None,
        }
    }
}

impl Journal {
    /// Whether commits are kept: a checkpoint is held.
    pub fn is_recording(&self) -> bool {
        !self.marks.is_empty()
    }
    pub(crate) fn collecting(&self) -> bool {
        self.listening || self.is_recording()
    }
    /// Applied commits, oldest first, from the oldest checkpoint on.
    pub fn commits(&self) -> &[Commit] {
        &self.commits
    }
    /// Undone commits that redo can apply again, the next one first.
    pub fn undone(&self) -> impl Iterator<Item = &Commit> {
        self.undone.iter().rev()
    }
    /// The last commit: recorded, or kept for listeners.
    pub fn latest(&self) -> Option<&Commit> {
        self.commits.last().or(self.latest.last())
    }
    /// The commits from a number on that are recorded, or that are kept for listeners: those of the last
    /// call that made any.
    pub fn since(&self, number: u64) -> impl Iterator<Item = &Commit> {
        let all = self.latest.iter().chain(&self.commits);
        all.filter(move |c| c.number >= number)
    }
    /// A commit, applied or undone, by number.
    pub fn commit(&self, number: u64) -> Option<&Commit> {
        let all = self.commits.iter().chain(&self.undone);
        all.chain(&self.latest).find(|c| c.number == number)
    }
    /// The number the next commit will have.
    pub fn next_number(&self) -> u64 {
        self.next
    }
    /// Whether something can be undone or redone.
    pub(crate) fn has_logs(&self) -> bool {
        !self.commits.is_empty() || !self.undone.is_empty() || self.load.is_some()
    }
    pub(crate) fn shift_tables(&mut self, at: u32) {
        self.each_table(|t| *t += u32::from(*t >= at));
    }
    /// Runs `f` on every number of a table.
    pub(crate) fn each_table(&mut self, mut f: impl FnMut(&mut u32)) {
        let all = self.commits.iter_mut().chain(&mut self.undone);
        for c in all {
            c.log.each_table(&mut f);
        }
        if let Some(l) = &mut self.load {
            l.log.each_table(&mut f);
        }
    }
    fn mark(&self, cp: Checkpoint) -> Result<&Mark, EditError> {
        let found = self.marks.iter().find(|m| m.id == cp.0);
        let mark = found.ok_or(EditError::NoCheckpoint)?;
        match mark.valid {
            true => Ok(mark),
            false => Err(EditError::InvalidCheckpoint(mark.label.clone())),
        }
    }
    /// Where undo stops.
    fn oldest(&self) -> Option<u64> {
        let valid = self.marks.iter().filter(|m| m.valid);
        valid.map(|m| m.position).min()
    }
    fn add(
        &mut self,
        mut log: Log,
        classes: Vec<(ObjectId, ClassId)>,
        message: Option<String>,
        kind: CommitKind,
        instances: (usize, usize),
    ) {
        let number = self.next;
        self.next += 1;
        if !self.undone.is_empty() {
            // as in an editor: what was undone is gone, and so are checkpoints that need it
            self.undone.clear();
            let head = self.head;
            for m in self.marks.iter_mut().filter(|m| m.position > head) {
                m.valid = false;
            }
        }
        self.head = number + 1;
        let mut commit = Commit {
            number,
            time: SystemTime::now(),
            message,
            kind,
            ops: std::mem::take(&mut log.ops),
            others: std::mem::take(&mut log.others),
            classes,
            log,
            instances,
        };
        if self.is_recording() {
            self.commits.push(commit);
        } else if self.listening {
            commit.log = Log::default();
            commit.others = vec![];
            self.latest.push(commit);
        }
    }
    /// Drops what no checkpoint needs.
    fn prune(&mut self) {
        match self.oldest() {
            None => {
                self.commits.clear();
                self.undone.clear();
                self.marks.clear();
            }
            Some(oldest) => self.commits.retain(|c| c.number >= oldest),
        }
    }
}

impl Dataset {
    /// The committed changes.
    pub fn journal(&self) -> &Journal {
        &self.journal
    }
    /// Collects the changes of each commit for [`Journal::latest`], also without a checkpoint. For
    /// listeners.
    pub fn set_listening(&mut self, on: bool) {
        self.journal.listening = on;
        if !on {
            self.journal.latest.clear();
        }
    }
    /// A position in the journal. Commits are recorded from the oldest checkpoint held on.
    pub fn checkpoint(&mut self, label: Option<&str>) -> Checkpoint {
        let j = &mut self.journal;
        j.next_mark += 1;
        j.marks.push(Mark {
            id: j.next_mark,
            position: j.head,
            instances: self.instances.len() as u32,
            label: label.map(str::to_owned),
            valid: true,
        });
        Checkpoint(j.next_mark)
    }
    /// Ends a checkpoint, and drops what only it needed. Recording stops when none is left. A
    /// checkpoint that is not held is ignored.
    pub fn release(&mut self, checkpoint: Checkpoint) {
        self.journal.marks.retain(|m| m.id != checkpoint.0);
        self.journal.prune();
    }
    /// The checkpoints held, oldest first, with their labels and whether they are valid.
    pub fn checkpoints(&self) -> impl Iterator<Item = (Checkpoint, Option<&str>, bool)> {
        let mut all: Vec<_> = self.journal.marks.iter().collect();
        all.sort_by_key(|m| (m.position, m.id));
        let each = all.into_iter();
        each.map(|m| (Checkpoint(m.id), m.label.as_deref(), m.valid))
    }
    /// The commits since the checkpoint, oldest first.
    pub fn history(&self, since: Checkpoint) -> Result<impl Iterator<Item = &Commit>, EditError> {
        let from = self.journal.mark(since)?.position;
        let commits = self.journal.commits.iter();
        Ok(commits.filter(move |c| c.number >= from))
    }
    /// The net effect since the checkpoint: what changes from the state there to the state now.
    ///
    /// Per object, property and instance: values set several times give one change, from the first
    /// old values to the last new ones, and nothing if they are the same; a link made and removed gives
    /// nothing; an object created and deleted gives nothing. Creations come first, then values and
    /// links, then deletions.
    pub fn changes_since(&self, checkpoint: Checkpoint) -> Result<Vec<Op>, EditError> {
        Ok(net(path(&self.way_from(checkpoint)?)))
    }
    /// The commits between a checkpoint and now, from the checkpoint on.
    pub(crate) fn way_from(&self, cp: Checkpoint) -> Result<Way<'_>, EditError> {
        let j = &self.journal;
        let mark = j.mark(cp)?;
        let at = mark.position;
        let back = at > j.head;
        let commits: Vec<&Commit> = match back {
            false => j.commits.iter().filter(|c| c.number >= at).collect(),
            // the checkpoint is among the undone commits: undo them, from the last one back
            true => j.undone.iter().filter(|c| c.number < at).collect(),
        };
        // undoing a load frees its instance ids, and other files can have them now
        let loads = commits.iter().any(|c| c.instances.0 != c.instances.1);
        let next = j.undone.last().map(|c| c.instances.0);
        if back && loads && next != Some(self.instances.len()) {
            return Err(EditError::CannotUndo(
                "files were read after a load before this checkpoint was undone".into(),
            ));
        }
        Ok(Way {
            commits,
            back,
            instances: mark.instances,
        })
    }
    /// Undoes the last commit. Returns its number, or `None` if there is nothing to undo: no
    /// checkpoint is held, or the oldest one is reached.
    pub fn undo(&mut self) -> Result<Option<u64>, EditError> {
        let j = &self.journal;
        let (Some(last), Some(oldest)) = (j.commits.last(), j.oldest()) else {
            return Ok(None);
        };
        if last.number < oldest {
            return Ok(None);
        }
        if self.instances.len() != last.instances.1 {
            return Err(EditError::CannotUndo(
                "files were read after this change".into(),
            ));
        }
        let mut c = self.journal.commits.pop().unwrap_or_else(|| unreachable!());
        let mut redo = Log::default();
        self.reverse(&mut c.log, Some(&mut redo));
        self.reindex_if_large();
        c.log = redo;
        self.journal.head = c.number;
        let number = c.number;
        self.journal.undone.push(c);
        Ok(Some(number))
    }
    /// Redoes the last undone commit. Returns its number, or `None` if there is none.
    pub fn redo(&mut self) -> Result<Option<u64>, EditError> {
        let Some(next) = self.journal.undone.last() else {
            return Ok(None);
        };
        if self.instances.len() != next.instances.0 {
            return Err(EditError::CannotUndo(
                "files were read after this change was undone".into(),
            ));
        }
        let mut c = self.journal.undone.pop().unwrap_or_else(|| unreachable!());
        let mut undo = Log::default();
        self.reverse(&mut c.log, Some(&mut undo));
        self.reindex_if_large();
        c.log = undo;
        self.journal.head = c.number + 1;
        let number = c.number;
        self.journal.commits.push(c);
        Ok(Some(number))
    }
    /// Undoes, or redoes, up to the checkpoint. Returns the steps, in order.
    pub fn undo_to(&mut self, checkpoint: Checkpoint) -> Result<Vec<Step>, EditError> {
        let at = self.journal.mark(checkpoint)?.position;
        let mut steps = vec![];
        while self.journal.commits.last().is_some_and(|c| c.number >= at) {
            match self.undo()? {
                Some(n) => steps.push(Step::Undo(n)),
                None => break,
            }
        }
        while self.journal.undone.last().is_some_and(|c| c.number < at) {
            match self.redo()? {
                Some(n) => steps.push(Step::Redo(n)),
                None => break,
            }
        }
        Ok(steps)
    }
    /// The class each object in these changes has now, targets included, by object. Those that no instance
    /// describes now are left out: a [`Op::Delete`] has their class.
    pub fn classes_in(&self, ops: &[Op]) -> Vec<(ObjectId, ClassId)> {
        let targets = ops.iter().filter_map(Op::target);
        let mut all: Vec<_> = ops.iter().filter_map(Op::object).chain(targets).collect();
        all.sort_unstable();
        all.dedup();
        let class = |o| Some((o, self.object_by_id(o).class()?.id()));
        all.into_iter().filter_map(class).collect()
    }
    /// Records a commit made by a transaction.
    pub(crate) fn record(&mut self, log: Log, message: Option<String>, instances_before: usize) {
        self.journal.latest.clear();
        self.add_load();
        let instances = (instances_before, self.instances.len());
        let classes = self.classes_in(&log.ops);
        self.journal
            .add(log, classes, message, CommitKind::Edit, instances);
    }
    /// Records the instances from `first` on, just read, as one commit that undo removes. Does nothing
    /// unless a checkpoint is held or someone listens.
    pub fn record_load(&mut self, first: InstanceId, message: Option<&str>) {
        self.prepare_load(first, message);
        self.confirm_load();
    }
    /// The first half of [`record_load`](Self::record_load), for a load that still has to change
    /// something. The next commit records it before itself, and [`unload`](Self::unload) forgets it.
    pub fn prepare_load(&mut self, first: InstanceId, message: Option<&str>) {
        if !self.journal.collecting() {
            return;
        }
        let log = self.load_log(first);
        let instances = (first.index(), self.instances.len());
        let message = message.map(str::to_owned);
        let classes = self.classes_in(&log.ops);
        self.journal.load = Some(Load {
            log,
            classes,
            message,
            instances,
        });
    }
    /// Records what [`prepare_load`](Self::prepare_load) prepared, if no commit did.
    pub fn confirm_load(&mut self) {
        if self.journal.load.is_some() {
            self.journal.latest.clear();
            self.add_load();
        }
    }
    fn add_load(&mut self) {
        if let Some(l) = self.journal.load.take() {
            self.journal
                .add(l.log, l.classes, l.message, CommitKind::Load, l.instances);
        }
    }
    /// Removes the instances from `first` on, just read and not changed since. `ids` is what
    /// [`id_count`](Self::id_count) was before.
    pub fn unload(&mut self, first: InstanceId, ids: usize) {
        self.journal.load = None;
        let mut log = self.load_log(first);
        self.reverse(&mut log, None);
        // also those that the instances only referred to
        let new = (ids..self.core.ids.len()).map(|i| ObjectId(i as u32));
        self.forgotten.extend(new);
        self.reindex_if_large();
    }
    /// How many object ids there are, with those of objects that are gone.
    pub fn id_count(&self) -> usize {
        self.core.ids.len()
    }
    /// What undoes the instances from `first` on, just read.
    fn load_log(&self, first: InstanceId) -> Log {
        let first = first.index();
        let mut log = Log::default();
        for i in first..self.instances.len() {
            log.undo.push(Undo::Instance);
            let instance = InstanceId(i as u32);
            log.ops.push(Op::AddInstance { instance });
        }
        let mut seen: HashSet<ObjectId> = HashSet::new();
        for (t, tab) in self.core.tables.iter().enumerate() {
            if (tab.instance as usize) < first {
                continue;
            }
            let instance = InstanceId(tab.instance);
            for row in 0..tab.rows {
                let object = tab.objects[row as usize];
                if object == ObjectId::NONE {
                    continue;
                }
                let table = t as u32;
                log.undo.push(Undo::Added { table });
                let defines = tab.spelling[row as usize] == Spelling::Id
                    || tab.class.is_some_and(|c| {
                        let mut p = self.instance(instance).profiles();
                        p.any(|p| p.defines(c))
                    });
                let mut others = self.fragments_of(object).iter();
                let known =
                    others.any(|f| (self.core.tables[f.0 as usize].instance as usize) < first);
                log.ops.push(Op::Create {
                    object,
                    class: tab.class,
                    instance,
                    defines,
                    alone: seen.insert(object) && !known,
                });
                for col in &tab.cols {
                    let cells: Vec<Cell> = col.cells(row).collect();
                    if cells.is_empty() {
                        continue;
                    }
                    log.undo.push(Undo::Cells {
                        table,
                        row,
                        property: col.property,
                        old: RowCells::default(),
                    });
                    match col.property {
                        PropertyId::Attribute(attribute) => log.ops.push(Op::Set {
                            object,
                            attribute,
                            instance,
                            old: Values::default(),
                            new: Values(RowCells::from_cells(cells)),
                        }),
                        PropertyId::End(end) => {
                            for c in cells {
                                if let Cell::Object(target) = c {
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
                }
            }
        }
        log
    }
}

/// Whether an object was there before some changes, and is after: some instance describes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Existence {
    /// Before the first change.
    pub before: bool,
    /// After the last change.
    pub after: bool,
}
/// The existence of each object that an instance starts or stops to describe in `ops`, which are changes in
/// order. An object is created if it was not there before and is after, whatever a single instance does.
pub fn existence(ops: &[Op]) -> HashMap<ObjectId, Existence> {
    let mut found: HashMap<ObjectId, Existence> = HashMap::new();
    for op in ops {
        let (object, before, after) = match op {
            Op::Create { object, alone, .. } => (*object, !alone, true),
            Op::Delete { object, alone, .. } => (*object, true, !alone),
            _ => continue,
        };
        let e = found.entry(object).or_insert(Existence { before, after });
        e.after = after;
    }
    found
}

/// The commits that lead from a checkpoint to the state now.
pub(crate) struct Way<'j> {
    /// From the checkpoint on.
    pub commits: Vec<&'j Commit>,
    /// Whether the checkpoint is ahead: the commits are undone ones, the last one first.
    pub back: bool,
    /// Instances with a lower id were there at the checkpoint.
    pub instances: u32,
}
impl<'j> Way<'j> {
    /// What the instance was at the checkpoint, if it changed since: the first of the entries of a log is
    /// the one that is undone last.
    pub fn first<R>(&self, find: impl Fn(&'j Undo) -> Option<R>) -> Option<R> {
        let mut logs = self.commits.iter();
        logs.find_map(|c| c.log.undo.iter().find_map(&find))
    }
}
/// The changes on the way, in order.
pub(crate) fn path(way: &Way<'_>) -> Vec<Op> {
    let each = way.commits.iter();
    match way.back {
        false => each.flat_map(|c| c.ops.iter().cloned()).collect(),
        true => each
            .flat_map(|c| c.ops.iter().rev().map(Op::opposite))
            .collect(),
    }
}

/// The net effect of changes in order.
pub(crate) fn net(path: Vec<Op>) -> Vec<Op> {
    let exists = existence(&path);
    // what each key had first, and has last
    let mut sets: HashMap<(ObjectId, AttrId, InstanceId), (usize, Values, Values)> = HashMap::new();
    let mut links: HashMap<(ObjectId, EndId, ObjectId, InstanceId), (usize, i32)> = HashMap::new();
    let mut fragments: HashMap<(ObjectId, InstanceId), (usize, Vec<Op>)> = HashMap::new();
    let mut instances: Vec<(usize, Op)> = vec![];
    let mut headers: Vec<InstanceId> = vec![];
    for (i, op) in path.into_iter().enumerate() {
        match op {
            Op::Set {
                object,
                attribute,
                instance,
                old,
                new,
            } => {
                let e = sets.entry((object, attribute, instance));
                e.and_modify(|s| s.2 = new.clone()).or_insert((i, old, new));
            }
            Op::Link {
                object,
                end,
                target,
                instance,
            } => {
                links
                    .entry((object, end, target, instance))
                    .or_insert((i, 0))
                    .1 += 1
            }
            Op::Unlink {
                object,
                end,
                target,
                instance,
            } => {
                links
                    .entry((object, end, target, instance))
                    .or_insert((i, 0))
                    .1 -= 1
            }
            Op::Create {
                object, instance, ..
            }
            | Op::Delete {
                object, instance, ..
            } => {
                let e = fragments.entry((object, instance)).or_insert((i, vec![]));
                e.1.push(op);
            }
            Op::AddInstance { .. } | Op::RemoveInstance { .. } => instances.push((i, op)),
            Op::Header { instance } => {
                if !headers.contains(&instance) {
                    headers.push(instance);
                    instances.push((i, op));
                }
            }
        }
    }
    // nothing is left of an instance that was removed; one that was also added gives nothing
    let (mut removed, mut instances): (Vec<_>, Vec<_>) = instances
        .into_iter()
        .partition(|(_, op)| matches!(op, Op::RemoveInstance { .. }));
    let ids = |of: &[(usize, Op)]| -> HashSet<_> { of.iter().map(|x| x.1.instance()).collect() };
    let (added, gone) = (ids(&instances), ids(&removed));
    instances.retain(|x| !gone.contains(&x.1.instance()));
    removed.retain(|x| !added.contains(&x.1.instance()));
    headers.retain(|i| !gone.contains(i));
    let mut first: Vec<(usize, Op)> = instances;
    let mut middle: Vec<(usize, Op)> = vec![];
    let mut last: Vec<(usize, Op)> = vec![];
    for ((object, attribute, instance), (i, old, new)) in sets {
        if old != new {
            middle.push((
                i,
                Op::Set {
                    object,
                    attribute,
                    instance,
                    old,
                    new,
                },
            ));
        }
    }
    for ((object, end, target, instance), (i, n)) in links {
        let op = match n.signum() {
            1 => Op::Link {
                object,
                end,
                target,
                instance,
            },
            -1 => Op::Unlink {
                object,
                end,
                target,
                instance,
            },
            _ => continue,
        };
        middle.push((i, op));
    }
    for (_, (i, ops)) in fragments {
        // a fragment is there or not: only the first and the last state count
        let (Some(a), Some(b)) = (ops.first(), ops.last()) else {
            continue;
        };
        match (a, b) {
            (Op::Create { .. }, Op::Create { .. }) => first.push((i, b.clone())),
            (Op::Delete { .. }, Op::Delete { .. }) => last.push((i, a.clone())),
            // created and deleted again
            (Op::Create { .. }, _) => {}
            // deleted and created again: the same unless the class changed
            (
                Op::Delete {
                    class: c1,
                    defines: d1,
                    ..
                },
                Op::Create {
                    class: c2,
                    defines: d2,
                    ..
                },
            ) if (c1, d1) != (c2, d2) => {
                // in this order: the sort keeps it
                first.push((i, a.clone()));
                first.push((i, b.clone()));
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for mut part in [first, middle, last, removed] {
        part.sort_by_key(|p| p.0);
        out.extend(part.into_iter().map(|p| p.1));
    }
    // an object that is new is so in its first change, and one that is gone in its last
    let mut seen: HashSet<ObjectId> = HashSet::new();
    for op in &mut out {
        if let Op::Create { object, alone, .. } = op {
            *alone = !exists[object].before && seen.insert(*object);
        }
    }
    seen.clear();
    for op in out.iter_mut().rev() {
        if let Op::Delete { object, alone, .. } = op {
            *alone = !exists[object].after && seen.insert(*object);
        }
    }
    out
}
