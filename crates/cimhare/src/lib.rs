// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Reads, edits and writes IEC CIM models.
//!
//! This crate puts the others together: [`meta`] describes the profiles, [`store`] holds the model, and
//! [`io`] reads and writes files. It adds access by name, for code that is not compiled for certain
//! profiles: [`names`] finds classes and properties, and [`columns`] copies values of many objects. [`query`] runs
//! SPARQL queries, and [`shacl`] checks a model with SHACL shapes.
//!
//! ```no_run
//! use cimhare::{columns, io, meta, names};
//! # fn f() -> Result<(), Box<dyn std::error::Error>> {
//! let mut registry = meta::Registry::new();
//! let (cgmes, _) = registry.load("CGMES 3.0", &[meta::Source::dir("CGMES/RDFS")])?;
//! let ds = io::read(&registry, &[io::Input::path("grid.zip")], &io::ReadOptions::default())?.dataset;
//!
//! let station = names::class(&cgmes, "Substation")?.id();
//! let objects: Vec<_> = ds.objects_of(station).map(|o| o.id()).collect();
//! let table = columns::read(&ds, Some(station), &objects, &["name", "Region/Region/name"])?;
//! # Ok(()) }
//! ```

pub use cimhare_io as io;
pub use cimhare_meta as meta;
pub use cimhare_query as query;
pub use cimhare_shacl as shacl;
pub use cimhare_store as store;

#[doc(hidden)]
#[cfg(feature = "arrow")]
pub mod arrow;
pub mod binding;
pub mod columns;
pub mod names;
