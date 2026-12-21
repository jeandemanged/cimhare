// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Generates typed classes for a profile set, one package per language (see "Typed classes" in `docs/user-guide.md`).
//!
//! [`Model`] gathers what every language needs, with names already free of collisions in each
//! language; [`python`] writes the Python package and [`java`] the Java code.

pub mod java;
mod model;
mod names;
pub mod python;

pub use model::{Attr, AttrKind, Class, End, Enum, Model};
pub use names::Lang;

/// Why nothing was generated.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Two names would be the same in one scope, even after the rules for collisions.
    #[error("{0}")]
    Collision(String),
    /// The output cannot be written.
    #[error("{path}: {source}")]
    Io {
        /// The path.
        path: String,
        /// The cause.
        source: std::io::Error,
    },
}
