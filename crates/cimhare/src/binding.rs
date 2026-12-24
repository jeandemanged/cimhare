// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What the language bindings share. Not for Rust programs: it can change at any time.
#![allow(missing_docs)]

use crate::io::{
    self, Input, Loaded, ReadError, ReadOptions, WriteError, WriteOptions, WriteReport,
};
use crate::meta::{
    self, AttrId, ClassId, Datatype, Diagnostic, EndId, ProfileSet, PropertyId, Registry, Source,
};
use crate::names;
use crate::store::{
    Checkpoint, CommitKind, Dataset, DeleteMode, Deletion, EditError, InstanceId, Object, ObjectId,
    Op, Problem, StatementValue, Step, Transaction, Value,
};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, TryLockError};
use std::time::SystemTime;

/// Imports files, or all `.rdf` files of directories. `name` is the first path by default.
pub fn load_profiles(
    name: Option<&str>,
    paths: &[PathBuf],
    cache: bool,
) -> Result<(Arc<ProfileSet>, Vec<Diagnostic>), meta::Error> {
    let source = |p: &PathBuf| match p.is_dir() {
        true => Source::dir(p),
        false => Source::file(p),
    };
    let sources: Vec<_> = paths.iter().map(source).collect();
    let first = || paths.first().map(|p| p.display().to_string());
    let name = name.map_or_else(|| first().unwrap_or_default(), str::to_owned);
    let mut registry = Registry::new();
    match cache_dir().filter(|_| cache) {
        Some(dir) => registry.load_cached(&name, &sources, &dir),
        None => registry.load(&name, &sources),
    }
}

/// The cache directory of the user, or `None` if the environment names none.
pub fn cache_dir() -> Option<PathBuf> {
    let var = |n| {
        std::env::var_os(n)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let dir = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Caches"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache")))
    };
    dir.map(|d| d.join("cimhare"))
}

/// A warning of any source.
#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: String,
    pub file: String,
    /// 0 if it is not about a line.
    pub line: u32,
    pub message: String,
    pub count: usize,
}

/// A dataset that several threads can use.
#[derive(Debug)]
pub struct Model {
    state: RwLock<State>,
    listeners: Listeners,
}

/// What a listener hears.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EventKind {
    Commit,
    Undo,
    Redo,
}
/// A commit, undo or redo, for listeners and history.
#[derive(Clone, Debug)]
pub struct Event {
    pub kind: EventKind,
    /// The commit made, undone or redone.
    pub number: u64,
    pub time: SystemTime,
    pub message: Option<String>,
    pub commit: CommitKind,
    /// The changes; for an undo, those that undid it.
    pub ops: Arc<[Op]>,
    /// The class each object had right after the commit, by object: see [`Dataset::classes_in`].
    pub classes: Arc<[(ObjectId, ClassId)]>,
}
/// Changes with the class of each object: see [`Dataset::classes_in`].
pub type Net = (Vec<Op>, Vec<(ObjectId, ClassId)>);
type Listener = Arc<dyn Fn(&Model, &Event) + Send + Sync>;
#[derive(Default)]
struct Listeners {
    all: Mutex<Vec<(u64, Listener)>>,
    next: AtomicU64,
    queue: Mutex<VecDeque<Event>>,
    /// Whether a thread delivers the queue.
    busy: AtomicBool,
}
impl std::fmt::Debug for Listeners {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.all.lock().map_or(0, |a| a.len());
        write!(f, "Listeners({n})")
    }
}
/// The event of a commit, undone or redone, as the journal has it.
fn event(ds: &Dataset, kind: EventKind, number: u64) -> Option<Event> {
    let c = ds.journal().commit(number)?;
    let ops: Arc<[Op]> = match kind {
        EventKind::Undo => c.ops.iter().rev().map(Op::opposite).collect(),
        EventKind::Commit | EventKind::Redo => c.ops.iter().cloned().collect(),
    };
    Some(Event {
        kind,
        number,
        time: c.time,
        message: c.message.clone(),
        commit: c.kind,
        ops,
        classes: c.classes.as_slice().into(),
    })
}
#[derive(Debug)]
struct State {
    /// `None` only if adding files panicked.
    dataset: Option<Dataset>,
    warnings: Vec<Notice>,
}

/// Why a call on a [`Model`] failed.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error(transparent)]
    Profiles(#[from] meta::Error),
    #[error(transparent)]
    Read(#[from] ReadError),
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error("the dataset cannot be used: an earlier call failed inside cimhare")]
    Broken,
}

/// A new value. `None` in [`Change`] removes the attribute.
#[derive(Clone, PartialEq, Debug)]
pub enum NewValue {
    Float(f64),
    /// Also for floats.
    Integer(i64),
    Boolean(bool),
    /// Also for enumerations: the local name or IRI of the literal.
    Text(String),
    LangText(String, String),
}
/// One change. Objects to create get their id first from [`Model::reserve`].
#[derive(Clone, Debug)]
pub enum Change {
    /// `None` removes the attribute, from all instances without `instance`. For a value, the store then
    /// chooses.
    Set {
        object: ObjectId,
        attribute: AttrId,
        value: Option<NewValue>,
        instance: Option<InstanceId>,
    },
    /// Adds a link. Without `instance` the store chooses.
    Link {
        object: ObjectId,
        end: EndId,
        target: ObjectId,
        instance: Option<InstanceId>,
    },
    Unlink {
        object: ObjectId,
        end: EndId,
        target: ObjectId,
    },
    /// Makes these the targets of an end, and only these.
    Links {
        object: ObjectId,
        end: EndId,
        targets: Vec<ObjectId>,
    },
    /// Creates the object with a reserved id. Without `instance` the store chooses.
    Create {
        object: ObjectId,
        class: ClassId,
        instance: Option<InstanceId>,
    },
    /// Gives a created object its mRID in the instance that defines it, or in the one that describes it if
    /// none defines it, if a profile of that instance makes the attribute mandatory.
    Mrid { object: ObjectId, attribute: AttrId },
    /// Adds an object with a reserved id to an instance, without defining it.
    Describe {
        object: ObjectId,
        class: ClassId,
        instance: InstanceId,
    },
    /// Replaces a field of a model header: see [`io::set_header_field`].
    Header {
        instance: InstanceId,
        field: io::HeaderField,
        values: Vec<String>,
    },
    Delete {
        objects: Vec<ObjectId>,
        cascade: bool,
    },
    /// Removes a file with all it says: see [`Transaction::remove_instance`](cimhare_store::Transaction::remove_instance).
    Remove { instance: InstanceId },
}

/// One thing files say about an object.
pub struct Said<'d> {
    /// Short name; the IRI if another property of the object has the same one, or if undeclared.
    pub name: String,
    /// `None` if the profiles do not declare it for the object.
    pub property: Option<PropertyId>,
    pub value: SaidValue<'d>,
}
pub enum SaidValue<'d> {
    Value(Value<'d>),
    Target(ObjectId),
    Undeclared(StatementValue<'d>),
}
/// Everything the files say about an object, in the order of the files, each once: attributes, then
/// targets by association, then undeclared properties.
pub fn everything<'d>(set: &ProfileSet, o: Object<'d>) -> Vec<Said<'d>> {
    // a short name that two properties have is no use as a key
    let mut short: std::collections::HashMap<&str, PropertyId> = Default::default();
    let mut key = |p: PropertyId| {
        let iri = names::iri(set, p);
        match *short.entry(names::short(iri)).or_insert(p) == p {
            true => names::short(iri).to_owned(),
            false => iri.to_owned(),
        }
    };
    let (mut values, mut undeclared) = (vec![], vec![]);
    let mut targets: Vec<(EndId, Vec<ObjectId>)> = vec![];
    for f in o.fragments() {
        for v in f.attributes() {
            if !values.contains(&v) {
                values.push(v);
            }
        }
        for (e, t) in f.references() {
            match targets.iter_mut().find(|x| x.0 == e) {
                Some((_, all)) if all.contains(&t) => {}
                Some((_, all)) => all.push(t),
                None => targets.push((e, vec![t])),
            }
        }
        for s in f.undeclared() {
            if !undeclared.contains(&s) {
                undeclared.push(s);
            }
        }
    }
    let mut all = vec![];
    for (a, v) in values {
        let p = PropertyId::Attribute(a);
        all.push(Said {
            name: key(p),
            property: Some(p),
            value: SaidValue::Value(v),
        });
    }
    for (e, ids) in targets {
        let p = PropertyId::End(e);
        let name = key(p);
        all.extend(ids.into_iter().map(|t| Said {
            name: name.clone(),
            property: Some(p),
            value: SaidValue::Target(t),
        }));
    }
    all.extend(undeclared.into_iter().map(|s| Said {
        name: s.predicate.to_owned(),
        property: None,
        value: SaidValue::Undeclared(s.value),
    }));
    all
}

impl Model {
    pub fn read(
        sets: &[Arc<ProfileSet>],
        inputs: &[Input],
        options: &ReadOptions,
    ) -> Result<Model, ModelError> {
        let mut registry = Registry::new();
        for s in sets {
            // the same set given twice is no reason to fail
            if registry.profile_sets().any(|known| Arc::ptr_eq(known, s)) {
                continue;
            }
            registry.add(Arc::clone(s))?;
        }
        let Loaded {
            dataset,
            warnings,
            problems,
            conflicts,
        } = io::read(&registry, inputs, options)?;
        let warnings = notices(&dataset, warnings, problems, &conflicts);
        let state = State {
            dataset: Some(dataset),
            warnings,
        };
        Ok(Model {
            state: RwLock::new(state),
            listeners: Listeners::default(),
        })
    }

    /// Runs `f` on the dataset. Must not be nested: an edit that waits in between would block both.
    pub fn with<R>(&self, f: impl FnOnce(&Dataset, &[Notice]) -> R) -> Result<R, ModelError> {
        let state = self.state.read().map_err(|_| ModelError::Broken)?;
        let dataset = state.dataset.as_ref().ok_or(ModelError::Broken)?;
        Ok(f(dataset, &state.warnings))
    }

    /// Like [`with`](Self::with) if that needs no waiting, otherwise gives `f` back.
    pub fn try_with<R, F>(&self, f: F) -> Result<Result<R, ModelError>, F>
    where
        F: FnOnce(&Dataset, &[Notice]) -> R,
    {
        match self.state.try_read() {
            Ok(state) => Ok(match state.dataset.as_ref() {
                Some(dataset) => Ok(f(dataset, &state.warnings)),
                None => Err(ModelError::Broken),
            }),
            Err(TryLockError::Poisoned(_)) => Ok(Err(ModelError::Broken)),
            Err(TryLockError::WouldBlock) => Err(f),
        }
    }

    /// Adds files. If it fails, nothing has changed.
    pub fn add(&self, inputs: &[Input], options: &ReadOptions) -> Result<(), ModelError> {
        let mut state = self.state.write().map_err(|_| ModelError::Broken)?;
        let dataset = state.dataset.take().ok_or(ModelError::Broken)?;
        let before = dataset.journal().next_number();
        match io::read_more(dataset, inputs, options) {
            Ok(loaded) => {
                let (warnings, problems) = (loaded.warnings, loaded.problems);
                let new = notices(&loaded.dataset, warnings, problems, &loaded.conflicts);
                state.warnings.extend(new);
                let events = self.committed(&loaded.dataset, before);
                state.dataset = Some(loaded.dataset);
                drop(state);
                self.deliver(events);
                Ok(())
            }
            Err(e) => {
                let (dataset, e) = *e;
                state.dataset = Some(dataset);
                Err(e.into())
            }
        }
    }

    /// Applies difference models as one commit. If it fails, nothing has changed.
    pub fn apply_differences(
        &self,
        inputs: &[Input],
        options: &ReadOptions,
    ) -> Result<io::Applied, ModelError> {
        let (applied, events) = {
            let mut state = self.state.write().map_err(|_| ModelError::Broken)?;
            let state = &mut *state;
            let ds = state.dataset.as_mut().ok_or(ModelError::Broken)?;
            let before = ds.journal().next_number();
            let applied = io::apply(ds, inputs, options)?;
            let new = notices(ds, applied.warnings.clone(), vec![], &[]);
            state.warnings.extend(new);
            (applied, self.committed(ds, before))
        };
        self.deliver(events);
        Ok(applied)
    }

    /// Writes a zip if the path ends in `.zip`, the whole dataset in the binary format if it ends in
    /// `.chb` or if [`WriteOptions::format`] is [`Format::Binary`](io::Format::Binary), otherwise a
    /// directory. The binary format writes no headers, and its report lists no files.
    pub fn write(&self, path: &Path, options: &WriteOptions) -> Result<WriteReport, ModelError> {
        let extension = |x: &str| path.extension().is_some_and(|e| e.eq_ignore_ascii_case(x));
        if options.format.is_whole_dataset() || extension("chb") {
            let state = self.state.read().map_err(|_| ModelError::Broken)?;
            let ds = state.dataset.as_ref().ok_or(ModelError::Broken)?;
            let options = WriteOptions {
                format: io::Format::Binary,
                ..WriteOptions::default()
            };
            io::write_file(ds, path, &options)?;
            return Ok(WriteReport::default());
        }
        let zip = extension("zip");
        let (report, events) = {
            let mut state = self.state.write().map_err(|_| ModelError::Broken)?;
            let ds = state.dataset.as_mut().ok_or(ModelError::Broken)?;
            let before = ds.journal().next_number();
            let report = match zip {
                true => io::write_zip(ds, path, options),
                false => io::write_dir(ds, path, options),
            }?;
            (report, self.committed(ds, before))
        };
        self.deliver(events);
        Ok(report)
    }

    /// Writes difference models since a checkpoint: see [`write_differences`](io::write_differences).
    pub fn write_differences_since(
        &self,
        checkpoint: Checkpoint,
        path: &Path,
        options: &WriteOptions,
    ) -> Result<WriteReport, ModelError> {
        let mut state = self.state.write().map_err(|_| ModelError::Broken)?;
        let base = io::Base::Since(checkpoint);
        let (report, events) = self.write_differences(&mut state, base, path, options)?;
        drop(state);
        self.deliver(events);
        Ok(report)
    }
    /// The same from the files of another model.
    pub fn write_differences_from(
        &self,
        base: &Model,
        path: &Path,
        options: &WriteOptions,
    ) -> Result<WriteReport, ModelError> {
        if std::ptr::eq(self, base) {
            let message =
                "the base is the dataset itself: read it a second time, or use a checkpoint";
            return Err(WriteError::Unsuitable(message.into()).into());
        }
        // always in the same order: another thread can do the opposite
        let first = std::ptr::from_ref(self) < std::ptr::from_ref(base);
        let own = || self.state.write().map_err(|_| ModelError::Broken);
        let other = || base.state.read().map_err(|_| ModelError::Broken);
        let (mut state, old) = if first {
            let state = own()?;
            (state, other()?)
        } else {
            let old = other()?;
            (own()?, old)
        };
        let from = old.dataset.as_ref().ok_or(ModelError::Broken)?;
        let base = io::Base::Dataset(from);
        let (report, events) = self.write_differences(&mut state, base, path, options)?;
        // listeners can use both
        drop(state);
        drop(old);
        self.deliver(events);
        Ok(report)
    }
    fn write_differences(
        &self,
        state: &mut State,
        base: io::Base<'_>,
        path: &Path,
        options: &WriteOptions,
    ) -> Result<(WriteReport, Vec<Event>), ModelError> {
        let ds = state.dataset.as_mut().ok_or(ModelError::Broken)?;
        let before = ds.journal().next_number();
        let report = io::write_differences(ds, base, path, options)?;
        Ok((report, self.committed(ds, before)))
    }

    /// Says whether [`apply`](Self::apply) would accept the changes. Deletions and removed mandatory
    /// links are only checked by `apply`, as later changes can make them right.
    pub fn check(&self, changes: &[Change]) -> Result<(), ModelError> {
        self.transaction(changes, |_| Ok(())).map(|_| ())
    }
    /// Applies all changes, or none. Returns what each deletion did.
    pub fn apply(&self, changes: &[Change]) -> Result<Vec<Deletion>, ModelError> {
        self.apply_with(changes, None)
    }
    /// Like [`apply`](Self::apply), with a message for the journal.
    pub fn apply_with(
        &self,
        changes: &[Change],
        message: Option<&str>,
    ) -> Result<Vec<Deletion>, ModelError> {
        let (deletions, events) = self.transaction(changes, |t| match message {
            Some(m) => t.commit_with(m),
            None => t.commit(),
        })?;
        self.deliver(events);
        Ok(deletions)
    }

    // --- journal

    pub fn checkpoint(&self, label: Option<&str>) -> Result<Checkpoint, ModelError> {
        self.edit_dataset(|ds| Ok(ds.checkpoint(label)))
    }
    pub fn release(&self, checkpoint: Checkpoint) -> Result<(), ModelError> {
        self.edit_dataset(|ds| {
            ds.release(checkpoint);
            Ok(())
        })
    }
    /// Held checkpoints, oldest first: the checkpoint, its label, whether it is valid.
    pub fn checkpoints(&self) -> Result<Vec<(Checkpoint, Option<String>, bool)>, ModelError> {
        self.with(|ds, _| {
            let all = ds.checkpoints();
            all.map(|(c, l, v)| (c, l.map(str::to_owned), v)).collect()
        })
    }
    /// The commits since the checkpoint, oldest first.
    pub fn history(&self, since: Checkpoint) -> Result<Vec<Event>, ModelError> {
        self.with(|ds, _| {
            let commits = ds.history(since)?;
            let numbers: Vec<_> = commits.map(|c| c.number).collect();
            let each = numbers.into_iter();
            Ok(each
                .filter_map(|n| event(ds, EventKind::Commit, n))
                .collect())
        })?
    }
    pub fn changes_since(&self, since: Checkpoint) -> Result<Net, ModelError> {
        self.with(|ds, _| {
            let ops = ds.changes_since(since)?;
            let classes = ds.classes_in(&ops);
            Ok((ops, classes))
        })?
    }
    /// Undoes the last commit; `None` if there is nothing to undo.
    pub fn undo(&self) -> Result<Option<u64>, ModelError> {
        let steps = self.steps(|ds| Ok(ds.undo()?.map(Step::Undo).into_iter().collect()))?;
        Ok(steps.first().map(|s| match s {
            Step::Undo(n) | Step::Redo(n) => *n,
        }))
    }
    pub fn redo(&self) -> Result<Option<u64>, ModelError> {
        let steps = self.steps(|ds| Ok(ds.redo()?.map(Step::Redo).into_iter().collect()))?;
        Ok(steps.first().map(|s| match s {
            Step::Undo(n) | Step::Redo(n) => *n,
        }))
    }
    pub fn undo_to(&self, checkpoint: Checkpoint) -> Result<Vec<Step>, ModelError> {
        self.steps(|ds| Ok(ds.undo_to(checkpoint)?))
    }
    fn steps(
        &self,
        f: impl FnOnce(&mut Dataset) -> Result<Vec<Step>, ModelError>,
    ) -> Result<Vec<Step>, ModelError> {
        let (steps, events) = self.edit_dataset(|ds| {
            let steps = f(ds)?;
            let events = steps.iter().filter_map(|s| match s {
                Step::Undo(n) => event(ds, EventKind::Undo, *n),
                Step::Redo(n) => event(ds, EventKind::Redo, *n),
            });
            let events = match self.has_listeners() {
                true => events.collect(),
                false => vec![],
            };
            Ok((steps, events))
        })?;
        self.deliver(events);
        Ok(steps)
    }
    fn edit_dataset<R>(
        &self,
        f: impl FnOnce(&mut Dataset) -> Result<R, ModelError>,
    ) -> Result<R, ModelError> {
        let mut state = self.state.write().map_err(|_| ModelError::Broken)?;
        let dataset = state.dataset.as_mut().ok_or(ModelError::Broken)?;
        f(dataset)
    }

    // --- listeners

    /// Calls `f` after each commit, undo and redo, in order, with no lock held. Returns an id for
    /// [`unsubscribe`](Self::unsubscribe).
    ///
    /// Events are delivered one at a time: if `f` changes the dataset, or another thread does, that
    /// event comes after the current one has reached every listener. It is delivered by the thread
    /// that is delivering, which may not be the one that made the change.
    pub fn subscribe(
        &self,
        f: impl Fn(&Model, &Event) + Send + Sync + 'static,
    ) -> Result<u64, ModelError> {
        let l = &self.listeners;
        let id = l.next.fetch_add(1, Ordering::Relaxed);
        let mut all = l.all.lock().map_err(|_| ModelError::Broken)?;
        all.push((id, Arc::new(f)));
        drop(all);
        self.edit_dataset(|ds| {
            ds.set_listening(true);
            Ok(())
        })?;
        Ok(id)
    }
    pub fn unsubscribe(&self, id: u64) -> Result<(), ModelError> {
        let mut all = self.listeners.all.lock().map_err(|_| ModelError::Broken)?;
        all.retain(|l| l.0 != id);
        let none = all.is_empty();
        drop(all);
        if none {
            self.edit_dataset(|ds| {
                ds.set_listening(false);
                Ok(())
            })?;
        }
        Ok(())
    }
    fn has_listeners(&self) -> bool {
        self.listeners.all.lock().is_ok_and(|a| !a.is_empty())
    }
    /// The events of the commits made since `before`, if someone listens.
    fn committed(&self, ds: &Dataset, before: u64) -> Vec<Event> {
        if !self.has_listeners() {
            return vec![];
        }
        let made = ds.journal().since(before);
        made.filter_map(|c| event(ds, EventKind::Commit, c.number))
            .collect()
    }
    fn deliver(&self, events: Vec<Event>) {
        let l = &self.listeners;
        if events.is_empty() {
            return;
        }
        let Ok(mut queue) = l.queue.lock() else {
            return;
        };
        queue.extend(events);
        drop(queue);
        loop {
            if l.busy.swap(true, Ordering::AcqRel) {
                // another call delivers it, also when that is a listener up the stack
                return;
            }
            loop {
                let next = l.queue.lock().ok().and_then(|mut q| q.pop_front());
                let Some(e) = next else { break };
                let now: Vec<Listener> = match l.all.lock() {
                    Ok(all) => all.iter().map(|x| Arc::clone(&x.1)).collect(),
                    Err(_) => vec![],
                };
                for f in now {
                    f(self, &e);
                }
            }
            l.busy.store(false, Ordering::Release);
            // an event may have come after the queue was found empty
            if l.queue.lock().map_or(true, |q| q.is_empty()) {
                return;
            }
        }
    }
    /// An id for an object to create. See [`Dataset::reserve`].
    pub fn reserve(&self, iri: Option<&str>) -> Result<ObjectId, ModelError> {
        let mut state = self.state.write().map_err(|_| ModelError::Broken)?;
        let dataset = state.dataset.as_mut().ok_or(ModelError::Broken)?;
        Ok(dataset.reserve(iri)?)
    }
    /// Adds an empty model with a header, at once.
    pub fn add_model(&self, model: &io::NewModel) -> Result<InstanceId, ModelError> {
        let mut state = self.state.write().map_err(|_| ModelError::Broken)?;
        let dataset = state.dataset.as_mut().ok_or(ModelError::Broken)?;
        let before = dataset.journal().next_number();
        let mut t = dataset.edit();
        let id = io::add_model(&mut t, model)?;
        t.commit()?;
        let events = self.committed(dataset, before);
        drop(state);
        self.deliver(events);
        Ok(id)
    }
    fn transaction(
        &self,
        changes: &[Change],
        end: impl FnOnce(Transaction<'_>) -> Result<(), EditError>,
    ) -> Result<(Vec<Deletion>, Vec<Event>), ModelError> {
        let mut state = self.state.write().map_err(|_| ModelError::Broken)?;
        let dataset = state.dataset.as_mut().ok_or(ModelError::Broken)?;
        let before = dataset.journal().next_number();
        let set = Arc::clone(dataset.profile_set());
        let mut t = dataset.edit();
        let mut deletions = vec![];
        for c in changes {
            match c {
                Change::Set {
                    object,
                    attribute,
                    value,
                    instance,
                } => {
                    let Some(value) = value else {
                        match instance {
                            Some(i) => t.unset_in(*i, *object, *attribute),
                            None => t.unset(*object, *attribute),
                        };
                        continue;
                    };
                    let value = value_for(&set, *attribute, value);
                    match instance {
                        Some(i) => t.set_in(*i, *object, *attribute, value)?,
                        None => t.set(*object, *attribute, value)?,
                    }
                }
                Change::Link {
                    object,
                    end,
                    target,
                    instance,
                } => match instance {
                    Some(i) => t.link_in(*i, *object, *end, *target)?,
                    None => t.link(*object, *end, *target)?,
                },
                Change::Unlink {
                    object,
                    end,
                    target,
                } => {
                    t.unlink(*object, *end, *target)?;
                }
                Change::Links {
                    object,
                    end,
                    targets,
                } => {
                    let now = t.dataset().object_by_id(*object).targets(*end);
                    let now: Vec<_> = now.map(|o| o.id()).collect();
                    for old in now.iter().filter(|o| !targets.contains(o)) {
                        t.unlink(*object, *end, *old)?;
                    }
                    for new in targets {
                        t.link(*object, *end, *new)?;
                    }
                }
                Change::Create {
                    object,
                    class,
                    instance,
                } => {
                    let iri = t.dataset().object_by_id(*object).iri();
                    match instance {
                        Some(i) => t.create_in(*i, *class, Some(&iri))?,
                        None => t.create(*class, Some(&iri))?,
                    };
                }
                Change::Mrid { object, attribute } => {
                    let property = PropertyId::Attribute(*attribute);
                    let o = t.dataset().object_by_id(*object);
                    if !o.is_resolved() {
                        // it is created by an earlier change
                        return Err(EditError::NotDefined(o.iri()).into());
                    }
                    let defined = o.is_defined();
                    let usable = o.fragments().filter(|f| f.defines() || !defined);
                    let mandatory = usable.map(|f| f.instance()).find(|i| {
                        let mut all = i.profiles().filter_map(|p| p.multiplicity(property));
                        all.any(|m| m.min > 0)
                    });
                    if let Some(i) = mandatory.map(|i| i.id()) {
                        let mrid = o.mrid();
                        t.set_in(i, *object, *attribute, Value::Text(&mrid))?;
                    }
                }
                Change::Describe {
                    object,
                    class,
                    instance,
                } => {
                    let iri = t.dataset().object_by_id(*object).iri();
                    t.describe_in(*instance, &iri, *class)?;
                }
                Change::Header {
                    instance,
                    field,
                    values,
                } => {
                    let values: Vec<&str> = values.iter().map(String::as_str).collect();
                    io::set_header_field(&mut t, *instance, *field, &values)?;
                }
                Change::Remove { instance } => t.remove_instance(*instance)?,
                Change::Delete { objects, cascade } => {
                    let mode = match cascade {
                        true => DeleteMode::Cascade,
                        false => DeleteMode::Refuse,
                    };
                    deletions.push(t.delete(objects, mode));
                }
            }
        }
        end(t)?;
        Ok((deletions, self.committed(dataset, before)))
    }
}

/// The value in the type of the attribute, if it can stand for one. Otherwise as it is, and the store
/// refuses it.
fn value_for<'v>(set: &ProfileSet, attribute: AttrId, value: &'v NewValue) -> Value<'v> {
    let datatype = set.attribute(attribute).datatype();
    match (value, datatype) {
        (
            NewValue::Integer(x),
            Datatype::Primitive(meta::Primitive::Float | meta::Primitive::Decimal),
        ) => Value::Float(*x as f64),
        (NewValue::Text(t), Datatype::Enumeration(e)) => set
            .enumeration(e)
            .literals()
            .find(|l| l.local_name() == t || l.iri() == t)
            .map_or(Value::Text(t), |l| Value::Literal(l.id())),
        (NewValue::Float(x), _) => Value::Float(*x),
        (NewValue::Integer(x), _) => Value::Integer(*x),
        (NewValue::Boolean(x), _) => Value::Boolean(*x),
        (NewValue::Text(t), _) => Value::Text(t),
        (NewValue::LangText(text, language), _) => Value::LangText { text, language },
    }
}

/// Short name of a kind of conflict, for the bindings.
pub fn misfit_kind(m: &io::Misfit) -> &'static str {
    match m.kind {
        io::MisfitKind::Missing => "missing",
        io::MisfitKind::Occupied => "occupied",
        _ => "left",
    }
}
/// Where the differences of a failed call did not fit.
pub fn misfits(e: &ModelError) -> Vec<io::DifferenceConflict> {
    let ModelError::Read(ReadError::Conflicts { file, conflicts }) = e else {
        return vec![];
    };
    let one = |m: &io::Misfit| io::DifferenceConflict {
        file: file.clone(),
        misfit: m.clone(),
    };
    conflicts.iter().map(one).collect()
}

fn notices(
    ds: &Dataset,
    warnings: Vec<io::Warning>,
    problems: Vec<Problem>,
    conflicts: &[io::DifferenceConflict],
) -> Vec<Notice> {
    let of_files = warnings.into_iter().map(|w| Notice {
        kind: format!("{:?}", w.kind),
        file: w.location.source,
        line: w.location.line,
        message: w.message,
        count: w.count,
    });
    let of_all = problems.into_iter().map(|p| Notice {
        kind: format!("{:?}", p.kind),
        file: ds.instance(p.instance).info().name.clone(),
        line: 0,
        message: p.message,
        count: 1,
    });
    let of_differences = conflicts.iter().map(|c| Notice {
        kind: "DifferenceConflict".into(),
        file: c.file.clone(),
        line: 0,
        message: c.misfit.to_string(),
        count: 1,
    });
    of_files.chain(of_all).chain(of_differences).collect()
}

/// Unit as text, such as `kV`.
pub fn unit(set: &ProfileSet, property: PropertyId) -> Option<String> {
    let PropertyId::Attribute(a) = property else {
        return None;
    };
    let unit = set.attribute(a).unit()?;
    let known = |u: Option<&str>| u.filter(|u| *u != "none").map(str::to_owned);
    let symbol = known(unit.symbol)?;
    Some(known(unit.multiplier).unwrap_or_default() + &symbol)
}

/// Finds an attribute of the class of an object.
pub fn attribute_of(
    ds: &Dataset,
    object: ObjectId,
    name: &str,
) -> Result<AttrId, names::NameError> {
    let o = ds.object_by_id(object);
    let Some(class) = o.class() else {
        return Err(names::NameError::Unknown {
            name: name.into(),
            place: format!("{} (its class is not known)", o.iri()),
            similar: vec![],
        });
    };
    match names::property(class, name)? {
        PropertyId::Attribute(a) => Ok(a),
        PropertyId::End(_) => Err(names::NameError::WrongKind {
            name: name.into(),
            expected: "an attribute",
        }),
    }
}
