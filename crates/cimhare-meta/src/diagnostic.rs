// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Errors, and warnings about repaired input.

use std::fmt;

/// Position in a source file.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct SourceLocation {
    /// File path, or the name given to [`Source::Bytes`](crate::Source::Bytes).
    pub source: String,
    /// Line, starting at 1.
    pub line: u32,
}

/// A repair or oddity that did not prevent loading.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Diagnostic {
    /// What was found.
    pub kind: DiagnosticKind,
    /// IRI of the element concerned.
    pub iri: String,
    /// Explanation, including the repair made.
    pub message: String,
    /// Where it was found.
    pub location: SourceLocation,
}
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {} ({})",
            self.location.source, self.location.line, self.message, self.iri
        )
    }
}

/// Kinds of [`Diagnostic`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum DiagnosticKind {
    /// A domain, range or superclass that no file defines. An empty class is created.
    UndefinedClass,
    /// A property without a domain. The class is taken from the property name, or the property is
    /// ignored if that gives none.
    MissingDomain,
    /// An association end whose inverse is missing, or does not name it back. The ends are paired if
    /// one names the other, otherwise the inverse is created.
    MissingInverse,
    /// Both ends of an association are marked as exchanged, or neither is.
    AmbiguousExchangedEnd,
    /// Files disagree on something that is not structural, such as a fixed value.
    ConflictingDetail,
    /// A primitive type this crate does not know, handled as text.
    UnknownPrimitive,
}

/// Errors that stop a load.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A source could not be read.
    #[error("cannot read {path}")]
    Io {
        /// Path of the source.
        path: String,
        /// Underlying error.
        #[source]
        source: std::io::Error,
    },
    /// A source is not valid RDF/XML.
    #[error("{}:{}: {message}", location.source, location.line)]
    Syntax {
        /// Where parsing failed.
        location: SourceLocation,
        /// Parser message.
        message: String,
    },
    /// No `.rdf` file in the sources.
    #[error("no RDFS file in {0}")]
    NoFiles(String),
    /// Two profiles of one set disagree on structure.
    #[error("{iri}: {message} ({}:{} and {}:{})", first.source, first.line, second.source, second.line)]
    Conflict {
        /// Element concerned.
        iri: String,
        /// First definition.
        first: SourceLocation,
        /// Contradicting definition.
        second: SourceLocation,
        /// What differs.
        message: String,
    },
    /// The name is already used in this registry.
    #[error("profile set {0:?} is already loaded")]
    DuplicateName(String),
}
