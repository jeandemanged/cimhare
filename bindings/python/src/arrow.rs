// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Arrow tables to `pyarrow`, through the Arrow C stream interface: the numbers are not copied.

use arrow_array::ffi_stream::FFI_ArrowArrayStream;
use arrow_array::{RecordBatch, RecordBatchIterator};
use pyo3::exceptions::{PyImportError, PyRuntimeError};
use pyo3::prelude::*;
use pyo3::types::PyCapsule;
use std::sync::Mutex;

/// Hands one record batch to whoever asks for it once, by the PyCapsule interface.
#[pyclass(module = "cimhare", name = "_ArrowStream", frozen)]
struct Stream(Mutex<Option<RecordBatch>>);

#[pymethods]
impl Stream {
    #[pyo3(signature = (requested_schema=None))]
    fn __arrow_c_stream__<'py>(
        &self,
        py: Python<'py>,
        requested_schema: Option<Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyCapsule>> {
        let _ = requested_schema;
        let batch = self
            .0
            .lock()
            .ok()
            .and_then(|mut b| b.take())
            .ok_or_else(|| PyRuntimeError::new_err("the table was taken already"))?;
        let schema = batch.schema();
        let reader = RecordBatchIterator::new([Ok(batch)], schema);
        let stream = FFI_ArrowArrayStream::new(Box::new(reader));
        PyCapsule::new_with_value(py, stream, c"arrow_array_stream")
    }
}

/// A `pyarrow.Table`.
pub(crate) fn table(py: Python<'_>, batch: RecordBatch) -> PyResult<Bound<'_, PyAny>> {
    let pyarrow = py.import("pyarrow").map_err(|_| {
        PyImportError::new_err("to_arrow needs pyarrow 14 or newer: pip install pyarrow")
    })?;
    let stream = Bound::new(py, Stream(Mutex::new(Some(batch))))?;
    pyarrow.call_method1("table", (stream,))
}
