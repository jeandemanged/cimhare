// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What the Python objects of one profile set or one dataset have in common.

use crate::errors;
use cimhare::binding::{Change, Model, ModelError, Notice};
use cimhare::meta::{AttrId, Class, ClassId, EndId, LiteralId, ProfileSet, PropertyId};
use cimhare::names::{self, NameError};
use cimhare::store::{Dataset, Deletion, ObjectId};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::PyType;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, ThreadId};

/// An `Arc` that is equal only to itself.
pub(crate) struct Shared<T>(Arc<T>);
impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(value))
    }
}
impl<T> Shared<T> {
    pub fn weak(&self) -> std::sync::Weak<T> {
        Arc::downgrade(&self.0)
    }
    pub fn upgrade(weak: &std::sync::Weak<T>) -> Option<Self> {
        weak.upgrade().map(Self)
    }
}
impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}
impl<T> Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl<T> Eq for Shared<T> {}
impl<T> Hash for Shared<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).cast::<()>().hash(state);
    }
}

/// A property as objects show it.
#[derive(Clone, Copy)]
pub(crate) enum Member {
    Attribute(AttrId),
    /// At most one target.
    One(EndId),
    /// Several targets are allowed. With their class.
    Many(EndId, ClassId),
}

/// A profile set with an index of names.
pub(crate) struct Meta {
    pub set: Arc<ProfileSet>,
    /// For each class all names of its properties. `None` if a name is not unique.
    members: Vec<OnceLock<HashMap<Box<str>, Option<Member>>>>,
    /// Classes by local name, without names that several have.
    classes: HashMap<Box<str>, ClassId>,
    /// Python values of the literals, made when needed: they are the same in all objects.
    enum_values: Vec<PyOnceLock<Py<PyAny>>>,
}
impl Meta {
    pub fn new(set: Arc<ProfileSet>) -> Self {
        let members = set.classes().map(|_| OnceLock::new()).collect();
        let enum_values = set.enumerations().flat_map(|e| e.literals());
        let enum_values = enum_values.map(|_| PyOnceLock::new()).collect();
        let mut classes: HashMap<Box<str>, Option<ClassId>> = HashMap::new();
        for c in set.classes() {
            let entry = classes.entry(c.local_name().into());
            entry.and_modify(|id| *id = None).or_insert(Some(c.id()));
        }
        let classes = classes.into_iter().filter_map(|(n, id)| Some((n, id?)));
        let classes = classes.collect();
        Self {
            set,
            members,
            classes,
            enum_values,
        }
    }
    /// The `EnumValue` for a literal.
    pub fn enum_value(&self, py: Python<'_>, l: LiteralId) -> PyResult<Py<PyAny>> {
        static CLASS: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
        let new = || {
            let l = self.set.literal(l);
            let class = crate::value::python_class(py, &CLASS, "EnumValue")?;
            Ok::<_, PyErr>(class.call1((l.local_name(), l.iri()))?.unbind())
        };
        let value = self.enum_values[l.index() as usize].get_or_try_init(py, new)?;
        Ok(value.clone_ref(py))
    }
    pub fn class(&self, id: ClassId) -> Class<'_> {
        self.set.class(id)
    }
    /// Finds a class by local name or IRI.
    pub fn find_class(&self, name: &str) -> Result<ClassId, NameError> {
        match self.classes.get(name) {
            Some(id) => Ok(*id),
            None => names::class(&self.set, name).map(Class::id),
        }
    }
    /// Finds a property of a class by short name, qualified name or IRI.
    pub fn member(&self, class: ClassId, name: &str) -> Result<Member, NameError> {
        let index = self.members[class.index() as usize].get_or_init(|| self.index(class));
        match index.get(name) {
            Some(Some(m)) => Ok(*m),
            // says what is wrong
            _ => names::property(self.class(class), name).map(|p| self.describe(p)),
        }
    }
    fn index(&self, class: ClassId) -> HashMap<Box<str>, Option<Member>> {
        let mut found: HashMap<&str, Option<PropertyId>> = HashMap::new();
        for (p, iri) in names::properties(self.class(class)) {
            for name in [names::short(iri), names::local(iri), iri] {
                let entry = found.entry(name).or_insert(Some(p));
                if *entry != Some(p) {
                    *entry = None;
                }
            }
        }
        let describe = |p: Option<PropertyId>| p.map(|p| self.describe(p));
        found
            .into_iter()
            .map(|(name, p)| (name.into(), describe(p)))
            .collect()
    }
    fn describe(&self, p: PropertyId) -> Member {
        match p {
            PropertyId::Attribute(a) => Member::Attribute(a),
            PropertyId::End(e) if names::is_many(&self.set, e) => {
                Member::Many(e, self.set.end(e).target_class().id())
            }
            PropertyId::End(e) => Member::One(e),
        }
    }
    /// Short names of the properties of a class, sorted.
    pub fn short_names(&self, class: ClassId) -> Vec<String> {
        let all = names::properties(self.class(class));
        let mut all: Vec<_> = all.map(|p| names::short(p.1).to_owned()).collect();
        all.sort_unstable();
        all.dedup();
        all
    }
}

/// The open blocks of changes, by the thread that is in them.
#[derive(Default)]
pub(crate) struct Blocks {
    next: u64,
    open: HashMap<ThreadId, (u64, Vec<Change>)>,
    /// Those of threads that are in a listener.
    aside: HashMap<u64, Vec<Change>>,
}

/// A dataset with its open edits.
pub(crate) struct Data {
    pub model: Model,
    pub meta: Shared<Meta>,
    /// Changes of `with ds.edit()` blocks that are not finished.
    edits: Mutex<Blocks>,
    /// Checkpoints that Python objects hold.
    checkpoints: Mutex<Vec<std::sync::Weak<crate::journal::Held>>>,
    /// Generated classes, if a typed package wraps the dataset: by class, and the most specific one found
    /// for each class.
    pub types: Mutex<Types>,
}

/// Generated classes of a typed package.
#[derive(Default)]
pub(crate) struct Types {
    pub given: HashMap<ClassId, Py<PyType>>,
    pub found: HashMap<ClassId, Option<Py<PyType>>>,
}
impl Data {
    pub fn new(model: Model, meta: Shared<Meta>) -> Self {
        Self {
            model,
            meta,
            edits: Mutex::default(),
            checkpoints: Mutex::default(),
            types: Mutex::default(),
        }
    }
    pub fn checkpoints(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, Vec<std::sync::Weak<crate::journal::Held>>>, ModelError>
    {
        self.checkpoints.lock().map_err(|_| ModelError::Broken)
    }
    /// For short work: keeps the GIL if the dataset is free.
    pub fn with<R: Send>(
        &self,
        py: Python<'_>,
        f: impl FnOnce(&Dataset, &[Notice]) -> R + Send,
    ) -> PyResult<R> {
        match self.model.try_with(f) {
            Ok(r) => r.map_err(errors::model),
            Err(f) => self.with_released(py, f),
        }
    }
    /// For long work: other threads run meanwhile.
    pub fn with_released<R: Send>(
        &self,
        py: Python<'_>,
        f: impl FnOnce(&Dataset, &[Notice]) -> R + Send,
    ) -> PyResult<R> {
        py.detach(|| self.model.with(f)).map_err(errors::model)
    }

    /// Applies changes, or keeps them for the end of the block if this thread is in one. Returns what
    /// deletions did, if they were applied.
    pub fn change(&self, changes: Vec<Change>) -> Result<Vec<Deletion>, ModelError> {
        let thread = thread::current().id();
        let Some((_, pending)) = self.edits()?.open.get(&thread).cloned() else {
            return self.model.apply(&changes);
        };
        // most changes do not need the rest of the block, which would cost time each time
        if self.model.check(&changes).is_err() {
            let mut all = pending;
            all.extend(changes.iter().cloned());
            self.model.check(&all)?;
        }
        if let Some((_, open)) = self.edits()?.open.get_mut(&thread) {
            open.extend(changes);
        }
        Ok(vec![])
    }
    /// The class of an object that the block of this thread creates or describes.
    pub fn pending_class(&self, object: ObjectId) -> Option<ClassId> {
        let edits = self.edits().ok()?;
        let (_, pending) = edits.open.get(&thread::current().id())?;
        pending.iter().rev().find_map(|c| match c {
            Change::Create {
                object: o, class, ..
            }
            | Change::Describe {
                object: o, class, ..
            } if *o == object => Some(*class),
            _ => None,
        })
    }
    /// Starts a block on this thread and gives its number. `None` if the thread is in one.
    pub fn begin(&self) -> Result<Option<u64>, ModelError> {
        let mut edits = self.edits()?;
        let thread = thread::current().id();
        if edits.open.contains_key(&thread) {
            return Ok(None);
        }
        edits.next += 1;
        let block = edits.next;
        edits.open.insert(thread, (block, vec![]));
        Ok(Some(block))
    }
    /// Takes this thread out of its block, for a listener. [`put_back`](Self::put_back) it after.
    pub fn set_aside(&self) -> Option<u64> {
        let mut edits = self.edits().ok()?;
        let (block, changes) = edits.open.remove(&thread::current().id())?;
        edits.aside.insert(block, changes);
        Some(block)
    }
    /// Puts this thread back in its block, unless the block has ended.
    pub fn put_back(&self, block: Option<u64>) {
        if let (Some(b), Ok(mut edits)) = (block, self.edits())
            && let Some(changes) = edits.aside.remove(&b)
        {
            edits.open.insert(thread::current().id(), (b, changes));
        }
    }
    /// Ends a block and gives its changes.
    pub fn end(&self, block: u64) -> Result<Vec<Change>, ModelError> {
        let mut edits = self.edits()?;
        if let Some(changes) = edits.aside.remove(&block) {
            return Ok(changes);
        }
        let thread = edits
            .open
            .iter()
            .find(|(_, b)| b.0 == block)
            .map(|(t, _)| *t);
        let open = thread.and_then(|t| edits.open.remove(&t));
        Ok(open.map(|(_, changes)| changes).unwrap_or_default())
    }
    fn edits(&self) -> Result<std::sync::MutexGuard<'_, Blocks>, ModelError> {
        self.edits.lock().map_err(|_| ModelError::Broken)
    }
}
