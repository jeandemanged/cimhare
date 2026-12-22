// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Objects one by one and in lists.

use crate::dataset::Instance;
use crate::errors::{self, UnresolvedError};
use crate::profiles::{ClassInfo, Property, class_id};
use crate::shared::{Data, Member, Shared};
use crate::value::{Out, dict, gather, new_value};
use cimhare::binding::{Change, ModelError, NewValue};
use cimhare::columns::{self, Column, Values};
use cimhare::meta::{AttrId, ClassId, EndId, PropertyId};
use cimhare::names::{self, NameError};
use cimhare::store::{self, Dataset, InstanceId, ObjectId};
use numpy::PyArray1;
use pyo3::IntoPyObjectExt;
use pyo3::exceptions::{PyIndexError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::intern;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyFloat, PyList, PySlice, PyString, PyTuple};
use std::collections::{HashMap, HashSet};

/// Why a property of an object cannot be used.
enum Miss {
    Unresolved(String),
    NoClass(String, String),
    Name(NameError),
}
impl Miss {
    /// `or` is for names.
    fn error(self, or: fn(NameError) -> PyErr) -> PyErr {
        match self {
            Miss::Unresolved(iri) => {
                UnresolvedError::new_err(format!("no loaded file describes {iri}"))
            }
            Miss::NoClass(iri, name) => or(NameError::Unknown {
                name,
                place: format!("{iri} (the profiles do not have its class)"),
                similar: vec![],
            }),
            Miss::Name(e) => or(e),
        }
    }
}
fn member(data: &Data, o: store::Object<'_>, name: &str) -> Result<Member, Miss> {
    match o.class() {
        Some(c) => data.meta.member(c.id(), name).map_err(Miss::Name),
        None if o.is_resolved() => Err(Miss::NoClass(o.iri(), name.into())),
        None => Err(Miss::Unresolved(o.iri())),
    }
}
fn no_associations() -> PyErr {
    PyTypeError::new_err("Objects.set is for attributes; change associations object by object")
}
/// The class of an object, for names.
fn class_of(o: store::Object<'_>, name: &str) -> Result<ClassId, Miss> {
    match o.class() {
        Some(c) => Ok(c.id()),
        None if o.is_resolved() => Err(Miss::NoClass(o.iri(), name.into())),
        None => Err(Miss::Unresolved(o.iri())),
    }
}
/// The id of an object of this dataset.
pub(crate) fn object_id(data: &Shared<Data>, v: &Bound<'_, PyAny>) -> PyResult<ObjectId> {
    let Ok(o) = v.cast::<Object>() else {
        let kind = v.get_type().name()?;
        return Err(PyTypeError::new_err(format!(
            "an association takes objects, not {kind}"
        )));
    };
    match o.get().data == *data {
        true => Ok(o.get().id),
        false => Err(PyValueError::new_err("the object is of another dataset")),
    }
}
/// The changes that give a property of an object of `class` a value. `None` removes it.
pub(crate) fn changes_for(
    data: &Shared<Data>,
    (object, class): (ObjectId, ClassId),
    name: &str,
    value: Option<&Bound<'_, PyAny>>,
    instance: Option<InstanceId>,
    or: fn(NameError) -> PyErr,
) -> PyResult<Vec<Change>> {
    let member = data.meta.member(class, name).map_err(or)?;
    if let Member::Attribute(attribute) = member {
        // `None` is refused: `del` removes a value
        let value = value.map(new_value).transpose()?;
        return Ok(vec![Change::Set {
            object,
            attribute,
            value,
            instance,
        }]);
    }
    let value = value.filter(|v| !v.is_none());
    Ok(match member {
        Member::Attribute(_) => vec![],
        Member::One(end) => match value {
            Some(v) => vec![Change::Link {
                object,
                end,
                target: object_id(data, v)?,
                instance,
            }],
            None => vec![Change::Links {
                object,
                end,
                targets: vec![],
            }],
        },
        Member::Many(end, _) => {
            if instance.is_some() {
                let text = format!("{name} takes several objects; use .{name}.add()");
                return Err(PyTypeError::new_err(text));
            }
            let mut targets = vec![];
            if let Some(v) = value {
                if v.is_instance_of::<Object>() || v.is_instance_of::<PyString>() {
                    let text = format!("{name} takes a list of objects");
                    return Err(PyTypeError::new_err(text));
                }
                for t in v.try_iter()? {
                    targets.push(object_id(data, &t?)?);
                }
            }
            vec![Change::Links {
                object,
                end,
                targets,
            }]
        }
    })
}
/// Applies changes, or keeps them for the end of the block.
pub(crate) fn apply(
    data: &Shared<Data>,
    py: Python<'_>,
    changes: Vec<Change>,
) -> PyResult<Vec<store::Deletion>> {
    py.detach(|| data.change(changes))
        .map_err(|e| model_error(py, data, e))
}
/// Like `errors::model`, with the objects that refuse a deletion.
pub(crate) fn model_error(py: Python<'_>, data: &Shared<Data>, e: ModelError) -> PyErr {
    let ModelError::Edit(store::EditError::Needed { by, .. }) = &e else {
        return errors::model(e);
    };
    let links = links(data, by);
    let error = errors::DeleteRefused::new_err(e.to_string());
    match error.value(py).setattr("needed_by", links) {
        Ok(()) => error,
        Err(e) => e,
    }
}
/// Links as Python gets them: object, name of the end, target.
pub(crate) fn links(data: &Shared<Data>, all: &[store::Link]) -> Vec<(Object, String, Object)> {
    let name = |e| names::local(data.meta.set.end(e).iri()).to_owned();
    let new = |id| Object::new(data.clone(), id);
    let link = |l: &store::Link| (new(l.object), name(l.end), new(l.target));
    all.iter().map(link).collect()
}

/// Members of [`Object`] that are not from the profiles.
const OWN: [&str; 11] = [
    "iri",
    "mrid",
    "class_name",
    "class_info",
    "is_resolved",
    "instances",
    "is_a",
    "get_all",
    "set_in",
    "to_dict",
    "referrers",
];

/// An object of a dataset. Its properties are Python attributes.
#[pyclass(frozen, eq, hash, subclass, module = "cimhare")]
#[derive(PartialEq, Eq, Hash, Clone)]
pub(crate) struct Object {
    data: Shared<Data>,
    id: ObjectId,
}
impl Object {
    pub fn new(data: Shared<Data>, id: ObjectId) -> Self {
        Self { data, id }
    }
    /// The object as Python gets it: of its generated class if a typed package wraps the dataset.
    pub fn typed(py: Python<'_>, data: &Shared<Data>, id: ObjectId) -> PyResult<Py<PyAny>> {
        let plain = Object::new(data.clone(), id);
        let has_types = data.types.lock().is_ok_and(|t| !t.given.is_empty());
        if !has_types {
            return plain.into_py_any(py);
        }
        let class = data.with(py, |ds, _| ds.object_by_id(id).class().map(|c| c.id()))?;
        let Some(class) = class else {
            return plain.into_py_any(py);
        };
        let ty = {
            let mut types = data
                .types
                .lock()
                .map_err(|_| PyRuntimeError::new_err("broken"))?;
            if let Some(found) = types.found.get(&class) {
                found.as_ref().map(|t| t.clone_ref(py))
            } else {
                let set = &data.meta.set;
                let mut chain =
                    std::iter::once(set.class(class)).chain(set.class(class).ancestors());
                let found = chain.find_map(|c| types.given.get(&c.id()).map(|t| t.clone_ref(py)));
                types
                    .found
                    .insert(class, found.as_ref().map(|t| t.clone_ref(py)));
                found
            }
        };
        match ty {
            Some(ty) => Ok(ty.bind(py).call1((plain,))?.unbind()),
            None => plain.into_py_any(py),
        }
    }
    fn with<R: Send>(
        &self,
        py: Python<'_>,
        f: impl FnOnce(&Dataset, store::Object<'_>) -> R + Send,
    ) -> PyResult<R> {
        self.data.with(py, |ds, _| f(ds, ds.object_by_id(self.id)))
    }
    pub fn describe(&self, py: Python<'_>) -> PyResult<String> {
        self.with(py, |_, o| {
            let class = match o.class() {
                Some(c) => c.local_name(),
                None if o.is_resolved() => "object of unknown class",
                None => "unresolved",
            };
            format!("<{class} {}>", o.iri())
        })
    }
    fn read(&self, py: Python<'_>, name: &str, or: fn(NameError) -> PyErr) -> PyResult<Py<PyAny>> {
        let data = &*self.data;
        let read = |ds: &Dataset, o: store::Object<'_>| {
            Ok(match member(data, o, name)? {
                Member::Attribute(a) => {
                    let set = ds.profile_set();
                    o.get(a).map_or(Out::None, |v| Out::of(set, v))
                }
                Member::One(e) => o.target(e).map_or(Out::None, |t| Out::Object(t.id())),
                Member::Many(e, class) => {
                    let all = o.targets(e).map(store::Object::id).collect();
                    Out::Targets(self.id, e, all, class)
                }
            })
        };
        let mut found = self.with(py, read)?;
        // created in this block: no targets yet, but `add` works
        if let Err(Miss::Unresolved(_)) = found
            && let Some(class) = data.pending_class(self.id)
            && let Ok(Member::Many(e, target)) = data.meta.member(class, name)
        {
            found = Ok(Out::Targets(self.id, e, vec![], target));
        }
        found
            .map_err(|m: Miss| m.error(or))?
            .into_python(py, &self.data)
    }
    fn change(
        &self,
        py: Python<'_>,
        name: &str,
        value: Option<&Bound<'_, PyAny>>,
        instance: Option<InstanceId>,
        or: fn(NameError) -> PyErr,
    ) -> PyResult<()> {
        let class = match self.with(py, |_, o| class_of(o, name))? {
            Ok(c) => c,
            // created in this block
            Err(Miss::Unresolved(iri)) => match self.data.pending_class(self.id) {
                Some(c) => c,
                None => return Err(Miss::Unresolved(iri).error(or)),
            },
            Err(m) => return Err(m.error(or)),
        };
        let changes = changes_for(&self.data, (self.id, class), name, value, instance, or)?;
        apply(&self.data, py, changes).map(|_| ())
    }
    fn attribute(&self, py: Python<'_>, name: &str) -> PyResult<AttrId> {
        let found = self.with(py, |_, o| member(&self.data, o, name))?;
        match found.map_err(|m| m.error(errors::key))? {
            Member::Attribute(a) => Ok(a),
            _ => Err(PyValueError::new_err(format!("{name} is not an attribute"))),
        }
    }
}
#[pymethods]
impl Object {
    /// The same object, for generated classes: `ACLineSegment(obj)`.
    #[new]
    fn copy(other: &Bound<'_, Object>) -> Object {
        other.get().clone()
    }
    /// Identifier: urn:uuid:… for UUIDs, otherwise as written.
    #[getter]
    fn iri(&self, py: Python<'_>) -> PyResult<String> {
        self.with(py, |_, o| o.iri())
    }
    /// The CIM mRID: the IdentifiedObject.mRID value if a file gives one, otherwise the identifier
    /// without urn:uuid: and a leading _.
    #[getter]
    fn mrid(&self, py: Python<'_>) -> PyResult<String> {
        self.with(py, |_, o| o.mrid())
    }
    /// Most specific class, or None.
    #[getter]
    fn class_name(&self, py: Python<'_>) -> PyResult<Option<String>> {
        self.with(py, |_, o| o.class().map(|c| c.local_name().to_owned()))
    }
    /// Description of that class, or None.
    #[getter]
    fn class_info(&self, py: Python<'_>) -> PyResult<Option<ClassInfo>> {
        let class = self.with(py, |_, o| o.class().map(|c| c.id()))?;
        Ok(class.map(|c| ClassInfo::new(&self.data.meta, c)))
    }
    /// Whether some file describes the object.
    #[getter]
    fn is_resolved(&self, py: Python<'_>) -> PyResult<bool> {
        self.with(py, |_, o| o.is_resolved())
    }
    /// The files that describe the object.
    #[getter]
    fn instances(&self, py: Python<'_>) -> PyResult<Vec<Instance>> {
        let ids: Vec<_> = self.with(py, |_, o| {
            o.fragments().map(|f| f.instance().id()).collect()
        })?;
        Ok(Instance::list(&self.data, ids))
    }

    /// Faster than `__getattr__` alone: Python would build an error each time before it calls that.
    fn __getattribute__<'py>(
        slf: &Bound<'py, Self>,
        name: &Bound<'py, PyString>,
    ) -> PyResult<Py<PyAny>> {
        let (py, text) = (slf.py(), name.to_str()?);
        // a generated class has its own members first; `__getattr__` then reads what they lack
        if text.starts_with('_') || OWN.contains(&text) || !slf.is_exact_instance_of::<Object>() {
            let base = py.get_type::<PyAny>();
            let value = base.call_method1(intern!(py, "__getattribute__"), (slf, name))?;
            return Ok(value.unbind());
        }
        slf.get().read(py, text, errors::attribute)
    }
    /// Called if the other one fails, and gives the error.
    fn __getattr__(&self, py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
        self.read(py, name, errors::attribute)
    }
    fn __setattr__(&self, py: Python<'_>, name: &str, value: &Bound<'_, PyAny>) -> PyResult<()> {
        self.change(py, name, Some(value), None, errors::attribute)
    }
    fn __delattr__(&self, py: Python<'_>, name: &str) -> PyResult<()> {
        self.change(py, name, None, None, errors::attribute)
    }
    fn __getitem__(&self, py: Python<'_>, name: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        self.read(py, &Property::single(name)?, errors::key)
    }
    fn __setitem__(&self, name: &Bound<'_, PyAny>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let property = Property::single(name)?;
        self.change(name.py(), &property, Some(value), None, errors::key)
    }
    fn __delitem__(&self, name: &Bound<'_, PyAny>) -> PyResult<()> {
        let property = Property::single(name)?;
        self.change(name.py(), &property, None, None, errors::key)
    }
    fn __dir__(slf: &Bound<'_, Self>) -> PyResult<Vec<String>> {
        let mut all: Vec<String> = slf.get_type().dir()?.extract()?;
        let this = slf.get();
        if let Some(c) = this.with(slf.py(), |_, o| o.class().map(|c| c.id()))? {
            all.extend(this.data.meta.short_names(c));
        }
        Ok(all)
    }
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        self.describe(py)
    }

    /// Whether the class is this one or a subclass of it.
    fn is_a(&self, class_name: &Bound<'_, PyAny>) -> PyResult<bool> {
        let id = class_id(&self.data.meta, class_name)?;
        self.with(class_name.py(), |_, o| {
            o.class().is_some_and(|c| c.is_a(id))
        })
    }
    /// Every value of an attribute, with the file that gives it.
    fn get_all(&self, name: &Bound<'_, PyAny>) -> PyResult<Vec<(Instance, Py<PyAny>)>> {
        let py = name.py();
        let name = Property::single(name)?;
        let a = self.attribute(py, &name)?;
        let all: Vec<_> = self.with(py, |ds, o| {
            let set = ds.profile_set();
            o.get_all(a).map(|(i, v)| (i, Out::of(set, v))).collect()
        })?;
        all.into_iter()
            .map(|(i, v)| Ok((Instance::new(&self.data, i), v.into_python(py, &self.data)?)))
            .collect()
    }
    /// Sets a property in a given file.
    fn set_in(
        &self,
        instance: &Bound<'_, Instance>,
        name: &Bound<'_, PyAny>,
        value: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let property = Property::single(name)?;
        let instance = instance.get().id_in(&self.data)?;
        self.change(
            name.py(),
            &property,
            Some(value),
            Some(instance),
            errors::key,
        )
    }
    /// Everything the files say, in one call.
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let all = self.with(py, everything)?;
        dict(py, &self.data, all)
    }
    /// Every object that refers to this one, with the name of the property.
    fn referrers(&self, py: Python<'_>) -> PyResult<Vec<(String, Py<PyAny>)>> {
        let all: Vec<_> = self.with(py, |ds, o| {
            let name = |e| names::local(ds.profile_set().end(e).iri()).to_owned();
            o.referrers().map(|(e, r)| (name(e), r.id())).collect()
        })?;
        let new = |id| Object::typed(py, &self.data, id);
        all.into_iter()
            .map(|(name, id)| Ok((name, new(id)?)))
            .collect()
    }
}

/// Names and values of an object, in the order of the files. Files that agree give one value.
fn everything(ds: &Dataset, o: store::Object<'_>) -> Vec<(String, Out)> {
    let set = ds.profile_set();
    // a short name that two properties have is no use as a key
    let mut short: HashMap<&str, PropertyId> = HashMap::new();
    let mut key = |p: PropertyId| {
        let iri = names::iri(set, p);
        match *short.entry(names::short(iri)).or_insert(p) == p {
            true => names::short(iri).to_owned(),
            false => iri.to_owned(),
        }
    };
    let mut values: Vec<(AttrId, store::Value<'_>)> = vec![];
    let mut targets: Vec<(cimhare::meta::EndId, Vec<ObjectId>)> = vec![];
    let mut undeclared: Vec<store::Statement<'_>> = vec![];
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
        all.push((key(PropertyId::Attribute(a)), Out::of(set, v)));
    }
    let mut all = gather(all.into_iter());
    for (e, ids) in targets {
        let value = match ids[..] {
            // as for attributes of the object, a list only depends on the profiles
            [one] if !names::is_many(set, e) => Out::Object(one),
            _ => Out::List(ids.into_iter().map(Out::Object).collect()),
        };
        all.push((key(PropertyId::End(e)), value));
    }
    let undeclared = undeclared.into_iter();
    let entry = |s: store::Statement<'_>| (s.predicate.to_owned(), Out::of_statement(s.value));
    all.extend(gather(undeclared.map(entry)));
    all
}

/// Several objects, in order.
#[pyclass(frozen, sequence, subclass, module = "cimhare")]
pub(crate) struct Objects {
    data: Shared<Data>,
    ids: Vec<ObjectId>,
    /// A class that all have.
    class: Option<ClassId>,
}
impl Objects {
    pub fn new(data: Shared<Data>, ids: Vec<ObjectId>, class: Option<ClassId>) -> Self {
        Self { data, ids, class }
    }
    fn object(&self, py: Python<'_>, id: ObjectId) -> PyResult<Py<PyAny>> {
        Object::typed(py, &self.data, id)
    }
    pub fn len(&self) -> usize {
        self.ids.len()
    }
    /// Position of an object from `start` on.
    fn find(&self, value: &Bound<'_, PyAny>, start: usize) -> Option<usize> {
        let o = value.cast::<Object>().ok()?.get();
        let same = o.data == self.data;
        let at = |id: &ObjectId| *id == o.id;
        same.then(|| self.ids.iter().skip(start).position(at))?
            .map(|i| i + start)
    }
    fn links(&self, name: &Bound<'_, PyAny>) -> PyResult<columns::Links> {
        let property = Property::single(name)?;
        let follow = |ds: &Dataset| columns::follow(ds, self.class, &self.ids, &property);
        let links = self.data.with_released(name.py(), |ds, _| follow(ds))?;
        links.map_err(errors::key)
    }
}
#[pymethods]
impl Objects {
    /// `Objects[ACLineSegment]`, for type hints.
    #[classmethod]
    fn __class_getitem__(
        cls: &Bound<'_, pyo3::types::PyType>,
        item: &Bound<'_, PyAny>,
    ) -> PyResult<Py<PyAny>> {
        let alias = cls.py().import("types")?.getattr("GenericAlias")?;
        Ok(alias.call1((cls, item))?.unbind())
    }
    fn __len__(&self) -> usize {
        self.ids.len()
    }
    fn __getitem__(&self, index: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let py = index.py();
        if let Ok(s) = index.cast::<PySlice>() {
            let s = s.indices(self.ids.len() as isize)?;
            let at = |i: usize| self.ids[(s.start + i as isize * s.step) as usize];
            let ids = (0..s.slicelength).map(at).collect();
            return Objects::new(self.data.clone(), ids, self.class).into_py_any(py);
        }
        let i: isize = index.extract()?;
        let i = if i < 0 {
            i + self.ids.len() as isize
        } else {
            i
        };
        match usize::try_from(i).ok().and_then(|i| self.ids.get(i)) {
            Some(id) => self.object(py, *id),
            None => Err(PyIndexError::new_err("there are not that many objects")),
        }
    }
    fn __iter__(slf: Bound<'_, Self>) -> ObjectIterator {
        let len = slf.get().ids.len();
        ObjectIterator {
            objects: slf.unbind(),
            range: 0..len,
            back: false,
        }
    }
    fn __reversed__(slf: Bound<'_, Self>) -> ObjectIterator {
        ObjectIterator {
            back: true,
            ..Self::__iter__(slf)
        }
    }
    fn __contains__(&self, value: &Bound<'_, PyAny>) -> bool {
        self.find(value, 0).is_some()
    }
    /// Position of an object.
    #[pyo3(signature = (value, start=0, stop=isize::MAX, /))]
    fn index(&self, value: &Bound<'_, PyAny>, start: isize, stop: isize) -> PyResult<usize> {
        let len = self.ids.len();
        let place = |i: isize| match i < 0 {
            true => len.saturating_sub(i.unsigned_abs()),
            false => i as usize,
        };
        let stop = place(stop);
        let found = self.find(value, place(start)).filter(|i| *i < stop);
        found.ok_or_else(|| PyValueError::new_err("the object is not in the list"))
    }
    /// How often an object occurs.
    #[pyo3(signature = (value, /))]
    fn count(&self, value: &Bound<'_, PyAny>) -> usize {
        match value.cast::<Object>() {
            Ok(o) if o.get().data == self.data => {
                self.ids.iter().filter(|id| **id == o.get().id).count()
            }
            _ => 0,
        }
    }
    fn __repr__(&self) -> String {
        match self.class {
            Some(c) => format!(
                "<{} objects of {}>",
                self.ids.len(),
                self.data.meta.class(c).local_name()
            ),
            None => format!("<{} objects>", self.ids.len()),
        }
    }

    /// Values of many objects in one call, one row per object.
    #[pyo3(signature = (*paths))]
    fn columns<'py>(
        slf: &Bound<'py, Self>,
        paths: &Bound<'py, PyTuple>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let (py, this) = (slf.py(), slf.get());
        let paths: Vec<_> = paths
            .iter()
            .map(|p| Property::new(&p))
            .collect::<PyResult<_>>()?;
        let queries: Vec<_> = paths.iter().map(|p| p.query.as_str()).collect();
        let read = |ds: &Dataset| {
            let columns = columns::read(ds, this.class, &this.ids, &queries)?;
            Ok(columns.into_iter().map(|c| Array::new(ds, c)).collect())
        };
        let found: Result<Vec<_>, NameError> = this.data.with_released(py, |ds, _| read(ds))?;
        let (arrays, invalid) = (PyDict::new(py), PyDict::new(py));
        for (path, (array, wrong)) in paths.iter().zip(found.map_err(errors::key)?) {
            arrays.set_item(&path.text, array.into_python(py)?)?;
            if wrong > 0 {
                invalid.set_item(&path.text, wrong)?;
            }
        }
        let table = py.import("cimhare")?.getattr("Table")?;
        table.call_method1("_new", (slf, arrays, invalid))
    }
    /// A `pyarrow.Table` of the objects: `iri`, `class`, then one column per path, or by default every
    /// attribute and single-valued association of their class.
    #[pyo3(signature = (*paths))]
    fn to_arrow<'py>(
        slf: &Bound<'py, Self>,
        paths: &Bound<'py, PyTuple>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let (py, this) = (slf.py(), slf.get());
        let columns: Vec<(String, String)> = if paths.is_empty() {
            let Some(class) = this.class else {
                let message = "these objects have no single class: give the paths";
                return Err(PyValueError::new_err(message));
            };
            this.data.with(py, |ds, _| {
                cimhare::arrow::default_columns(ds.profile_set(), class)
            })?
        } else {
            paths
                .iter()
                .map(|p| Property::new(&p).map(|p| (p.text, p.query)))
                .collect::<PyResult<_>>()?
        };
        let batch = this.data.with_released(py, |ds, _| {
            cimhare::arrow::table(ds, this.class, &this.ids, &columns)
        })?;
        crate::arrow::table(py, batch.map_err(errors::export)?)
    }
    /// All targets of an association, each once, in order of first appearance.
    fn follow(&self, name: &Bound<'_, PyAny>) -> PyResult<Objects> {
        let links = self.links(name)?;
        let mut seen = HashSet::new();
        let mut ids = links.targets;
        ids.retain(|id| seen.insert(*id));
        Ok(Objects::new(self.data.clone(), ids, links.class))
    }
    /// Like follow, with one entry per link: the position of the source, and the target.
    fn follow_pairs<'py>(
        &self,
        name: &Bound<'py, PyAny>,
    ) -> PyResult<(Bound<'py, PyArray1<i64>>, Objects)> {
        let links = self.links(name)?;
        let sources = links.sources.into_iter().map(i64::from).collect();
        Ok((
            PyArray1::from_vec(name.py(), sources),
            Objects::new(self.data.clone(), links.targets, links.class),
        ))
    }
    /// Sets an attribute: one value for all, or one for each. All or nothing.
    fn set(&self, name: &Bound<'_, PyAny>, values: &Bound<'_, PyAny>) -> PyResult<()> {
        let py = name.py();
        let property = Property::single(name)?;
        let values = NewValues::new(values)?;
        if let NewValues::Each(v) = &values
            && v.len() != self.ids.len()
        {
            return Err(PyValueError::new_err(format!(
                "{} values for {} objects",
                v.len(),
                self.ids.len()
            )));
        }
        let changes = |ds: &Dataset| {
            let mut changes = Vec::with_capacity(self.ids.len());
            for (i, id) in self.ids.iter().enumerate() {
                let Some(value) = values.get(i) else {
                    continue;
                };
                changes.push(Change::Set {
                    object: *id,
                    attribute: match member(&self.data, ds.object_by_id(*id), &property)? {
                        Member::Attribute(a) => a,
                        _ => return Ok(None),
                    },
                    value: Some(value.clone()),
                    instance: None,
                });
            }
            Ok(Some(changes))
        };
        let changes = self.data.with_released(py, |ds, _| changes(ds))?;
        let changes = changes.map_err(|m: Miss| m.error(errors::key))?;
        apply(&self.data, py, changes.ok_or_else(no_associations)?).map(|_| ())
    }
    /// For Table.
    fn _iris(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        let iri = |ds: &Dataset, id: &ObjectId| ds.object_by_id(*id).iri();
        self.data
            .with_released(py, |ds, _| self.ids.iter().map(|id| iri(ds, id)).collect())
    }
}

/// The targets of an association of one object, as they were when read. `add` and `remove` change the
/// association, not this list.
#[pyclass(frozen, extends = Objects, module = "cimhare")]
pub(crate) struct Targets {
    object: ObjectId,
    end: EndId,
}
impl Targets {
    pub fn new(object: ObjectId, end: EndId) -> Self {
        Self { object, end }
    }
    fn change(slf: &Bound<'_, Self>, objects: &Bound<'_, PyTuple>, add: bool) -> PyResult<()> {
        let (this, data) = (slf.get(), &slf.as_super().get().data);
        let mut changes = vec![];
        for o in objects {
            let target = object_id(data, &o)?;
            let (object, end) = (this.object, this.end);
            changes.push(match add {
                true => Change::Link {
                    object,
                    end,
                    target,
                    instance: None,
                },
                false => Change::Unlink {
                    object,
                    end,
                    target,
                },
            });
        }
        apply(data, slf.py(), changes).map(|_| ())
    }
}
#[pymethods]
impl Targets {
    /// Links objects. Where the other side allows only one, they leave their old one.
    #[pyo3(signature = (*objects))]
    fn add(slf: &Bound<'_, Self>, objects: &Bound<'_, PyTuple>) -> PyResult<()> {
        Self::change(slf, objects, true)
    }
    /// Removes links. Removing a mandatory one is refused at the end of the block.
    #[pyo3(signature = (*objects))]
    fn remove(slf: &Bound<'_, Self>, objects: &Bound<'_, PyTuple>) -> PyResult<()> {
        Self::change(slf, objects, false)
    }
}

#[pyclass(module = "cimhare")]
pub(crate) struct ObjectIterator {
    objects: Py<Objects>,
    range: std::ops::Range<usize>,
    back: bool,
}
#[pymethods]
impl ObjectIterator {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }
    fn __next__(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let i = match self.back {
            true => self.range.next_back(),
            false => self.range.next(),
        };
        let Some(i) = i else {
            return Ok(None);
        };
        let objects = self.objects.get();
        objects.object(py, objects.ids[i]).map(Some)
    }
    fn __length_hint__(&self) -> usize {
        self.range.len()
    }
}

/// Values for [`Objects::set`]. `None` leaves the object as it is.
enum NewValues {
    All(NewValue),
    Each(Vec<Option<NewValue>>),
}
impl NewValues {
    fn new(v: &Bound<'_, PyAny>) -> PyResult<NewValues> {
        if !v.is_instance_of::<PyString>() && v.hasattr("__len__")? {
            let list = match v.is_instance_of::<PyList>() || v.is_instance_of::<PyTuple>() {
                true => v.clone(),
                false => {
                    let array = v.py().import("numpy")?.call_method1("asanyarray", (v,))?;
                    let dimensions: usize = array.getattr("ndim")?.extract()?;
                    if dimensions != 1 {
                        return Err(PyValueError::new_err("the values must be a list"));
                    }
                    // gives None for masked values
                    array.call_method0("tolist")?
                }
            };
            let one = |v: PyResult<Bound<'_, PyAny>>| {
                let v = v?;
                let nan = v.cast::<PyFloat>().is_ok_and(|x| x.value().is_nan());
                match nan || v.is_none() {
                    true => Ok(None),
                    false => new_value(&v).map(Some),
                }
            };
            return Ok(NewValues::Each(
                list.try_iter()?.map(one).collect::<PyResult<_>>()?,
            ));
        }
        if v.is_none() {
            return Err(PyTypeError::new_err("None is not a value"));
        }
        new_value(v).map(NewValues::All)
    }
    fn get(&self, i: usize) -> Option<&NewValue> {
        match self {
            NewValues::All(v) => Some(v),
            NewValues::Each(v) => v[i].as_ref(),
        }
    }
}

/// A column on its way to NumPy.
enum Array {
    Float(Vec<f64>),
    /// With the mask: true if missing.
    Integer(Vec<i64>, Vec<bool>),
    Boolean(Vec<bool>, Vec<bool>),
    /// Distinct texts, and for each row which one.
    Text(Vec<String>, Vec<Option<usize>>),
}
impl Array {
    /// Also gives the number of invalid values.
    fn new(ds: &Dataset, c: Column) -> (Array, usize) {
        /// Numbers the distinct ids.
        fn distinct<K: Copy + Eq + std::hash::Hash>(
            ids: Vec<Option<K>>,
            text: impl Fn(K) -> String,
        ) -> Array {
            let (mut seen, mut texts) = (HashMap::new(), vec![]);
            let mut number = |id: K| {
                *seen.entry(id).or_insert_with(|| {
                    texts.push(text(id));
                    texts.len() - 1
                })
            };
            let rows = ids.into_iter().map(|id| id.map(&mut number)).collect();
            Array::Text(texts, rows)
        }
        let mask = |n: usize| (0..n).map(|i| !c.is_valid(i)).collect();
        let array = match &c.values {
            Values::Float(_) => None,
            Values::Integer(v) => Some(Array::Integer(v.clone(), mask(v.len()))),
            Values::Boolean(v) => Some(Array::Boolean(v.clone(), mask(v.len()))),
            Values::Text { offsets, bytes } => {
                let text = |w: &[i64]| {
                    String::from_utf8_lossy(&bytes[w[0] as usize..w[1] as usize]).into_owned()
                };
                let (mut texts, mut rows) = (vec![], vec![]);
                for (i, w) in offsets.windows(2).enumerate() {
                    rows.push(c.is_valid(i).then(|| {
                        texts.push(text(w));
                        texts.len() - 1
                    }));
                }
                Some(Array::Text(texts, rows))
            }
            _ => None,
        };
        let invalid = c.invalid;
        let set = ds.profile_set();
        let array = array.unwrap_or_else(|| match c.values {
            Values::Float(v) => Array::Float(v),
            Values::Literal(v) => distinct(v, |l| set.literal(l).local_name().into()),
            Values::Object(v) => distinct(v, |o| ds.object_by_id(o).iri()),
            _ => Array::Text(vec![], vec![]),
        });
        (array, invalid)
    }
    fn into_python(self, py: Python<'_>) -> PyResult<Bound<'_, PyAny>> {
        fn masked<'py, T: numpy::Element>(
            py: Python<'py>,
            values: Vec<T>,
            mask: Vec<bool>,
        ) -> PyResult<Bound<'py, PyAny>> {
            let arrays = (PyArray1::from_vec(py, values), PyArray1::from_vec(py, mask));
            let ma = py.import("numpy")?.getattr("ma")?;
            ma.call_method1("MaskedArray", arrays)
        }
        match self {
            Array::Float(v) => Ok(PyArray1::from_vec(py, v).into_any()),
            Array::Integer(v, mask) => masked(py, v, mask),
            Array::Boolean(v, mask) => masked(py, v, mask),
            Array::Text(texts, rows) => {
                let texts: Vec<Py<PyAny>> = texts
                    .iter()
                    .map(|t| PyString::new(py, t).into_any().unbind())
                    .collect();
                let one =
                    |r: Option<usize>| r.map_or_else(|| py.None(), |i| texts[i].clone_ref(py));
                let rows: Vec<Py<PyAny>> = rows.into_iter().map(one).collect();
                Ok(PyArray1::from_vec(py, rows).into_any())
            }
        }
    }
}
