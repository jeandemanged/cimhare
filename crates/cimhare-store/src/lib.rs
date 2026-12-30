// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Columnar in-memory store for IEC CIM models.
//!
//! A [`Dataset`] holds the objects of one or more instance files, and is bound to one
//! [`ProfileSet`](cimhare_meta::ProfileSet).
//!
//! An object is usually spread over several files: its name is in EQ, its set point in SSH, its
//! result in SV. What one file says about one object is a [`Fragment`]. There are two ways to read:
//!
//! - **By object:** [`Object`] merges the fragments and follows associations in both directions.
//! - **In bulk:** a [`Table`] has all fragments of one class in one instance, and gives each
//!   attribute as a [`Column`], without copying.
//!
//! Nothing that was read is dropped. Properties that the profile set does not declare are kept as
//! [`Statement`]s, and text that is not valid for its datatype as [`Value::Invalid`].
//!
//! ```no_run
//! # fn f(ds: &cimhare_store::Dataset) -> Option<()> {
//! let profiles = ds.profile_set();
//! let line = ds.object("urn:uuid:17086487-56ba-4979-b8de-064025a6b4da")?;
//! for end in line.class()?.all_ends() {
//!     for other in line.targets(end.id()) {
//!         println!("{} -> {}", end.iri(), other.iri());
//!     }
//! }
//! # Some(()) }
//! ```

#[cfg(feature = "arrow")]
mod binary;
mod binary_error;
mod change;
mod column;
mod core;
mod dataset;
mod difference;
mod edit;
mod identity;
mod journal;
mod load;
mod object;
mod patch;
mod scan;
mod value;

pub use binary_error::{BINARY_VERSION, BinaryError};
pub use column::{Column, ColumnData, Strings, Table};
pub use dataset::{Dataset, Described, Instance, InstanceId, InstanceInfo, ObjectId};
pub use difference::{Difference, Part, Start, Unsayable};
pub use edit::{DeleteMode, Deletion, EditError, Link, Transaction, new_uuid};
pub use journal::{
    Checkpoint, Commit, CommitKind, Existence, Journal, Op, Step, Values, existence,
};
pub use load::{InstanceBuilder, Loader, Problem, ProblemKind, RowId, Spelling};
pub use object::{Conflict, Fragment, Object};
pub use patch::{Misfit, MisfitKind};
pub use scan::Group;
pub use value::{Compound, Entry, Statement, StatementValue, Value};
