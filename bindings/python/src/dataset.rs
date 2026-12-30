// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Datasets: reading, writing, and everything that is not about one object.

use crate::errors;
use crate::journal::{Changes, Checkpoint, Commit, Subscription};
use crate::object::{Object, Objects, apply, changes_for, links, model_error, object_id};
use crate::profiles::{Profile, ProfileSet, Property, class_id};
use crate::shared::{Data, Member, Shared};
use cimhare::binding::{self, Change, Model, ModelError, Notice};
use cimhare::io::{self, Input, Mode, ReadOptions};
use cimhare::meta::{ClassId, ProfileId};
use cimhare::names;
use cimhare::store::{self, InstanceId, ObjectId};
use pyo3::exceptions::{PyKeyError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyDict, PyTuple};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Paths and bytes. `first` is the number of the first one, for names.
pub(crate) fn inputs(all: &Bound<'_, PyTuple>, first: usize) -> PyResult<Vec<Input>> {
    let one = |(i, v): (usize, Bound<'_, PyAny>)| {
        if let Ok(b) = v.cast::<PyBytes>() {
            return Ok(Input::Bytes {
                name: format!("input-{}", first + i),
                data: b.as_bytes().to_vec(),
            });
        }
        v.extract::<PathBuf>().map(Input::Path).map_err(|_| {
            PyTypeError::new_err(format!("inputs are paths or bytes, not {}", v.get_type()))
        })
    };
    if all.is_empty() {
        return Err(PyValueError::new_err("no inputs given"));
    }
    all.iter().enumerate().map(one).collect()
}
/// The options for difference models.
fn difference(
    to: Option<&Bound<'_, PyAny>>,
    on_conflict: &str,
    message: Option<String>,
) -> PyResult<io::DifferenceOptions> {
    let paths = match to {
        None => vec![],
        Some(one) => match one.extract::<PathBuf>() {
            Ok(p) => vec![p],
            Err(_) => one.extract::<Vec<PathBuf>>()?,
        },
    };
    let to = paths.into_iter().map(|p| p.to_string_lossy().into_owned());
    Ok(io::DifferenceOptions {
        to: to.collect(),
        on_conflict: match on_conflict {
            "error" => io::OnConflict::Refuse,
            "ignore" => io::OnConflict::Ignore,
            _ => return Err(PyValueError::new_err("on_conflict is error or ignore")),
        },
        message,
    })
}
/// Like `errors::model`, with the conflicts of a difference that does not fit.
fn read_error(py: Python<'_>, e: ModelError) -> PyErr {
    let all = binding::misfits(&e);
    if all.is_empty() {
        return errors::model(e);
    }
    let error = errors::DifferenceError::new_err(e.to_string());
    let all: Vec<_> = all.into_iter().map(DifferenceConflict::from).collect();
    match error.value(py).setattr("conflicts", all) {
        Ok(()) => error,
        Err(e) => e,
    }
}
fn options(strict: bool, threads: usize, aliases: Option<HashMap<String, String>>) -> ReadOptions {
    let mut aliases: Vec<_> = aliases.unwrap_or_default().into_iter().collect();
    aliases.sort();
    ReadOptions {
        mode: match strict {
            true => Mode::Strict,
            false => Mode::Tolerant,
        },
        threads,
        namespace_aliases: aliases,
        ..ReadOptions::default()
    }
}

/// Reads files, zips and directories into one dataset.
#[pyfunction]
#[pyo3(signature = (*inputs, profiles, strict=false, namespace_aliases=None, threads=0, to=None, on_conflict="error"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn read(
    py: Python<'_>,
    inputs: &Bound<'_, PyTuple>,
    profiles: &Bound<'_, PyAny>,
    strict: bool,
    namespace_aliases: Option<HashMap<String, String>>,
    threads: usize,
    to: Option<&Bound<'_, PyAny>>,
    on_conflict: &str,
) -> PyResult<Dataset> {
    let sets: Vec<Py<ProfileSet>> = match profiles.cast::<ProfileSet>() {
        Ok(one) => vec![one.clone().unbind()],
        Err(_) => profiles.extract()?,
    };
    if sets.is_empty() {
        return Err(PyValueError::new_err("no profile set given"));
    }
    let native: Vec<_> = sets.iter().map(|s| Arc::clone(&s.get().meta.set)).collect();
    let inputs = self::inputs(inputs, 1)?;
    let options = ReadOptions {
        difference: difference(to, on_conflict, None)?,
        ..options(strict, threads, namespace_aliases)
    };
    let model = py
        .detach(|| Model::read(&native, &inputs, &options))
        .map_err(|e| read_error(py, e))?;
    let used = model
        .with(|ds, _| Arc::clone(ds.profile_set()))
        .map_err(errors::model)?;
    let profiles = sets
        .into_iter()
        .find(|s| Arc::ptr_eq(&s.get().meta.set, &used))
        .ok_or_else(|| PyRuntimeError::new_err("the profile set of the dataset is lost"))?;
    let meta = profiles.get().meta.clone();
    Ok(Dataset {
        data: Shared::new(Data::new(model, meta)),
        profiles,
    })
}

/// A model in memory.
#[pyclass(frozen, subclass, module = "cimhare")]
pub(crate) struct Dataset {
    data: Shared<Data>,
    profiles: Py<ProfileSet>,
}
impl Dataset {
    fn since(&self, cp: Option<&Bound<'_, Checkpoint>>) -> PyResult<Option<store::Checkpoint>> {
        match cp {
            Some(c) => Ok(Some(c.get().id_in(&self.data)?)),
            None => {
                let all = self.data.model.checkpoints().map_err(errors::model)?;
                Ok(all.into_iter().find(|c| c.2).map(|c| c.0))
            }
        }
    }
    fn reserve(&self, py: Python<'_>, iri: Option<&str>) -> PyResult<ObjectId> {
        let reserved = py.detach(|| self.data.model.reserve(iri));
        reserved.map_err(|e| model_error(py, &self.data, e))
    }
    fn find(&self, py: Python<'_>, iri: &str) -> PyResult<Option<Py<PyAny>>> {
        let id = self
            .data
            .with(py, |ds, _| ds.object(iri).map(store::Object::id))?;
        id.map(|id| Object::typed(py, &self.data, id)).transpose()
    }
}
#[pymethods]
impl Dataset {
    /// The same dataset, for a generated package: `cgmes3.Dataset(ds)`.
    #[new]
    fn copy(other: &Bound<'_, Dataset>) -> Dataset {
        let o = other.get();
        Dataset {
            data: o.data.clone(),
            profiles: o.profiles.clone_ref(other.py()),
        }
    }
    /// For generated packages: the class of each class IRI, given to every object returned from now on,
    /// also from this dataset seen through other Python objects.
    fn _set_types(&self, types: HashMap<String, Py<pyo3::types::PyType>>) -> PyResult<()> {
        let set = &self.data.meta.set;
        let mut given = HashMap::new();
        for (iri, ty) in types {
            let c = set
                .class_by_iri(&iri)
                .ok_or_else(|| PyKeyError::new_err(format!("no class {iri}")))?;
            given.insert(c.id(), ty);
        }
        let mut t = self
            .data
            .types
            .lock()
            .map_err(|_| PyRuntimeError::new_err("broken"))?;
        let same = |(c, ty): (&ClassId, &Py<pyo3::types::PyType>)| {
            t.given.get(c).is_some_and(|old| old.is(ty))
        };
        if !t.given.is_empty() && !(t.given.len() == given.len() && given.iter().all(same)) {
            return Err(PyValueError::new_err(
                "the dataset already has the classes of another typed package",
            ));
        }
        t.given = given;
        t.found.clear();
        Ok(())
    }
    /// The profile set the dataset was read with.
    #[getter]
    fn profiles(&self, py: Python<'_>) -> Py<ProfileSet> {
        self.profiles.clone_ref(py)
    }
    /// What was repaired or looked odd, in input order.
    #[getter]
    fn warnings(&self, py: Python<'_>) -> PyResult<Vec<ReadWarning>> {
        let all = self.data.with(py, |_, notices| notices.to_vec())?;
        Ok(all.into_iter().map(ReadWarning::from).collect())
    }
    /// The files, in load order.
    #[getter]
    fn instances(&self, py: Python<'_>) -> PyResult<Vec<Instance>> {
        let ids: Vec<_> = self
            .data
            .with(py, |ds, _| ds.instances().map(|i| i.id()).collect())?;
        Ok(Instance::list(&self.data, ids))
    }
    /// The only file with a profile, by keyword (`EQ`) or URI. An error if there is none, or several.
    fn instance(&self, py: Python<'_>, profile: &str) -> PyResult<Instance> {
        let id = self.data.with(py, |ds, _| names::instance(ds, profile))?;
        Ok(Instance::new(&self.data, id.map_err(errors::key)?))
    }
    /// The files with a profile, by keyword (`EQ`) or URI, in load order.
    fn instances_of(&self, py: Python<'_>, profile: &str) -> PyResult<Vec<Instance>> {
        let ids = self.data.with(py, |ds, _| names::instances(ds, profile))?;
        Ok(Instance::list(&self.data, ids.map_err(errors::key)?))
    }
    /// Reads more files, and applies difference models. If it fails, the dataset is unchanged.
    #[pyo3(signature = (*inputs, strict=false, threads=0, record=false, to=None, on_conflict="error", message=None))]
    #[allow(clippy::too_many_arguments)]
    fn add(
        &self,
        py: Python<'_>,
        inputs: &Bound<'_, PyTuple>,
        strict: bool,
        threads: usize,
        record: bool,
        to: Option<&Bound<'_, PyAny>>,
        on_conflict: &str,
        message: Option<String>,
    ) -> PyResult<()> {
        let last = self.data.with(py, |ds, _| {
            // differences took numbers too
            let names = ds.instances().map(|i| i.info().name.strip_prefix("input-"));
            let used = names.filter_map(|n| n?.parse::<usize>().ok()).max();
            used.unwrap_or(0).max(ds.next_instance().index())
        })?;
        let inputs = self::inputs(inputs, last.saturating_add(1))?;
        let options = ReadOptions {
            record,
            difference: difference(to, on_conflict, message)?,
            ..options(strict, threads, None)
        };
        py.detach(|| self.data.model.add(&inputs, &options))
            .map_err(|e| read_error(py, e))
    }
    /// Applies difference models, as one commit. If it fails, the dataset is unchanged.
    #[pyo3(signature = (*inputs, to=None, on_conflict="error", message=None))]
    fn apply(
        &self,
        py: Python<'_>,
        inputs: &Bound<'_, PyTuple>,
        to: Option<&Bound<'_, PyAny>>,
        on_conflict: &str,
        message: Option<String>,
    ) -> PyResult<Applied> {
        let inputs = self::inputs(inputs, 1)?;
        let options = ReadOptions {
            difference: difference(to, on_conflict, message)?,
            ..ReadOptions::default()
        };
        let done = py.detach(|| self.data.model.apply_differences(&inputs, &options));
        let done = done.map_err(|e| read_error(py, e))?;
        let conflicts = done.conflicts.into_iter().map(DifferenceConflict::from);
        Ok(Applied {
            instances: Instance::list(&self.data, done.instances),
            conflicts: conflicts.collect(),
        })
    }

    fn __getitem__(&self, py: Python<'_>, iri: &str) -> PyResult<Py<PyAny>> {
        self.find(py, iri)?
            .ok_or_else(|| PyKeyError::new_err(iri.to_owned()))
    }
    /// The object with an identifier, or None.
    fn get(&self, py: Python<'_>, iri: &str) -> PyResult<Option<Py<PyAny>>> {
        self.find(py, iri)
    }
    fn __contains__(&self, iri: &Bound<'_, PyAny>) -> PyResult<bool> {
        match iri.extract::<&str>() {
            Ok(i) => Ok(self.find(iri.py(), i)?.is_some()),
            Err(_) => Ok(false),
        }
    }
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        self.data.with(py, |ds, _| ds.objects().count())
    }
    /// A dataset is not a list, so that nobody goes through it by accident.
    #[classattr]
    const __iter__: Option<i32> = None;
    fn __bool__(&self) -> bool {
        true
    }
    /// Objects of a class and its subclasses, or all, in load order.
    #[pyo3(signature = (class_name=None))]
    fn objects(&self, py: Python<'_>, class_name: Option<&Bound<'_, PyAny>>) -> PyResult<Objects> {
        let class = class_name
            .map(|n| class_id(&self.data.meta, n))
            .transpose()?;
        let ids = self.data.with_released(py, |ds, _| match class {
            Some(c) => ds.objects_of(c).map(store::Object::id).collect(),
            None => ds.objects().map(store::Object::id).collect(),
        })?;
        Ok(Objects::new(self.data.clone(), ids, class))
    }
    /// Objects that are referred to, but that no file describes.
    #[getter]
    fn unresolved(&self, py: Python<'_>) -> PyResult<Objects> {
        let ids = self
            .data
            .with_released(py, |ds, _| ds.unresolved().map(store::Object::id).collect())?;
        Ok(Objects::new(self.data.clone(), ids, None))
    }
    /// Objects that files add to, but that none defines, for example because the EQ is not loaded.
    #[getter]
    fn undefined(&self, py: Python<'_>) -> PyResult<Objects> {
        let ids = self
            .data
            .with_released(py, |ds, _| ds.undefined().map(store::Object::id).collect())?;
        Ok(Objects::new(self.data.clone(), ids, None))
    }
    /// Creates an object, with values.
    #[pyo3(signature = (class_name, values=None, *, iri=None, instance=None))]
    fn create(
        &self,
        py: Python<'_>,
        class_name: &Bound<'_, PyAny>,
        values: Option<&Bound<'_, PyDict>>,
        iri: Option<&str>,
        instance: Option<&Bound<'_, Instance>>,
    ) -> PyResult<Py<PyAny>> {
        let class = class_id(&self.data.meta, class_name)?;
        let instance = instance.map(|i| i.get().id_in(&self.data)).transpose()?;
        let object = self.reserve(py, iri)?;
        let mut changes = vec![Change::Create {
            object,
            class,
            instance,
        }];
        for (name, value) in values.into_iter().flatten() {
            let name = Property::single(&name)?;
            let new = changes_for(
                &self.data,
                (object, class),
                &name,
                Some(&value),
                None,
                errors::key,
            );
            changes.extend(new?);
        }
        apply(&self.data, py, changes)?;
        Object::typed(py, &self.data, object)
    }
    /// For generated packages: creates an object. `mrid` is the IRI of the mRID attribute, which it gets if
    /// the profiles of its file make it mandatory.
    #[pyo3(signature = (class_iri, iri, instance, mrid))]
    fn _create(
        &self,
        py: Python<'_>,
        class_iri: &Bound<'_, PyAny>,
        iri: Option<&str>,
        instance: Option<&Bound<'_, Instance>>,
        mrid: Option<&str>,
    ) -> PyResult<Object> {
        let class = class_id(&self.data.meta, class_iri)?;
        let instance = instance.map(|i| i.get().id_in(&self.data)).transpose()?;
        let object = self.reserve(py, iri)?;
        let mut changes = vec![Change::Create {
            object,
            class,
            instance,
        }];
        if let Some(name) = mrid
            && let Member::Attribute(attribute) =
                self.data.meta.member(class, name).map_err(errors::key)?
        {
            changes.push(Change::Mrid { object, attribute });
        }
        apply(&self.data, py, changes)?;
        Ok(Object::new(self.data.clone(), object))
    }
    /// Deletes objects, or with dry_run says what that would do.
    #[pyo3(signature = (*objects, cascade=false, dry_run=false))]
    fn delete(
        &self,
        py: Python<'_>,
        objects: &Bound<'_, PyTuple>,
        cascade: bool,
        dry_run: bool,
    ) -> PyResult<Deletion> {
        let ids = objects.iter().map(|o| object_id(&self.data, &o));
        let ids: Vec<_> = ids.collect::<PyResult<_>>()?;
        let mode = match cascade {
            true => store::DeleteMode::Cascade,
            false => store::DeleteMode::Refuse,
        };
        // in a block, or as a dry run, what it does to the dataset as it is now
        let plan = self
            .data
            .with_released(py, |ds, _| ds.deletion(&ids, mode))?;
        if dry_run {
            return Deletion::new(py, &self.data, &plan);
        }
        let change = Change::Delete {
            objects: ids,
            cascade,
        };
        let done = apply(&self.data, py, vec![change])?;
        Deletion::new(py, &self.data, done.first().unwrap_or(&plan))
    }
    /// Removes a file with all that it says.
    fn remove(&self, py: Python<'_>, instance: &Instance) -> PyResult<()> {
        let instance = instance.id_in(&self.data)?;
        apply(&self.data, py, vec![Change::Remove { instance }])?;
        Ok(())
    }
    /// Adds an empty file with its header, at once, also in a block.
    #[pyo3(signature = (
        profiles, *, name=None, id=None, depends_on=None, supersedes=None, scenario_time=None,
        version=None, description=None, modeling_authority_set=None
    ))]
    #[allow(clippy::too_many_arguments)]
    fn new_file(
        &self,
        py: Python<'_>,
        profiles: &Bound<'_, PyAny>,
        name: Option<String>,
        id: Option<String>,
        depends_on: Option<Vec<String>>,
        supersedes: Option<Vec<String>>,
        scenario_time: Option<String>,
        version: Option<String>,
        description: Option<String>,
        modeling_authority_set: Option<String>,
    ) -> PyResult<Instance> {
        let keywords: Vec<String> = match profiles.extract::<String>() {
            Ok(one) => vec![one],
            Err(_) => profiles.extract()?,
        };
        let set = &self.data.meta.set;
        let mut ids = vec![];
        for k in &keywords {
            let found: Vec<_> = set.profiles_by_keyword(k).map(|p| p.id()).collect();
            if found.is_empty() {
                return Err(PyValueError::new_err(format!(
                    "no profile has the keyword {k}"
                )));
            }
            ids.extend(found);
        }
        let files = self.data.with(py, |ds, _| ds.next_instance().index())?;
        let model = io::NewModel {
            name: name.unwrap_or_else(|| format!("new-{}-{}.xml", files + 1, keywords.join("-"))),
            profiles: ids,
            id,
            scenario_time,
            version,
            description,
            modeling_authority_set,
            dependent_on: depends_on.unwrap_or_default(),
            supersedes: supersedes.unwrap_or_default(),
            ..io::NewModel::default()
        };
        let made = py.detach(|| self.data.model.add_model(&model));
        let made = made.map_err(|e| model_error(py, &self.data, e))?;
        Ok(Instance::new(&self.data, made))
    }
    /// Values on which files disagree. Goes through the whole dataset.
    fn conflicts(&self, py: Python<'_>) -> PyResult<Vec<Conflict>> {
        let all: Vec<_> = self.data.with_released(py, |ds, _| {
            let name = |p| names::local(names::iri(ds.profile_set(), p)).to_owned();
            ds.conflicts()
                .map(|c| (c.object.id(), name(c.property), c.instances))
                .collect()
        })?;
        let new = |(id, name, instances)| Conflict {
            object: Object::new(self.data.clone(), id),
            name,
            instances: Instance::list(&self.data, instances),
        };
        Ok(all.into_iter().map(new).collect())
    }
    /// Groups changes: all are applied at the end of the block, or none if it raises.
    #[pyo3(signature = (message=None))]
    fn edit(&self, message: Option<String>) -> Edit {
        Edit {
            data: self.data.clone(),
            block: Mutex::new(None),
            message,
        }
    }

    // --- journal

    /// Starts recording if no checkpoint is held yet.
    #[pyo3(signature = (label=None))]
    fn checkpoint(&self, label: Option<&str>) -> PyResult<Checkpoint> {
        Checkpoint::take(&self.data, label)
    }
    /// The checkpoints held, oldest first.
    #[getter]
    fn checkpoints(&self) -> PyResult<Vec<Checkpoint>> {
        Checkpoint::held(&self.data)
    }
    /// The commits since the checkpoint, or since the oldest one held, oldest first.
    #[pyo3(signature = (since=None))]
    fn history(
        &self,
        py: Python<'_>,
        since: Option<&Bound<'_, Checkpoint>>,
    ) -> PyResult<Vec<Commit>> {
        let Some(cp) = self.since(since)? else {
            return Ok(vec![]);
        };
        let events = py.detach(|| self.data.model.history(cp));
        let events = events.map_err(|e| model_error(py, &self.data, e))?;
        let each = events.into_iter();
        each.map(|e| Commit::new(py, &self.data, e)).collect()
    }
    /// The net effect since the checkpoint, or since the oldest one held.
    #[pyo3(signature = (since=None))]
    fn changes(&self, py: Python<'_>, since: Option<&Bound<'_, Checkpoint>>) -> PyResult<Changes> {
        let Some(cp) = self.since(since)? else {
            return Ok(Changes::net(&self.data, Default::default()));
        };
        let ops = py.detach(|| self.data.model.changes_since(cp));
        let ops = ops.map_err(|e| model_error(py, &self.data, e))?;
        Ok(Changes::net(&self.data, ops))
    }
    /// Moves back one commit. False if there is none.
    fn undo(&self, py: Python<'_>) -> PyResult<bool> {
        let done = py.detach(|| self.data.model.undo());
        Ok(done.map_err(|e| model_error(py, &self.data, e))?.is_some())
    }
    /// Moves forward one undone commit. False if there is none.
    fn redo(&self, py: Python<'_>) -> PyResult<bool> {
        let done = py.detach(|| self.data.model.redo());
        Ok(done.map_err(|e| model_error(py, &self.data, e))?.is_some())
    }
    /// Moves back, or forward, to the checkpoint.
    fn undo_to(&self, py: Python<'_>, checkpoint: &Bound<'_, Checkpoint>) -> PyResult<()> {
        let cp = checkpoint.get().id_in(&self.data)?;
        let done = py.detach(|| self.data.model.undo_to(cp));
        done.map_err(|e| model_error(py, &self.data, e))?;
        Ok(())
    }
    /// Calls `callback(changes)` after each commit, undo and redo, until `close()`.
    fn subscribe(&self, callback: Py<PyAny>) -> PyResult<Subscription> {
        Subscription::new(&self.data, callback)
    }
    /// Runs a SPARQL query, `SELECT` or `ASK`.
    #[pyo3(signature = (text, *, instances=None, timeout=None, values="typed", graphs="models"))]
    fn query(
        &self,
        py: Python<'_>,
        text: &str,
        instances: Option<Vec<Py<Instance>>>,
        timeout: Option<f64>,
        values: &str,
        graphs: &str,
    ) -> PyResult<crate::query::QueryResult> {
        let graphs = crate::query::graphs(graphs)?;
        crate::query::run(py, &self.data, text, instances, timeout, values, graphs)
    }
    /// Checks the dataset with SHACL shapes.
    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (shapes, *, instances=None, scope=None, severity=None, limit=None, timeout=None, threads=0))]
    fn validate(
        &self,
        py: Python<'_>,
        shapes: &Bound<'_, crate::shacl::Shapes>,
        instances: Option<Vec<Py<Instance>>>,
        scope: Option<&str>,
        severity: Option<&str>,
        limit: Option<usize>,
        timeout: Option<f64>,
        threads: usize,
    ) -> PyResult<crate::shacl::Report> {
        let shapes = shapes.get();
        crate::shacl::run(
            py, &self.data, shapes, instances, scope, severity, limit, timeout, threads,
        )
    }
    /// Writes one Arrow IPC file per class into a directory: `ACLineSegment.arrow`, … Returns the paths.
    fn to_arrow(&self, py: Python<'_>, path: PathBuf) -> PyResult<Vec<PathBuf>> {
        let written = self
            .data
            .with_released(py, |ds, _| cimhare::arrow::write_dir(ds, &path))?;
        written.map_err(errors::export)
    }
    /// Writes one file per instance into a directory, or into a zip.
    #[pyo3(signature = (path, *, format="cimxml", canonical=false, instances=None, profiles=None, headers="auto", check="warn"))]
    #[allow(clippy::too_many_arguments)]
    fn write(
        &self,
        py: Python<'_>,
        path: PathBuf,
        format: &str,
        canonical: bool,
        instances: Option<Vec<Py<Instance>>>,
        profiles: Option<Vec<String>>,
        headers: &str,
        check: &str,
    ) -> PyResult<WriteReport> {
        let options = io::WriteOptions {
            format: match format {
                "cimxml" => io::Format::CimXml,
                "turtle" => io::Format::Turtle,
                "trig" => io::Format::TriG,
                "binary" => io::Format::Binary,
                _ => {
                    return Err(PyValueError::new_err(
                        "format is cimxml, turtle, trig or binary",
                    ));
                }
            },
            headers: match headers {
                "auto" => io::Headers::Auto,
                "new" => io::Headers::New,
                "keep" => io::Headers::Keep,
                _ => return Err(PyValueError::new_err("headers is auto, new or keep")),
            },
            ..self.options(canonical, instances, profiles, check)?
        };
        let done = py.detach(|| self.data.model.write(&path, &options));
        self.report(py, done)
    }
    /// Writes a CIM/XML difference model for each file that changed since a checkpoint, or that is not the
    /// same as in another dataset.
    #[pyo3(signature = (path, *, since=None, base=None, canonical=false, instances=None, profiles=None, check="warn"))]
    #[allow(clippy::too_many_arguments)]
    fn write_differences(
        &self,
        py: Python<'_>,
        path: PathBuf,
        since: Option<&Bound<'_, Checkpoint>>,
        base: Option<&Bound<'_, Dataset>>,
        canonical: bool,
        instances: Option<Vec<Py<Instance>>>,
        profiles: Option<Vec<String>>,
        check: &str,
    ) -> PyResult<WriteReport> {
        let options = self.options(canonical, instances, profiles, check)?;
        let model = &self.data.model;
        let done = match (since, base) {
            (Some(c), None) => {
                let cp = c.get().id_in(&self.data)?;
                py.detach(|| model.write_differences_since(cp, &path, &options))
            }
            (None, Some(b)) => {
                let old = &b.get().data.model;
                py.detach(|| model.write_differences_from(old, &path, &options))
            }
            _ => return Err(PyTypeError::new_err("give either since or base")),
        };
        self.report(py, done)
    }
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let (objects, files) = self
            .data
            .with(py, |ds, _| (ds.objects().count(), ds.instances().len()))?;
        Ok(format!("<Dataset: {objects} objects from {files} files>"))
    }
}

impl Dataset {
    /// The options that all writers have.
    fn options(
        &self,
        canonical: bool,
        instances: Option<Vec<Py<Instance>>>,
        profiles: Option<Vec<String>>,
        check: &str,
    ) -> PyResult<io::WriteOptions> {
        let ids = instances.map(|all| {
            let ids = all.iter().map(|i| i.get().id_in(&self.data));
            ids.collect::<PyResult<Vec<_>>>()
        });
        let set = &self.data.meta.set;
        let profiles = profiles.map(|keywords| {
            keywords
                .iter()
                .map(|k| {
                    let found: Vec<_> = set.profiles_by_keyword(k).map(|p| p.id()).collect();
                    match found.is_empty() {
                        true => Err(PyValueError::new_err(format!(
                            "no profile has the keyword {k}"
                        ))),
                        false => Ok(found),
                    }
                })
                .collect::<PyResult<Vec<_>>>()
                .map(|v| v.concat())
        });
        Ok(io::WriteOptions {
            style: match canonical {
                true => io::Style::Canonical,
                false => io::Style::Source,
            },
            instances: ids.transpose()?,
            profiles: profiles.transpose()?,
            check: match check {
                "warn" => io::Check::Warn,
                "error" => io::Check::Fail,
                "off" => io::Check::Off,
                _ => return Err(PyValueError::new_err("check is warn, error or off")),
            },
            ..io::WriteOptions::default()
        })
    }
    fn report(
        &self,
        py: Python<'_>,
        done: Result<io::WriteReport, cimhare::binding::ModelError>,
    ) -> PyResult<WriteReport> {
        match done {
            Ok(r) => WriteReport::new(py, &self.data, r),
            Err(cimhare::binding::ModelError::Write(io::WriteError::Missing(m))) => {
                let missing = missing(py, &self.data, &m)?;
                let e = errors::WriteError::new_err(format!(
                    "{} references that the files written and their dependencies do not define",
                    m.len()
                ));
                e.value(py).setattr("missing", missing)?;
                Err(e)
            }
            Err(e) => Err(errors::model(e)),
        }
    }
}

/// A group of changes of one thread.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Edit {
    data: Shared<Data>,
    /// The block, once a thread is in it.
    block: Mutex<Option<u64>>,
    message: Option<String>,
}
impl Edit {
    fn block(&self) -> PyResult<std::sync::MutexGuard<'_, Option<u64>>> {
        self.block
            .lock()
            .map_err(|_| PyRuntimeError::new_err("an earlier call failed inside cimhare"))
    }
}
#[pymethods]
impl Edit {
    fn __enter__(slf: PyRef<'_, Self>) -> PyResult<PyRef<'_, Self>> {
        let wrong = |text: &str| Err(PyRuntimeError::new_err(text.to_owned()));
        {
            let mut block = slf.block()?;
            if block.is_some() {
                return wrong("this edit is already in use");
            }
            let Some(begun) = slf.data.begin().map_err(errors::model)? else {
                return wrong("this thread is already in an edit of the dataset");
            };
            *block = Some(begun);
        }
        Ok(slf)
    }
    #[pyo3(signature = (exc_type, exc, traceback))]
    fn __exit__(
        &self,
        exc_type: &Bound<'_, PyAny>,
        exc: &Bound<'_, PyAny>,
        traceback: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let _ = (exc, traceback);
        let Some(block) = self.block()?.take() else {
            return Err(PyRuntimeError::new_err("the edit is not in use"));
        };
        let changes = self.data.end(block).map_err(errors::model)?;
        if !exc_type.is_none() || changes.is_empty() {
            return Ok(());
        }
        let py = exc_type.py();
        let message = self.message.as_deref();
        let applied = py.detach(|| self.data.model.apply_with(&changes, message));
        applied.map_err(|e| model_error(py, &self.data, e))?;
        Ok(())
    }
}

/// One file of a dataset.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash, Clone)]
pub(crate) struct Instance {
    data: Shared<Data>,
    id: InstanceId,
}
impl Instance {
    pub fn new(data: &Shared<Data>, id: InstanceId) -> Self {
        let data = data.clone();
        Self { data, id }
    }
    pub fn list(data: &Shared<Data>, ids: Vec<InstanceId>) -> Vec<Self> {
        ids.into_iter().map(|id| Self::new(data, id)).collect()
    }
    pub fn id_in(&self, data: &Shared<Data>) -> PyResult<InstanceId> {
        match self.data == *data {
            true => Ok(self.id),
            false => Err(PyValueError::new_err("the instance is of another dataset")),
        }
    }
    fn with<R: Send>(
        &self,
        py: Python<'_>,
        f: impl FnOnce(store::Instance<'_>) -> R + Send,
    ) -> PyResult<R> {
        self.data.with(py, |ds, _| f(ds.instance(self.id)))
    }
}
#[pymethods]
impl Instance {
    /// Path of the file.
    #[getter]
    fn name(&self, py: Python<'_>) -> PyResult<String> {
        self.with(py, |i| i.info().name.clone())
    }
    /// Name of the named graph that the file is in.
    #[pyo3(signature = (graphs="models"))]
    fn graph_name(&self, py: Python<'_>, graphs: &str) -> PyResult<Py<PyAny>> {
        let graphs = crate::query::graphs(graphs)?;
        let id = self.id;
        let name = self
            .data
            .with(py, |ds, _| cimhare::query::graph_name(ds, id, graphs))?;
        crate::value::Out::Iri(name).into_python(py, &self.data)
    }
    /// Whether it is no longer in the dataset.
    #[getter]
    fn is_removed(&self, py: Python<'_>) -> PyResult<bool> {
        self.data.with(py, |ds, _| ds.is_removed(self.id))
    }
    /// Profiles named in the header.
    #[getter]
    fn profiles(&self, py: Python<'_>) -> PyResult<Vec<Profile>> {
        let ids: Vec<ProfileId> = self.with(py, |i| i.profiles().map(|p| p.id()).collect())?;
        let new = |id| Profile::new(&self.data.meta, id);
        Ok(ids.into_iter().map(new).collect())
    }
    /// Adds an object to this file without defining it (rdf:about), for example a load in an SSH
    /// file whose EQ is not loaded.
    fn describe(
        &self,
        py: Python<'_>,
        iri: &str,
        class_name: &Bound<'_, PyAny>,
    ) -> PyResult<Py<PyAny>> {
        let class = class_id(&self.data.meta, class_name)?;
        let reserved = py.detach(|| self.data.model.reserve(Some(iri)));
        let object = reserved.map_err(|e| model_error(py, &self.data, e))?;
        let change = Change::Describe {
            object,
            class,
            instance: self.id,
        };
        apply(&self.data, py, vec![change])?;
        Object::typed(py, &self.data, object)
    }
    /// Model header, or None if the file has none.
    #[getter]
    fn header(&self, py: Python<'_>) -> PyResult<Option<Header>> {
        let (data, id) = (&self.data, self.id);
        self.with(py, |i| io::Header::of(i).map(|h| Header::new(data, id, h)))
    }
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!("<Instance {}>", self.name(py)?))
    }
}

/// Model header, with text as in the file. Setting a field changes the file.
#[pyclass(module = "cimhare")]
pub(crate) struct Header {
    data: Shared<Data>,
    instance: InstanceId,
    #[pyo3(get)]
    /// Model id, such as `urn:uuid:…`.
    id: String,
    #[pyo3(get)]
    /// When the model was made, as in the file.
    created: Option<String>,
    #[pyo3(get)]
    /// The time the model is for, as in the file.
    scenario_time: Option<String>,
    #[pyo3(get)]
    /// Version of the model, as in the file.
    version: Option<String>,
    #[pyo3(get)]
    /// Description of the model.
    description: Option<String>,
    #[pyo3(get)]
    /// IRI of the modelling authority.
    modeling_authority_set: Option<String>,
    #[pyo3(get)]
    /// URIs of the profiles the file conforms to.
    profiles: Vec<String>,
    #[pyo3(get)]
    /// Model ids of the models it needs.
    dependent_on: Vec<String>,
    #[pyo3(get)]
    /// Model ids of the models it replaces.
    supersedes: Vec<String>,
}
impl Header {
    fn new(data: &Shared<Data>, instance: InstanceId, h: io::Header<'_>) -> Self {
        let one = |t: Option<&str>| t.map(str::to_owned);
        let all = |t: Vec<&str>| t.into_iter().map(str::to_owned).collect();
        Self {
            data: data.clone(),
            instance,
            id: h.id.into(),
            created: one(h.created),
            scenario_time: one(h.scenario_time),
            version: one(h.version),
            description: one(h.description),
            modeling_authority_set: one(h.modeling_authority_set),
            profiles: all(h.profiles),
            dependent_on: all(h.dependent_on),
            supersedes: all(h.supersedes),
        }
    }
    fn set(&self, py: Python<'_>, field: io::HeaderField, values: Vec<String>) -> PyResult<()> {
        let change = Change::Header {
            instance: self.instance,
            field,
            values,
        };
        apply(&self.data, py, vec![change]).map(|_| ())
    }
}
#[pymethods]
impl Header {
    #[setter]
    fn set_description(&mut self, py: Python<'_>, v: Option<String>) -> PyResult<()> {
        self.set(
            py,
            io::HeaderField::Description,
            v.clone().into_iter().collect(),
        )?;
        self.description = v;
        Ok(())
    }
    #[setter]
    fn set_scenario_time(&mut self, py: Python<'_>, v: Option<String>) -> PyResult<()> {
        self.set(
            py,
            io::HeaderField::ScenarioTime,
            v.clone().into_iter().collect(),
        )?;
        self.scenario_time = v;
        Ok(())
    }
    #[setter]
    fn set_version(&mut self, py: Python<'_>, v: Option<String>) -> PyResult<()> {
        self.set(
            py,
            io::HeaderField::Version,
            v.clone().into_iter().collect(),
        )?;
        self.version = v;
        Ok(())
    }
    #[setter]
    fn set_modeling_authority_set(&mut self, py: Python<'_>, v: Option<String>) -> PyResult<()> {
        self.set(
            py,
            io::HeaderField::ModelingAuthoritySet,
            v.clone().into_iter().collect(),
        )?;
        self.modeling_authority_set = v;
        Ok(())
    }
    #[setter]
    fn set_dependent_on(&mut self, py: Python<'_>, v: Vec<String>) -> PyResult<()> {
        self.set(py, io::HeaderField::DependentOn, v.clone())?;
        self.dependent_on = v;
        Ok(())
    }
    #[setter]
    fn set_supersedes(&mut self, py: Python<'_>, v: Vec<String>) -> PyResult<()> {
        self.set(py, io::HeaderField::Supersedes, v.clone())?;
        self.supersedes = v;
        Ok(())
    }
    fn __repr__(&self) -> String {
        format!("<Header {}>", self.id)
    }
}

/// What a write did.
#[pyclass(frozen, get_all, module = "cimhare")]
pub(crate) struct WriteReport {
    /// The files written, in order.
    files: Vec<Py<Written>>,
    /// (file, object, property, target) of references that neither the file nor a file it depends
    /// on defines.
    missing: Py<PyAny>,
    /// Model ids that files written depend on but no loaded file has; references that could be in
    /// them are not reported.
    not_loaded: Vec<String>,
    /// Files not written that name a model by an id it no longer has.
    stale: Vec<Instance>,
}
impl WriteReport {
    fn new(py: Python<'_>, data: &Shared<Data>, r: io::WriteReport) -> PyResult<Self> {
        let files = r.files.into_iter().map(|f| {
            let w = Written {
                instance: Instance::new(data, f.instance),
                name: f.name,
                id: f.id,
                supersedes: f.supersedes,
                new_header: f.new_header,
            };
            Py::new(py, w)
        });
        Ok(Self {
            files: files.collect::<PyResult<_>>()?,
            missing: missing(py, data, &r.missing)?,
            not_loaded: r.not_loaded,
            stale: r
                .stale
                .into_iter()
                .map(|i| Instance::new(data, i))
                .collect(),
        })
    }
}
#[pymethods]
impl WriteReport {
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "<WriteReport {} files, {} missing, {} stale>",
            self.files.len(),
            self.missing.bind(py).len()?,
            self.stale.len()
        ))
    }
}
/// References as (file, object, property, target).
fn missing(py: Python<'_>, data: &Shared<Data>, m: &[io::Missing]) -> PyResult<Py<PyAny>> {
    let set = &data.meta.set;
    let all = m.iter().map(|m| {
        let end = names::local(set.end(m.end).iri()).to_owned();
        let t = (
            Instance::new(data, m.instance),
            Object::typed(py, data, m.object)?,
            end,
            Object::typed(py, data, m.target)?,
        );
        t.into_pyobject(py).map(|t| t.into_any().unbind())
    });
    let all: Vec<_> = all.collect::<PyResult<_>>()?;
    Ok(pyo3::types::PyList::new(py, all)?.into_any().unbind())
}
/// One file written.
#[pyclass(frozen, get_all, module = "cimhare")]
pub(crate) struct Written {
    /// The file of the dataset.
    instance: Instance,
    /// Name of the file written, in the directory or zip.
    name: String,
    /// Model id written; None without a header.
    id: Option<String>,
    /// The model id it replaces, if it got a new header.
    supersedes: Option<String>,
    /// Whether it got a new header: new id, `created`, `Supersedes`.
    new_header: bool,
}
#[pymethods]
impl Written {
    fn __repr__(&self) -> String {
        format!("<Written {}>", self.name)
    }
}

/// Something that was repaired or looked odd.
#[pyclass(frozen, get_all, module = "cimhare")]
pub(crate) struct ReadWarning {
    /// Such as `"InvalidValue"`.
    kind: String,
    /// Name of the file, as `Instance.name`.
    file: String,
    /// 0 if it is not about a line.
    line: u32,
    /// What happened.
    message: String,
    /// How often it occurs in the file.
    count: usize,
}
impl From<Notice> for ReadWarning {
    fn from(n: Notice) -> Self {
        Self {
            kind: n.kind,
            file: n.file,
            line: n.line,
            message: n.message,
            count: n.count,
        }
    }
}
#[pymethods]
impl ReadWarning {
    fn __repr__(&self) -> String {
        let (kind, file, line) = (&self.kind, &self.file, self.line);
        format!("<{kind} {file}:{line}: {}>", self.message)
    }
}

/// What difference models did.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Applied {
    /// The files that the differences are for.
    #[pyo3(get)]
    instances: Vec<Instance>,
    /// What did not fit, with `on_conflict="ignore"`.
    #[pyo3(get)]
    conflicts: Vec<DifferenceConflict>,
}
#[pymethods]
impl Applied {
    fn __repr__(&self) -> String {
        let (files, conflicts) = (self.instances.len(), self.conflicts.len());
        format!("<Applied: {files} files, {conflicts} conflicts>")
    }
}

/// Where a difference model does not fit the model it changes.
#[pyclass(frozen, get_all, module = "cimhare")]
#[derive(Clone)]
pub(crate) struct DifferenceConflict {
    /// `"missing"`, `"occupied"` or `"left"`.
    kind: String,
    /// Name of the file with the difference.
    file: String,
    /// IRI of the object.
    object: String,
    /// Qualified name of the property, or None if it is about the object itself.
    name: Option<String>,
    /// What the difference removes or adds, as text.
    value: Option<String>,
    /// What the model has instead, as text.
    found: Option<String>,
}
impl From<io::DifferenceConflict> for DifferenceConflict {
    fn from(c: io::DifferenceConflict) -> Self {
        let m = c.misfit;
        Self {
            kind: binding::misfit_kind(&m).into(),
            file: c.file,
            object: m.object,
            name: m.property.map(|p| names::local(&p).to_owned()),
            value: m.value,
            found: m.found,
        }
    }
}
#[pymethods]
impl DifferenceConflict {
    fn __repr__(&self) -> String {
        let name = self.name.as_deref().unwrap_or("");
        let (value, found) = (&self.value, &self.found);
        format!(
            "<DifferenceConflict {} {} {name}: {value:?}, found {found:?}>",
            self.kind, self.object
        )
    }
}

/// Values on which files disagree.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Conflict {
    object: Object,
    name: String,
    instances: Vec<Instance>,
}
#[pymethods]
impl Conflict {
    /// The object.
    #[getter]
    fn object(&self) -> Object {
        self.object.clone()
    }
    /// Qualified name of the property.
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }
    /// The files that have a value, the one that counts first.
    #[getter]
    fn instances(&self) -> Vec<Instance> {
        self.instances.clone()
    }
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "<Conflict {} {}>",
            self.name,
            self.object.describe(py)?
        ))
    }
}

/// What a deletion does, or would do.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Deletion {
    /// The deleted objects: those asked for, then the cascade.
    #[pyo3(get)]
    objects: Py<Objects>,
    /// References that are removed: object, property, target.
    #[pyo3(get)]
    unlinked: Vec<(Object, String, Object)>,
    /// References that refuse it. Empty with cascade.
    #[pyo3(get)]
    needed_by: Vec<(Object, String, Object)>,
}
impl Deletion {
    fn new(py: Python<'_>, data: &Shared<Data>, d: &store::Deletion) -> PyResult<Self> {
        let objects = Objects::new(data.clone(), d.objects.clone(), None);
        Ok(Self {
            objects: Py::new(py, objects)?,
            unlinked: links(data, &d.unlinked),
            needed_by: links(data, &d.needed_by),
        })
    }
}
#[pymethods]
impl Deletion {
    fn __repr__(&self) -> String {
        format!(
            "<Deletion: {} objects, {} links removed, {} refusing>",
            self.objects.get().len(),
            self.unlinked.len(),
            self.needed_by.len()
        )
    }
}
