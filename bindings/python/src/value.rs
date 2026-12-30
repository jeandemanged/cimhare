// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Values on their way between a dataset and Python.

use crate::errors;
use crate::object::{Object, Objects, Targets};
use crate::shared::{Data, Member, Shared};
use cimhare::binding::NewValue;
use cimhare::meta::{AttrId, ClassId, EndId, LiteralId, ProfileSet};
use cimhare::names::{self, NameError};
use cimhare::store::{self, ObjectId, StatementValue, Value};
use pyo3::IntoPyObjectExt;
use pyo3::exceptions::{PyOverflowError, PyTypeError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString};

/// A copy of something in a dataset, made while the dataset is locked.
#[derive(Clone)]
pub(crate) enum Out {
    None,
    Float(f64),
    Integer(i64),
    Boolean(bool),
    Text(String),
    Literal(LiteralId),
    /// The IRI of something that is not an object.
    Iri(String),
    LangText(String, String),
    Invalid(String),
    Compound(Parts),
    Object(ObjectId),
    /// Targets of an association: the object, the end, the targets and their class.
    Targets(ObjectId, EndId, Vec<ObjectId>, ClassId),
    List(Vec<Out>),
    Dict(Vec<(String, Out)>),
}
/// A class of the Python part of the package.
pub(crate) fn python_class<'py>(
    py: Python<'py>,
    cell: &'py PyOnceLock<Py<PyAny>>,
    name: &str,
) -> PyResult<&'py Bound<'py, PyAny>> {
    let class = || Ok::<_, PyErr>(py.import("cimhare")?.getattr(name)?.unbind());
    Ok(cell.get_or_try_init(py, class)?.bind(py))
}
/// Content of a compound.
#[derive(Clone)]
pub(crate) struct Parts {
    class: Option<ClassId>,
    values: Vec<(AttrId, Out)>,
    /// Predicate and value.
    undeclared: Vec<(String, Out)>,
}

impl Out {
    pub fn of(set: &ProfileSet, v: Value<'_>) -> Out {
        match v {
            Value::Float(x) => Out::Float(x),
            Value::Integer(x) => Out::Integer(x),
            Value::Boolean(x) => Out::Boolean(x),
            Value::Text(t) => Out::Text(t.into()),
            Value::LangText { text, language } => Out::LangText(text.into(), language.into()),
            Value::Literal(l) => Out::Literal(l),
            Value::Compound(c) => Out::Compound(Parts::of(set, c)),
            Value::Invalid(t) => Out::Invalid(t.into()),
            // a type this binding does not know yet
            v => Out::Invalid(format!("{v:?}")),
        }
    }
    pub fn of_statement(v: StatementValue<'_>) -> Out {
        match v {
            StatementValue::Object(o) => Out::Object(o),
            StatementValue::Iri(i) => Out::Iri(i.into()),
            StatementValue::Text { text, language, .. } => match language {
                Some(l) => Out::LangText(text.into(), l.into()),
                None => Out::Text(text.into()),
            },
            StatementValue::Nested(all) => {
                let all = all.into_iter();
                let entry =
                    |s: store::Statement<'_>| (s.predicate.into(), Out::of_statement(s.value));
                Out::Dict(gather(all.map(entry)))
            }
            v => Out::Invalid(format!("{v:?}")),
        }
    }
    pub fn into_python(self, py: Python<'_>, data: &Shared<Data>) -> PyResult<Py<PyAny>> {
        let data = || data.clone();
        match self {
            Out::None => Ok(py.None()),
            Out::Float(x) => x.into_py_any(py),
            Out::Integer(x) => x.into_py_any(py),
            Out::Boolean(x) => x.into_py_any(py),
            Out::Text(t) => t.into_py_any(py),
            Out::Literal(l) => data().meta.enum_value(py, l),
            Out::Iri(t) => {
                static IRI: PyOnceLock<Py<PyAny>> = PyOnceLock::new();
                Ok(python_class(py, &IRI, "Iri")?.call1((t,))?.unbind())
            }
            Out::LangText(text, language) => LangStr { text, language }.into_py_any(py),
            Out::Invalid(text) => Invalid { text }.into_py_any(py),
            Out::Compound(parts) => Compound {
                data: data(),
                parts,
            }
            .into_py_any(py),
            Out::Object(id) => Object::typed(py, &data(), id),
            Out::Targets(object, end, ids, class) => {
                let list = Objects::new(data(), ids, Some(class));
                let targets =
                    PyClassInitializer::from(list).add_subclass(Targets::new(object, end));
                Bound::new(py, targets)?.into_py_any(py)
            }
            Out::List(all) => {
                let data = data();
                let all = all.into_iter().map(|v| v.into_python(py, &data));
                PyList::new(py, all.collect::<PyResult<Vec<_>>>()?)?.into_py_any(py)
            }
            Out::Dict(all) => dict(py, &data(), all)?.into_py_any(py),
        }
    }
}

pub(crate) fn dict<'py>(
    py: Python<'py>,
    data: &Shared<Data>,
    all: Vec<(String, Out)>,
) -> PyResult<Bound<'py, PyDict>> {
    let dict = PyDict::new(py);
    for (name, value) in all {
        dict.set_item(name, value.into_python(py, data)?)?;
    }
    Ok(dict)
}

/// Puts values with the same name into a list.
pub(crate) fn gather(all: impl Iterator<Item = (String, Out)>) -> Vec<(String, Out)> {
    let mut out: Vec<(String, Out)> = vec![];
    for (name, value) in all {
        match out.iter_mut().find(|e| e.0 == name) {
            None => out.push((name, value)),
            Some((_, Out::List(list))) => list.push(value),
            Some((_, first)) => {
                let one = std::mem::replace(first, Out::None);
                *first = Out::List(vec![one, value]);
            }
        }
    }
    out
}

impl Parts {
    fn of(set: &ProfileSet, c: store::Compound<'_>) -> Parts {
        Parts {
            class: c.class(),
            values: c.values().map(|(a, v)| (a, Out::of(set, v))).collect(),
            undeclared: c
                .undeclared()
                .map(|s| (s.predicate.into(), Out::of_statement(s.value)))
                .collect(),
        }
    }
}

/// A value with parts. Read only.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Compound {
    data: Shared<Data>,
    parts: Parts,
}
impl Compound {
    fn find(&self, name: &str) -> Result<Out, NameError> {
        let Some(class) = self.parts.class else {
            return Err(NameError::Unknown {
                name: name.into(),
                place: "a compound of unknown class".into(),
                similar: vec![],
            });
        };
        let Member::Attribute(a) = self.data.meta.member(class, name)? else {
            return Ok(Out::None);
        };
        let value = self.parts.values.iter().find(|v| v.0 == a);
        Ok(value.map_or(Out::None, |v| v.1.clone()))
    }
}
#[pymethods]
impl Compound {
    /// Class according to the profiles.
    #[getter]
    fn class_name(&self) -> Option<&str> {
        let class = self.parts.class?;
        Some(self.data.meta.class(class).local_name())
    }
    fn __getattr__(&self, py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
        let v = self.find(name).map_err(errors::attribute)?;
        v.into_python(py, &self.data)
    }
    fn __getitem__(&self, py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
        let v = self.find(name).map_err(errors::key)?;
        v.into_python(py, &self.data)
    }
    /// Everything the file says.
    fn to_dict<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let set = &self.data.meta.set;
        let name = |a: AttrId| names::short(set.attribute(a).iri()).to_owned();
        let values = self.parts.values.iter().map(|v| (name(v.0), v.1.clone()));
        let all = values.chain(self.parts.undeclared.iter().cloned());
        dict(py, &self.data, gather(all))
    }
    fn __dir__(slf: &Bound<'_, Self>) -> PyResult<Vec<String>> {
        let mut all: Vec<String> = slf.get_type().dir()?.extract()?;
        let this = slf.get();
        if let Some(c) = this.parts.class {
            all.extend(this.data.meta.short_names(c));
        }
        Ok(all)
    }
    fn __repr__(slf: &Bound<'_, Self>) -> PyResult<String> {
        let values = slf.get().to_dict(slf.py())?.repr()?;
        let class = slf.get().class_name().unwrap_or("Compound");
        Ok(format!("<{class} {values}>"))
    }
}

/// Text with a language.
#[pyclass(frozen, eq, hash, get_all, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct LangStr {
    /// The text.
    text: String,
    /// Language tag, such as `en`.
    language: String,
}
#[pymethods]
impl LangStr {
    #[new]
    fn new(text: String, language: String) -> Self {
        Self { text, language }
    }
    fn __str__(&self) -> &str {
        &self.text
    }
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let repr = |s: &str| PyString::new(py, s).repr().map(|r| r.to_string());
        Ok(format!(
            "LangStr({}, {})",
            repr(&self.text)?,
            repr(&self.language)?
        ))
    }
}

/// Text from a file that is not valid for the type of the attribute.
#[pyclass(frozen, eq, hash, get_all, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Invalid {
    /// The text as in the file.
    text: String,
}
#[pymethods]
impl Invalid {
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "<Invalid {}>",
            PyString::new(py, &self.text).repr()?
        ))
    }
}

/// Reads a value for an attribute. Also takes NumPy scalars.
pub(crate) fn new_value(v: &Bound<'_, PyAny>) -> PyResult<NewValue> {
    if let Ok(x) = v.cast::<PyFloat>() {
        return Ok(NewValue::Float(x.value()));
    }
    if let Ok(x) = v.cast::<PyString>() {
        return Ok(NewValue::Text(x.to_str()?.to_owned()));
    }
    if let Ok(x) = v.cast::<PyBool>() {
        return Ok(NewValue::Boolean(x.is_true()));
    }
    if let Ok(x) = v.cast::<LangStr>() {
        let x = x.get();
        return Ok(NewValue::LangText(x.text.clone(), x.language.clone()));
    }
    let refused = || {
        let kind = v.get_type().name();
        let kind = kind.map_or_else(|_| "value".into(), |n| n.to_string());
        PyTypeError::new_err(match v.is_none() {
            true => "None is not a value; use del to remove one".into(),
            false => format!("cannot set an attribute to a {kind}"),
        })
    };
    // an array of one element would also convert
    if v.is_none() || v.hasattr("__len__")? {
        return Err(refused());
    }
    if let Ok(x) = v.extract::<bool>() {
        return Ok(NewValue::Boolean(x));
    }
    match v.extract::<i64>() {
        Ok(x) => return Ok(NewValue::Integer(x)),
        Err(e) if v.is_instance_of::<PyInt>() && e.is_instance_of::<PyOverflowError>(v.py()) => {
            return Err(e);
        }
        Err(_) => {}
    }
    v.extract::<f64>()
        .map(NewValue::Float)
        .map_err(|_| refused())
}
