// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Errors as Python exceptions. The classes are in `__init__.py`.

use cimhare::binding::ModelError;
use cimhare::io::{ReadError as IoReadError, WriteError as IoWriteError};
use cimhare::meta;
use cimhare::names::NameError;
use pyo3::exceptions::{
    PyAttributeError, PyFileExistsError, PyKeyError, PyOSError, PyRuntimeError, PyValueError,
};
use pyo3::{PyErr, import_exception};
use std::io::Error as OsError;

import_exception!(cimhare, ProfileError);
import_exception!(cimhare, ReadError);
import_exception!(cimhare, DifferenceError);
import_exception!(cimhare, WriteError);
import_exception!(cimhare, QueryError);
import_exception!(cimhare, QueryTimeout);
import_exception!(cimhare, EditError);
import_exception!(cimhare, UnresolvedError);
import_exception!(cimhare, DeleteRefused);

/// Python chooses the class by the number, such as `FileNotFoundError`. On Windows that is the last argument, a code of
/// the system, from which it makes the first one; elsewhere it ignores the last one.
fn os_error(path: String, e: &OsError) -> PyErr {
    match e.raw_os_error() {
        Some(number) => {
            let text = e.to_string();
            let text = text.split(" (os error").next().unwrap_or_default();
            PyOSError::new_err((number, text.to_owned(), path, number))
        }
        None => PyOSError::new_err(format!("{path}: {e}")),
    }
}

pub(crate) fn profiles(e: meta::Error) -> PyErr {
    match e {
        meta::Error::Io { path, source } => os_error(path, &source),
        e => ProfileError::new_err(e.to_string()),
    }
}

pub(crate) fn model(e: ModelError) -> PyErr {
    match e {
        ModelError::Profiles(e) => profiles(e),
        ModelError::Read(IoReadError::Io { path, source }) => os_error(path, &source),
        ModelError::Read(e) => ReadError::new_err(e.to_string()),
        ModelError::Write(IoWriteError::Io { path, source }) => os_error(path, &source),
        ModelError::Write(IoWriteError::Exists(path)) => {
            PyFileExistsError::new_err(format!("{path} exists"))
        }
        ModelError::Write(e) => WriteError::new_err(e.to_string()),
        ModelError::Edit(e) => EditError::new_err(e.to_string()),
        ModelError::Broken => PyRuntimeError::new_err(e.to_string()),
    }
}

pub(crate) fn query(e: cimhare::query::QueryError) -> PyErr {
    match e {
        cimhare::query::QueryError::Timeout(_) => QueryTimeout::new_err(e.to_string()),
        e => QueryError::new_err(e.to_string()),
    }
}

pub(crate) fn shapes(e: cimhare::shacl::ShapesError) -> PyErr {
    match e {
        cimhare::shacl::ShapesError::Read(e) => model(ModelError::Read(e)),
        e => ReadError::new_err(e.to_string()),
    }
}

pub(crate) fn export(e: cimhare::arrow::ExportError) -> PyErr {
    use cimhare::arrow::ExportError;
    match e {
        ExportError::Name(e) => key(e),
        ExportError::Io { path, source } if source.kind() == std::io::ErrorKind::AlreadyExists => {
            PyFileExistsError::new_err(format!("{} exists", path.display()))
        }
        ExportError::Io { path, source } => os_error(path.display().to_string(), &source),
        e => PyRuntimeError::new_err(e.to_string()),
    }
}

/// For names in calls and in `[]`.
pub(crate) fn key(e: NameError) -> PyErr {
    match e {
        NameError::Unknown { .. } | NameError::NoFile { .. } => PyKeyError::new_err(e.to_string()),
        _ => PyValueError::new_err(e.to_string()),
    }
}
/// For names after a dot.
pub(crate) fn attribute(e: NameError) -> PyErr {
    PyAttributeError::new_err(e.to_string())
}
