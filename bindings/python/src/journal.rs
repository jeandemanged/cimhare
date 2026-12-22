// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Checkpoints, history, net effect, undo and listeners.

use crate::dataset::Instance;
use crate::errors;
use crate::object::{Object, Objects};
use crate::profiles::{Property, class_id};
use crate::shared::{Data, Member, Shared};
use crate::value::Out;
use cimhare::binding::{Event, EventKind};
use cimhare::meta::{ClassId, PropertyId};
use cimhare::names;
use cimhare::store::{self, CommitKind, Dataset, ObjectId, Op};
use pyo3::IntoPyObjectExt;
use pyo3::exceptions::{PyIndexError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PySlice, PyTuple};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

/// A checkpoint held from Python. Released when the last `Checkpoint` object for it goes.
pub(crate) struct Held {
    data: Shared<Data>,
    pub id: store::Checkpoint,
    label: Option<String>,
}
impl Drop for Held {
    fn drop(&mut self) {
        // nothing to report to: as in `__del__`
        let _ = self.data.model.release(self.id);
    }
}

/// A position in the journal of a dataset.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Checkpoint {
    held: Arc<Held>,
}
impl Checkpoint {
    /// A new checkpoint, or one more Python object for a held one.
    pub fn take(data: &Shared<Data>, label: Option<&str>) -> PyResult<Self> {
        let id = data.model.checkpoint(label).map_err(errors::model)?;
        let held = Arc::new(Held {
            data: data.clone(),
            id,
            label: label.map(str::to_owned),
        });
        let mut all = data.checkpoints().map_err(errors::model)?;
        all.retain(|w| w.strong_count() > 0);
        all.push(Arc::downgrade(&held));
        Ok(Self { held })
    }
    /// The held checkpoints, oldest first.
    pub fn held(data: &Shared<Data>) -> PyResult<Vec<Self>> {
        let order = data.model.checkpoints().map_err(errors::model)?;
        let all = data.checkpoints().map_err(errors::model)?;
        let alive: Vec<Arc<Held>> = all.iter().filter_map(Weak::upgrade).collect();
        drop(all);
        let mut found = vec![];
        for (id, _, _) in order {
            if let Some(h) = alive.iter().find(|h| h.id == id) {
                found.push(Self {
                    held: Arc::clone(h),
                });
            }
        }
        Ok(found)
    }
    pub fn id_in(&self, data: &Shared<Data>) -> PyResult<store::Checkpoint> {
        match self.held.data == *data {
            true => Ok(self.held.id),
            false => Err(PyValueError::new_err(
                "the checkpoint is of another dataset",
            )),
        }
    }
}
#[pymethods]
impl Checkpoint {
    /// The label given to `Dataset.checkpoint`.
    #[getter]
    fn label(&self) -> Option<String> {
        self.held.label.clone()
    }
    /// False once a change after an undo dropped the commits it needs.
    #[getter]
    fn valid(&self) -> PyResult<bool> {
        let all = self.held.data.model.checkpoints().map_err(errors::model)?;
        Ok(all.iter().any(|c| c.0 == self.held.id && c.2))
    }
    /// Ends the checkpoint now, for all its Python objects.
    fn release(&self) -> PyResult<()> {
        self.held
            .data
            .model
            .release(self.held.id)
            .map_err(errors::model)
    }
    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        let other = other.cast::<Checkpoint>();
        other.is_ok_and(|o| o.get().held.id == self.held.id && o.get().held.data == self.held.data)
    }
    fn __hash__(&self) -> u64 {
        // ids are numbers that are not used twice in a dataset
        let text = format!("{:?}", self.held.id);
        text.bytes()
            .fold(0, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)))
    }
    fn __repr__(&self) -> String {
        match &self.held.label {
            Some(l) => format!("<Checkpoint {l:?}>"),
            None => "<Checkpoint>".into(),
        }
    }
}

/// One committed transaction, or one recorded load.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Commit {
    #[pyo3(get)]
    /// 1, 2, … for the life of the dataset, also for commits that were not recorded. Never used
    /// twice: after an undo and a new change, history can show 1, 2, 5.
    number: u64,
    time: SystemTime,
    #[pyo3(get)]
    /// The message given to `Dataset.edit`.
    message: Option<String>,
    #[pyo3(get)]
    /// `edit` for changes, `load` for files added with `record=True`.
    kind: &'static str,
    changes: Py<Changes>,
}
impl Commit {
    pub fn new(py: Python<'_>, data: &Shared<Data>, e: Event) -> PyResult<Self> {
        let kind = match e.commit {
            CommitKind::Load => "load",
            _ => "edit",
        };
        let changes = Changes::of_event(data, &e, kind);
        Ok(Self {
            number: e.number,
            time: e.time,
            message: e.message,
            kind,
            changes: Py::new(py, changes)?,
        })
    }
}
#[pymethods]
impl Commit {
    /// When it was committed, in UTC.
    #[getter]
    fn time<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        datetime(py, self.time)
    }
    /// What it changed.
    #[getter]
    fn changes(&self, py: Python<'_>) -> Py<Changes> {
        self.changes.clone_ref(py)
    }
    fn __repr__(&self) -> String {
        let message = self.message.as_deref().unwrap_or("");
        format!("<Commit {} {message:?}>", self.number)
    }
}
fn datetime(py: Python<'_>, t: SystemTime) -> PyResult<Bound<'_, PyAny>> {
    let seconds = match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    };
    let module = py.import("datetime")?;
    let utc = module.getattr("timezone")?.getattr("utc")?;
    let class = module.getattr("datetime")?;
    class.call_method1("fromtimestamp", (seconds, utc))
}

/// The changes of one transaction, or the net effect since a checkpoint.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Changes {
    data: Shared<Data>,
    ops: Arc<[Op]>,
    #[pyo3(get)]
    /// Of the commit; None for a net effect.
    message: Option<String>,
    /// edit, load, undo, redo or net.
    #[pyo3(get)]
    kind: &'static str,
    /// The commit made, undone or redone; None for a net effect.
    #[pyo3(get)]
    entry: Option<u64>,
}
impl Changes {
    pub fn of_event(data: &Shared<Data>, e: &Event, commit: &'static str) -> Self {
        let kind = match e.kind {
            EventKind::Commit => commit,
            EventKind::Undo => "undo",
            EventKind::Redo => "redo",
        };
        Self {
            data: data.clone(),
            ops: Arc::clone(&e.ops),
            message: e.message.clone(),
            kind,
            entry: Some(e.number),
        }
    }
    pub fn net(data: &Shared<Data>, ops: Vec<Op>) -> Self {
        Self {
            data: data.clone(),
            ops: ops.into(),
            message: None,
            kind: "net",
            entry: None,
        }
    }
    /// Each object once, in order of first appearance.
    fn objects(&self, keep: impl Fn(&Op) -> bool) -> Vec<ObjectId> {
        let mut seen = std::collections::HashSet::new();
        let all = self.ops.iter().filter(|o| keep(o)).filter_map(Op::object);
        all.filter(|o| seen.insert(*o)).collect()
    }
    /// Objects whose existence before and after is this.
    fn existing(&self, before: bool, after: bool) -> Vec<ObjectId> {
        let all = store::existence(&self.ops);
        let wanted = store::Existence { before, after };
        self.objects(|op| {
            matches!(op, Op::Create { .. } | Op::Delete { .. })
                && op.object().is_some_and(|o| all.get(&o) == Some(&wanted))
        })
    }
    /// Classes of the objects, also of those deleted since. All of them: a file can know an object only
    /// roughly, and an object can be deleted and created again with another class.
    fn classes(&self, ds: &Dataset) -> HashMap<ObjectId, Vec<ClassId>> {
        let mut found: HashMap<ObjectId, Vec<ClassId>> = HashMap::new();
        let mut add = |o: ObjectId, c: ClassId| {
            let known = found.entry(o).or_default();
            if !known.contains(&c) {
                known.push(c);
            }
        };
        for op in self.ops.iter() {
            if let Op::Create {
                object,
                class: Some(c),
                ..
            }
            | Op::Delete {
                object,
                class: Some(c),
                ..
            } = op
            {
                add(*object, *c);
            }
        }
        for op in self.ops.iter() {
            let targets = match op {
                Op::Link { target, .. } | Op::Unlink { target, .. } => Some(*target),
                _ => None,
            };
            for o in op.object().into_iter().chain(targets) {
                if let Some(c) = ds.object_by_id(o).class() {
                    add(o, c.id());
                }
            }
        }
        found
    }
    fn change(&self, py: Python<'_>, op: &Op) -> PyResult<Change> {
        let data = &self.data;
        let set = &data.meta.set;
        let name = |p: PropertyId| match p {
            PropertyId::Attribute(a) => names::local(set.attribute(a).iri()).to_owned(),
            PropertyId::End(e) => names::local(set.end(e).iri()).to_owned(),
        };
        let values = |v: &store::Values| {
            data.with(py, |ds, _| {
                let mut all: Vec<Out> = v.get(ds).map(|x| Out::of(set, x)).collect();
                match all.len() {
                    0 => Out::None,
                    1 => all.remove(0),
                    _ => Out::List(all),
                }
            })
        };
        let object = |o: ObjectId| Object::typed(py, data, o).map(|o| o.into_bound(py));
        let none = || py.None();
        let (kind, old, new) = match op {
            Op::AddInstance { .. } => ("file", none(), none()),
            Op::RemoveInstance { .. } => ("remove_file", none(), none()),
            Op::Create { .. } => ("create", none(), none()),
            Op::Delete { .. } => ("delete", none(), none()),
            Op::Set { old, new, .. } => (
                "set",
                values(old)?.into_python(py, data)?,
                values(new)?.into_python(py, data)?,
            ),
            Op::Link { target, .. } => ("link", none(), object(*target)?.into_any().unbind()),
            Op::Unlink { target, .. } => ("unlink", object(*target)?.into_any().unbind(), none()),
            Op::Header { .. } => ("header", none(), none()),
            _ => ("other", none(), none()),
        };
        Ok(Change {
            kind,
            object: match op.object() {
                Some(o) => object(o)?.into_any().unbind(),
                None => none(),
            },
            property: op.property().map(name),
            old,
            new,
            instance: Instance::new(data, op.instance()),
        })
    }
}
#[pymethods]
impl Changes {
    fn __len__(&self) -> usize {
        self.ops.len()
    }
    fn __getitem__(&self, index: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let py = index.py();
        if let Ok(s) = index.cast::<PySlice>() {
            let s = s.indices(self.ops.len() as isize)?;
            let at = |i: usize| (s.start + i as isize * s.step) as usize;
            let all = (0..s.slicelength).map(|i| self.change(py, &self.ops[at(i)]));
            return all.collect::<PyResult<Vec<_>>>()?.into_py_any(py);
        }
        let index: isize = index.extract()?;
        let n = self.ops.len() as isize;
        let i = if index < 0 { index + n } else { index };
        if !(0..n).contains(&i) {
            return Err(PyIndexError::new_err("index out of range"));
        }
        self.change(py, &self.ops[i as usize])?.into_py_any(py)
    }
    /// Objects created: no file described them before.
    #[getter]
    fn created(&self) -> Objects {
        let ids = self.existing(false, true);
        Objects::new(self.data.clone(), ids, None)
    }
    /// IRIs of the objects deleted: no file describes them after.
    #[getter]
    fn deleted(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        let ids = self.existing(true, false);
        self.data.with(py, |ds, _| {
            ids.iter().map(|o| ds.object_by_id(*o).iri()).collect()
        })
    }
    /// Objects with a value or a link that changed.
    #[getter]
    fn changed(&self) -> Objects {
        let ids =
            self.objects(|o| matches!(o, Op::Set { .. } | Op::Link { .. } | Op::Unlink { .. }));
        Objects::new(self.data.clone(), ids, None)
    }
    /// Whether a change is about objects of the class or its subclasses, and the property if given. A link
    /// is about the objects at both ends.
    #[pyo3(signature = (class_name, property=None))]
    fn touches(
        &self,
        py: Python<'_>,
        class_name: &Bound<'_, PyAny>,
        property: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<bool> {
        let meta = &self.data.meta;
        let class = class_id(meta, class_name)?;
        let wanted = match property {
            Some(p) => {
                let p = Property::single(p)?;
                Some(meta.member(class, &p).map_err(errors::key)?)
            }
            None => None,
        };
        let classes = self.data.with(py, |ds, _| self.classes(ds))?;
        let is = |o: &ObjectId| {
            classes
                .get(o)
                .is_some_and(|all| all.iter().any(|c| meta.set.class(*c).is_a(class)))
        };
        Ok(self.ops.iter().any(|op| {
            let (o, target) = match op {
                Op::Link { object, target, .. } | Op::Unlink { object, target, .. } => {
                    (*object, Some(*target))
                }
                _ => match op.object() {
                    Some(o) => (o, None),
                    None => return false,
                },
            };
            match (wanted, op) {
                (None, _) => is(&o) || target.as_ref().is_some_and(is),
                (Some(Member::Attribute(a)), Op::Set { attribute, .. }) => {
                    *attribute == a && is(&o)
                }
                (
                    Some(Member::One(e) | Member::Many(e, _)),
                    Op::Link { end, .. } | Op::Unlink { end, .. },
                ) => {
                    (*end == e && is(&o))
                        || (*end == e.opposite() && target.as_ref().is_some_and(is))
                }
                _ => false,
            }
        }))
    }
    fn __repr__(&self) -> String {
        format!("<Changes {}: {}>", self.kind, self.ops.len())
    }
}

/// One change.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Change {
    /// create, delete, set, link, unlink, file or remove_file.
    #[pyo3(get)]
    kind: &'static str,
    #[pyo3(get)]
    /// None for a file. A deleted object is still an `Object`, with `is_resolved` False.
    object: Py<PyAny>,
    /// Qualified name; for links, the end that files write.
    #[pyo3(get)]
    property: Option<String>,
    #[pyo3(get)]
    /// Value, or target of a link, before; None if there was none.
    old: Py<PyAny>,
    #[pyo3(get)]
    /// Value, or target of a link, after; None if there is none.
    new: Py<PyAny>,
    #[pyo3(get)]
    /// The file it is in.
    instance: Instance,
}
#[pymethods]
impl Change {
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let object = self.object.bind(py).repr()?;
        let property = self.property.as_deref().unwrap_or("");
        Ok(format!("<Change {} {object} {property}>", self.kind))
    }
}

/// A listener, until `close`.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Subscription {
    data: Shared<Data>,
    id: u64,
}
impl Subscription {
    pub fn new(data: &Shared<Data>, callback: Py<PyAny>) -> PyResult<Self> {
        let weak = data.weak();
        let listen = move |_: &cimhare::binding::Model, e: &Event| {
            let Some(data) = Shared::upgrade(&weak) else {
                return;
            };
            // the block that is open here has nothing to do with what the listener changes
            let aside = data.set_aside();
            Python::attach(|py| {
                let kind = match e.commit {
                    CommitKind::Load => "load",
                    _ => "edit",
                };
                let changes = Changes::of_event(&data, e, kind);
                let called = Py::new(py, changes).and_then(|c| callback.call1(py, (c,)));
                if let Err(err) = called {
                    // the commit stays, as when `__del__` fails
                    err.write_unraisable(py, Some(callback.bind(py)));
                }
            });
            data.put_back(aside);
        };
        let id = data.model.subscribe(listen).map_err(errors::model)?;
        Ok(Self {
            data: data.clone(),
            id,
        })
    }
}
#[pymethods]
impl Subscription {
    /// Stops the calls. Calls being delivered still finish.
    fn close(&self) -> PyResult<()> {
        self.data.model.unsubscribe(self.id).map_err(errors::model)
    }
    fn __enter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }
    #[pyo3(signature = (*_exc))]
    fn __exit__(&self, _exc: &Bound<'_, PyTuple>) -> PyResult<()> {
        self.close()
    }
}
