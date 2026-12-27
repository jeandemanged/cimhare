// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Python binding of cimhare. The API is documented in `python/cimhare/__init__.pyi`.
//!
//! Locks: no Python code runs while a dataset is locked, and no thread waits for a dataset while it
//! holds the GIL. Otherwise two threads could wait for each other. So results are copied out of the
//! dataset first ([`value::Out`]) and turned into Python objects afterwards.

mod arrow;
mod dataset;
mod errors;
mod journal;
mod object;
mod profiles;
mod query;
mod shacl;
mod shared;
mod value;

use pyo3::prelude::*;

#[pymodule]
fn _cimhare(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_function(wrap_pyfunction!(profiles::load_profiles, m)?)?;
    m.add_function(wrap_pyfunction!(dataset::read, m)?)?;
    m.add_class::<profiles::ProfileSet>()?;
    m.add_class::<profiles::Profile>()?;
    m.add_class::<profiles::Classes>()?;
    m.add_class::<profiles::ClassRef>()?;
    m.add_class::<profiles::PropertyRef>()?;
    m.add_class::<profiles::ClassInfo>()?;
    m.add_class::<profiles::PropertyInfo>()?;
    m.add_class::<profiles::EnumInfo>()?;
    m.add_class::<profiles::LiteralInfo>()?;
    m.add_class::<profiles::Multiplicity>()?;
    m.add_class::<profiles::ResourceInfo>()?;
    m.add_class::<profiles::Role>()?;
    m.add_class::<profiles::ClassUsage>()?;
    m.add_class::<profiles::ValueType>()?;
    m.add_class::<dataset::Dataset>()?;
    m.add_class::<dataset::Edit>()?;
    m.add_class::<dataset::Instance>()?;
    m.add_class::<dataset::Header>()?;
    m.add_class::<dataset::WriteReport>()?;
    m.add_class::<dataset::Written>()?;
    m.add_class::<dataset::ReadWarning>()?;
    m.add_class::<dataset::Conflict>()?;
    m.add_class::<dataset::Applied>()?;
    m.add_class::<dataset::DifferenceConflict>()?;
    m.add_class::<query::QueryResult>()?;
    m.add_class::<query::Row>()?;
    m.add_function(wrap_pyfunction!(shacl::load_shapes, m)?)?;
    m.add_class::<shacl::Shapes>()?;
    m.add_class::<shacl::ShapeFile>()?;
    m.add_class::<shacl::ShapeProblem>()?;
    m.add_class::<shacl::Report>()?;
    m.add_class::<shacl::ValidationResult>()?;
    m.add_class::<shacl::ShapeRun>()?;
    m.add_class::<shacl::NotRun>()?;
    m.add_class::<object::Object>()?;
    m.add_class::<object::Objects>()?;
    m.add_class::<object::Targets>()?;
    m.add_class::<dataset::Deletion>()?;
    m.add_class::<journal::Checkpoint>()?;
    m.add_class::<journal::Commit>()?;
    m.add_class::<journal::Changes>()?;
    m.add_class::<journal::Change>()?;
    m.add_class::<journal::Subscription>()?;
    m.add_class::<value::Compound>()?;
    m.add_class::<value::LangStr>()?;
    m.add_class::<value::Invalid>()?;
    Ok(())
}
