// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Results of SPARQL queries.

use crate::dataset::Instance;
use crate::errors;
use crate::shared::{Data, Shared};
use crate::value::Out;
use cimhare::meta::LiteralId;
use cimhare::query::{self, Answer, Cell, Graphs, QueryOptions, Rows, Values};
use pyo3::exceptions::{PyIndexError, PyKeyError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyList, PyString, PyTuple};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;

pub(crate) fn time_limit(seconds: Option<f64>) -> PyResult<Option<Duration>> {
    let limit = seconds.map(Duration::try_from_secs_f64).transpose();
    limit.map_err(|e| PyValueError::new_err(format!("timeout: {e}")))
}
pub(crate) fn graphs(name: &str) -> PyResult<Graphs> {
    match name {
        "models" => Ok(Graphs::Models),
        "files" => Ok(Graphs::Files),
        _ => Err(PyValueError::new_err("graphs is models or files")),
    }
}
pub(crate) fn run(
    py: Python<'_>,
    data: &Shared<Data>,
    text: &str,
    instances: Option<Vec<Py<Instance>>>,
    timeout: Option<f64>,
    values: &str,
    graphs: Graphs,
) -> PyResult<QueryResult> {
    let ids = instances.map(|all| {
        let ids = all.iter().map(|i| i.get().id_in(data));
        ids.collect::<PyResult<Vec<_>>>()
    });
    let options = QueryOptions {
        instances: ids.transpose()?,
        timeout: time_limit(timeout)?,
        values: match values {
            "typed" => Values::Typed,
            "text" => Values::Text,
            _ => return Err(PyValueError::new_err("values is typed or text")),
        },
        graphs,
    };
    let found = data.with_released(py, |ds, _| query::query(ds, text, &options))?;
    let found = found.map_err(errors::query)?;
    let (answer, rows) = match found.answer {
        Answer::Boolean(b) => (Some(b), Rows::default()),
        Answer::Rows(rows) => (None, rows),
    };
    Ok(QueryResult {
        data: data.clone(),
        rows: Arc::new(rows),
        answer,
        warnings: found.warnings,
    })
}

/// What a query found: the rows of a SELECT, or the answer of an ASK.
#[pyclass(frozen, sequence, module = "cimhare")]
pub(crate) struct QueryResult {
    data: Shared<Data>,
    rows: Arc<Rows>,
    answer: Option<bool>,
    warnings: Vec<String>,
}
impl QueryResult {
    fn row(&self, index: usize) -> Row {
        Row {
            data: self.data.clone(),
            rows: Arc::clone(&self.rows),
            index,
        }
    }
    /// Positions of the rows that are equal to this value.
    fn find<'a>(&'a self, value: &'a Bound<'_, PyAny>) -> impl Iterator<Item = usize> + 'a {
        let row = value.cast::<Row>().ok();
        let all = row
            .into_iter()
            .flat_map(|r| (0..self.rows.count).map(move |i| (r, i)));
        all.filter(|(r, i)| self.row(*i).same(r.get()))
            .map(|(_, i)| i)
    }
}
#[pymethods]
impl QueryResult {
    /// Names of the variables, without `?`.
    #[getter]
    fn names(&self) -> Vec<String> {
        self.rows.names.clone()
    }
    /// The answer of an ASK; None for a SELECT.
    #[getter]
    fn answer(&self) -> Option<bool> {
        self.answer
    }
    /// Parts of the query that are valid but probably do not mean what they should.
    #[getter]
    fn warnings(&self) -> Vec<String> {
        self.warnings.clone()
    }
    fn __len__(&self) -> usize {
        self.rows.count
    }
    fn __bool__(&self) -> bool {
        self.answer.unwrap_or(self.rows.count > 0)
    }
    fn __getitem__<'py>(
        &self,
        py: Python<'py>,
        index: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        if let Ok(slice) = index.cast::<pyo3::types::PySlice>() {
            let s = slice.indices(self.rows.count as isize)?;
            let at = (0..s.slicelength as isize).map(|i| (s.start + i * s.step) as usize);
            let rows = at.map(|i| Bound::new(py, self.row(i)));
            return Ok(PyList::new(py, rows.collect::<PyResult<Vec<_>>>()?)?.into_any());
        }
        let i = position(index.extract()?, self.rows.count);
        let i = i.ok_or_else(|| PyIndexError::new_err("there is no such row"))?;
        Ok(Bound::new(py, self.row(i))?.into_any())
    }
    /// Position of a row.
    #[pyo3(signature = (value, start=0, stop=isize::MAX, /))]
    fn index(&self, value: &Bound<'_, PyAny>, start: isize, stop: isize) -> PyResult<usize> {
        let len = self.rows.count;
        let place = |i: isize| match i < 0 {
            true => len.saturating_sub(i.unsigned_abs()),
            false => len.min(i as usize),
        };
        let mut found = self.find(value).skip_while(|i| *i < place(start));
        let found = found.next().filter(|i| *i < place(stop));
        found.ok_or_else(|| PyValueError::new_err("the row is not in the result"))
    }
    /// How often a row occurs.
    #[pyo3(signature = (value, /))]
    fn count(&self, value: &Bound<'_, PyAny>) -> usize {
        self.find(value).count()
    }
    fn __contains__(&self, value: &Bound<'_, PyAny>) -> bool {
        self.find(value).next().is_some()
    }
    /// A `pyarrow.Table`, one column per variable.
    fn to_arrow<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        if self.answer.is_some() {
            return Err(PyValueError::new_err("an ASK has no table"));
        }
        let batch = self
            .data
            .with_released(py, |ds, _| cimhare::arrow::query_table(ds, &self.rows))?;
        crate::arrow::table(py, batch.map_err(errors::export)?)
    }
    fn __repr__(&self) -> String {
        match self.answer {
            Some(true) => "<QueryResult: True>".into(),
            Some(false) => "<QueryResult: False>".into(),
            None => {
                let names = self.rows.names.join(", ");
                format!("<QueryResult: {} rows, {names}>", self.rows.count)
            }
        }
    }
}
/// A position that can count from the end.
fn position(i: isize, len: usize) -> Option<usize> {
    let i = match i < 0 {
        true => i.checked_add(len as isize)?,
        false => i,
    };
    usize::try_from(i).ok().filter(|i| *i < len)
}

/// A value of a result, to turn into a Python object.
pub(crate) fn value(cell: Option<&Cell>) -> Out {
    match cell {
        None => Out::None,
        Some(Cell::Object(o)) => Out::Object(*o),
        Some(Cell::Literal(l)) => Out::Literal(*l),
        Some(Cell::Iri(t)) => Out::Iri(t.clone()),
        Some(Cell::Text(t)) => Out::Text(t.clone()),
        Some(Cell::Blank(label)) => Out::Text(format!("_:{label}")),
        Some(Cell::Float(x)) => Out::Float(*x),
        Some(Cell::Integer(x)) => Out::Integer(*x),
        Some(Cell::Boolean(x)) => Out::Boolean(*x),
        Some(Cell::LangText { text, language }) => Out::LangText(text.clone(), language.clone()),
        // a type this binding does not know yet
        Some(c) => Out::Invalid(format!("{c:?}")),
    }
}

/// One row of a result.
#[pyclass(frozen, sequence, module = "cimhare")]
pub(crate) struct Row {
    data: Shared<Data>,
    rows: Arc<Rows>,
    index: usize,
}
impl Row {
    fn cells(&self) -> &[Option<Cell>] {
        let n = self.rows.names.len();
        &self.rows.cells[self.index * n..][..n]
    }
    fn literal(&self, l: LiteralId) -> &str {
        self.data.meta.set.literal(l).local_name()
    }
    /// The same names and values. Objects of different datasets are different.
    fn same(&self, other: &Row) -> bool {
        let one_dataset = self.data == other.data;
        let same = |(a, b): (&Option<Cell>, &Option<Cell>)| match (a, b) {
            (Some(Cell::Object(_)), Some(Cell::Object(_))) if !one_dataset => false,
            (Some(Cell::Literal(a)), Some(Cell::Literal(b))) => {
                self.literal(*a) == other.literal(*b)
            }
            (a, b) => a == b,
        };
        self.rows.names == other.rows.names && self.cells().iter().zip(other.cells()).all(same)
    }
    fn value(&self, py: Python<'_>, column: usize) -> PyResult<Py<PyAny>> {
        value(self.cells()[column].as_ref()).into_python(py, &self.data)
    }
    fn all(&self, py: Python<'_>) -> PyResult<Vec<Py<PyAny>>> {
        (0..self.rows.names.len())
            .map(|c| self.value(py, c))
            .collect()
    }
}
#[pymethods]
impl Row {
    /// Names of the variables, so that `dict(row)` works.
    fn keys(&self) -> Vec<String> {
        self.rows.names.clone()
    }
    fn __len__(&self) -> usize {
        self.rows.names.len()
    }
    /// A value by name or position.
    fn __getitem__(&self, key: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let names = &self.rows.names;
        let column = if let Ok(name) = key.cast::<PyString>() {
            let name = name.to_str()?;
            let bare = name.strip_prefix('?').unwrap_or(name);
            names.iter().position(|n| n == bare).ok_or_else(|| {
                PyKeyError::new_err(format!("no variable {bare}, only {}", names.join(", ")))
            })?
        } else {
            position(key.extract()?, names.len())
                .ok_or_else(|| PyIndexError::new_err("there is no such column"))?
        };
        self.value(key.py(), column)
    }
    /// The values, so that `line, r = row` works.
    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(PyTuple::new(py, self.all(py)?)?.try_iter()?.into_any())
    }
    fn __eq__(&self, other: &Bound<'_, PyAny>) -> bool {
        other.cast::<Row>().is_ok_and(|r| self.same(r.get()))
    }
    fn __hash__(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.rows.names.hash(&mut h);
        for c in self.cells() {
            match c {
                Some(Cell::Literal(l)) => self.literal(*l).hash(&mut h),
                c => c.hash(&mut h),
            }
        }
        h.finish()
    }
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        let values = self.all(py)?;
        let texts = self.rows.names.iter().zip(values).map(|(n, v)| {
            let v = v.bind(py).repr()?;
            Ok(format!("{n}={v}"))
        });
        let texts = texts.collect::<PyResult<Vec<_>>>()?;
        Ok(format!("<Row {}>", texts.join(", ")))
    }
}
