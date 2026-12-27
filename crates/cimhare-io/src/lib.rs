// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Reads and writes IEC CIM model files, alone or in zip files.
//!
//! The API is the same for all file formats; see [`Format`] for those available. A reader for another
//! format can also live outside this crate, on top of [`cimhare_store::InstanceBuilder`].
//!
//! ```no_run
//! use cimhare_io::{read, write_dir, Input, ReadOptions, WriteOptions};
//! # fn f(registry: &cimhare_meta::Registry) -> Result<(), Box<dyn std::error::Error>> {
//! // the profile set is found from the headers
//! let loaded = read(registry, &[Input::path("grid.zip"), Input::path("boundary/")], &ReadOptions::default())?;
//! for w in &loaded.warnings {
//!     eprintln!("{w}");
//! }
//! let mut dataset = loaded.dataset;
//! write_dir(&mut dataset, "out/", &WriteOptions::default())?;
//! # Ok(()) }
//! ```

mod cimxml;
mod difference;
mod export;
mod fill;
mod format;
mod header;
mod input;
mod read;
mod ttl;
mod ttl_write;
mod write;
mod xml_write;

pub use cimhare_store::{Misfit, MisfitKind};
pub use difference::{Applied, DifferenceConflict, DifferenceOptions, OnConflict, apply};
pub use export::{Base, write_differences};
pub use format::Format;
pub use header::{Header, HeaderField, NewModel, add_model, peek, set_header_field};
pub use input::turtle_files;
pub use read::{
    Input, Loaded, Mode, ReadError, ReadOptions, Warning, WarningKind, read, read_more,
};
pub use write::{
    Check, Headers, Missing, Style, WriteError, WriteOptions, WriteReport, Written, create, plan,
    write_dir, write_file, write_instance, write_zip,
};
