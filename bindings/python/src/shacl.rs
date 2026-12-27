// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! SHACL validation.

use crate::dataset::{Instance, inputs};
use crate::errors;
use crate::object::Object;
use crate::query::value;
use crate::shared::{Data, Shared};
use cimhare::query::Cell;
use cimhare::shacl::{self, Scope, Severity, ValidateOptions};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::PyTuple;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;

/// Reads SHACL shapes from Turtle files, or from directories and zips with them.
#[pyfunction]
#[pyo3(signature = (*inputs))]
#[pyo3(name = "load_shapes")]
pub(crate) fn load_shapes(py: Python<'_>, inputs: &Bound<'_, PyTuple>) -> PyResult<Shapes> {
    let all = self::inputs(inputs, 1)?;
    let shapes = py.detach(|| shacl::Shapes::load(&all));
    Ok(Shapes(Arc::new(shapes.map_err(errors::shapes)?)))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    py: Python<'_>,
    data: &Shared<Data>,
    shapes: &Shapes,
    instances: Option<Vec<Py<Instance>>>,
    scope: Option<&str>,
    severity: Option<&str>,
    limit: Option<usize>,
    timeout: Option<f64>,
    threads: usize,
) -> PyResult<Report> {
    let ids = instances.map(|all| {
        let ids = all.iter().map(|i| i.get().id_in(data));
        ids.collect::<PyResult<Vec<_>>>()
    });
    let options = ValidateOptions {
        instances: ids.transpose()?,
        scope: match scope {
            None => None,
            Some("instance") => Some(Scope::Instance),
            Some("together") => Some(Scope::Together),
            Some(_) => return Err(PyValueError::new_err("scope is instance or together")),
        },
        threads,
        timeout: crate::query::time_limit(timeout)?,
        severity: match severity {
            None => None,
            Some("Info") => Some(Severity::Info),
            Some("Warning") => Some(Severity::Warning),
            Some("Violation") => Some(Severity::Violation),
            Some(_) => {
                return Err(PyValueError::new_err(
                    "severity is Info, Warning or Violation",
                ));
            }
        },
        limit: match limit.map(NonZeroUsize::new) {
            None => None,
            Some(None) => return Err(PyValueError::new_err("limit is at least 1")),
            Some(limit) => limit,
        },
    };
    // the IRIs are taken now: an object that is deleted later has none
    let (report, iris) = data.with_released(py, |ds, _| {
        let report = shacl::validate(ds, &shapes.0, &options);
        let iris: Vec<_> = report.results().map(|r| r.object(ds)).collect();
        (report, iris)
    })?;
    Ok(Report {
        found: Arc::new(Found {
            data: data.clone(),
            report,
            iris,
        }),
        results: PyOnceLock::new(),
    })
}

/// SHACL shapes.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Shapes(Arc<shacl::Shapes>);
#[pymethods]
impl Shapes {
    /// The files with shapes to run.
    #[getter]
    fn files(&self) -> Vec<ShapeFile> {
        let new = |f: &shacl::ShapeFile| ShapeFile {
            name: f.name().to_owned(),
            iri: f.iri().map(str::to_owned),
            profile: f.keyword().map(str::to_owned),
        };
        self.0.files().iter().map(new).collect()
    }
    /// What cannot be checked.
    #[getter]
    fn problems(&self) -> Vec<ShapeProblem> {
        let new = |p: &shacl::ShapeProblem| ShapeProblem {
            file: p.file.clone(),
            shape: p.shape.clone(),
            reason: p.reason.clone(),
        };
        self.0.problems().iter().map(new).collect()
    }
    fn __repr__(&self) -> String {
        let (files, problems) = (self.0.files().len(), self.0.problems().len());
        format!("<Shapes: {files} files, {problems} problems>")
    }
}
/// A file with shapes.
#[pyclass(frozen, get_all, module = "cimhare")]
pub(crate) struct ShapeFile {
    /// File name.
    name: String,
    /// IRI of its version, if it gives one.
    iri: Option<String>,
    /// Keyword of the profile that it is for.
    profile: Option<String>,
}
#[pymethods]
impl ShapeFile {
    fn __repr__(&self) -> String {
        format!("<ShapeFile {}>", self.name)
    }
}
/// Something in a shape file that cannot be checked.
#[pyclass(frozen, get_all, module = "cimhare")]
pub(crate) struct ShapeProblem {
    /// File name.
    file: String,
    /// IRI of the shape; None for the whole file.
    shape: Option<String>,
    /// What is wrong.
    reason: String,
}
#[pymethods]
impl ShapeProblem {
    fn __repr__(&self) -> String {
        let place = self.shape.as_ref().unwrap_or(&self.file);
        format!("<ShapeProblem {place}: {}>", self.reason)
    }
}

struct Found {
    data: Shared<Data>,
    report: shacl::Report,
    iris: Vec<String>,
}
/// What a validation found.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct Report {
    found: Arc<Found>,
    /// Not in `Found`, to which each result refers.
    results: PyOnceLock<Py<PyTuple>>,
}
#[pymethods]
impl Report {
    /// Whether there are no results, and nothing that could not be checked.
    #[getter]
    fn conforms(&self) -> bool {
        self.found.report.conforms()
    }
    /// What does not conform.
    #[getter]
    fn results<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let make = || {
            let new = |index| Bound::new(py, ValidationResult(Arc::clone(&self.found), index));
            let all: PyResult<Vec<_>> = (0..self.found.report.len()).map(new).collect();
            Ok(PyTuple::new(py, all?)?.unbind())
        };
        let all: PyResult<&Py<PyTuple>> = self.results.get_or_try_init(py, make);
        Ok(all?.bind(py).clone())
    }
    /// The shape files that ran, and on what.
    #[getter]
    fn runs(&self) -> Vec<ShapeRun> {
        let r = &self.found.report;
        let new = |x: &shacl::Run| ShapeRun {
            shape_file: r.shapes().files()[x.file()].name().to_owned(),
            scope: x.scope().name(),
            instances: Instance::list(&self.found.data, x.instances().to_vec()),
            result_count: x.results(),
        };
        r.runs().iter().map(new).collect()
    }
    /// What could not be checked.
    #[getter]
    fn not_run(&self) -> Vec<NotRun> {
        let new = |(file, n): (Option<&str>, &shacl::NotRun)| NotRun {
            shape_file: file.map(str::to_owned),
            shape: n.shape().map(str::to_owned),
            instance: n.instance().map(|i| Instance::new(&self.found.data, i)),
            reason: n.reason().to_owned(),
        };
        self.found.report.not_run().map(new).collect()
    }
    /// The results as a `pyarrow.Table`.
    fn to_arrow<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let table = |ds: &_, _: &_| cimhare::arrow::report_table(ds, &self.found.report);
        let batch = self.found.data.with_released(py, table)?;
        crate::arrow::table(py, batch.map_err(errors::export)?)
    }
    /// Writes it as an `sh:ValidationReport` in Turtle, into a new file.
    fn write_turtle(&self, py: Python<'_>, path: PathBuf) -> PyResult<()> {
        let write = |ds: &_, _: &_| self.found.report.write_turtle(ds, &path);
        let done = self.found.data.with_released(py, write)?;
        done.map_err(|e| errors::model(e.into()))
    }
    fn __repr__(&self) -> String {
        let r = &self.found.report;
        let (results, not_run) = (r.len(), r.not_run().len());
        format!("<Report: {results} results, {not_run} not run>")
    }
}

/// Something that does not conform to a shape.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct ValidationResult(Arc<Found>, usize);
impl ValidationResult {
    fn get(&self) -> shacl::ValidationResult<'_> {
        self.0.report.result(self.1)
    }
}
#[pymethods]
impl ValidationResult {
    /// The object that was checked.
    #[getter]
    fn object(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        match self.get().focus() {
            Cell::Object(o) => Object::typed(py, &self.0.data, *o).map(Some),
            _ => Ok(None),
        }
    }
    /// IRI of what was checked.
    #[getter]
    fn iri(&self) -> &str {
        &self.0.iris[self.1]
    }
    /// Name of its class.
    #[getter]
    fn class_name(&self) -> Option<&str> {
        self.get().class()
    }
    /// The property, or path.
    #[getter]
    fn property(&self) -> Option<String> {
        self.get().property()
    }
    /// IRI of the property.
    #[getter]
    fn property_iri(&self) -> Option<&str> {
        self.get().property_iri()
    }
    /// The value that does not conform.
    #[getter]
    fn value(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        value(&self.0.data, self.get().value()).into_python(py, &self.0.data)
    }
    /// How serious it is.
    #[getter]
    fn severity(&self) -> &str {
        self.get().severity().name()
    }
    /// The message of the shape.
    #[getter]
    fn message(&self) -> String {
        self.get().message()
    }
    /// What the constraint expects.
    #[getter]
    fn expected(&self) -> String {
        self.get().expected()
    }
    /// The constraint of SHACL.
    #[getter]
    fn constraint(&self) -> &'static str {
        self.get().constraint()
    }
    /// IRI of the shape.
    #[getter]
    fn shape(&self) -> &str {
        self.get().shape().iri()
    }
    /// Name of the shape.
    #[getter]
    fn shape_name(&self) -> &str {
        self.get().shape().name()
    }
    /// Name of the file with the shape.
    #[getter]
    fn shape_file(&self) -> &str {
        self.get().file().name()
    }
    /// The file with the object.
    #[getter]
    fn instance(&self) -> Option<Instance> {
        let new = |i| Instance::new(&self.0.data, i);
        self.get().instance().map(new)
    }
    fn __repr__(&self) -> String {
        let r = self.get();
        let property = r.property().map(|p| format!(" {p}")).unwrap_or_default();
        let (severity, message) = (r.severity().name(), r.message());
        format!("<{severity} {}{property}: {message}>", self.iri())
    }
}

/// A shape file that ran on some files of the dataset.
#[pyclass(frozen, get_all, module = "cimhare")]
pub(crate) struct ShapeRun {
    /// Name of the shape file.
    shape_file: String,
    /// What it ran on: `instance`, `model`, `merged` or `together`.
    scope: &'static str,
    /// The files.
    instances: Vec<Instance>,
    /// Number of results.
    result_count: usize,
}
#[pymethods]
impl ShapeRun {
    fn __repr__(&self) -> String {
        let (file, scope, n) = (&self.shape_file, self.scope, self.result_count);
        format!("<ShapeRun {file}, {scope}: {n} results>")
    }
}
/// Something that could not be checked.
#[pyclass(frozen, get_all, module = "cimhare")]
pub(crate) struct NotRun {
    /// Name of the shape file.
    shape_file: Option<String>,
    /// IRI of the shape.
    shape: Option<String>,
    /// The file that is not checked.
    instance: Option<Instance>,
    /// Why.
    reason: String,
}
#[pymethods]
impl NotRun {
    fn __repr__(&self) -> String {
        let place = self.shape.as_ref().or(self.shape_file.as_ref());
        let place = place.map(|p| format!(" {p}")).unwrap_or_default();
        format!("<NotRun{place}: {}>", self.reason)
    }
}
