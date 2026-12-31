// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Runtime description of IEC CIM profiles, imported from their RDFS files.
//!
//! A [`ProfileSet`] is a group of profiles imported together, for example CGMES 3.0, or CGMES 3.0
//! plus the NC profiles. A dataset is bound to one profile set. A [`Registry`] holds the sets
//! loaded in a program.
//!
//! A set merges its profiles and separates two kinds of facts:
//!
//! - **Structure** is common to all profiles of the set: superclass, datatype, range, inverse.
//!   Read it from [`Class`], [`Attribute`] and [`End`].
//! - **Usage** belongs to one profile: multiplicity, and whether a class is concrete or only
//!   referenced. `IdentifiedObject.name` is `0..1` in one CGMES 3.0 profile and `1..1` in another.
//!   Read it from [`Profile`].
//!
//! Everything comes from the RDFS files. No CIM class or attribute name is hardcoded in this crate.
//!
//! Two profiles that use different namespaces define different classes, even when the local names
//! are the same, as with CGMES 3.0 and NC 2.5.0.
//!
//! ```no_run
//! use cimhare_meta::{Registry, Source};
//!
//! let mut registry = Registry::new();
//! let (cgmes, diagnostics) = registry.load("CGMES 3.0", &[Source::dir("profiles/cgmes-3.0/CGMES/RDFS")])?;
//! for d in &diagnostics {
//!     eprintln!("{d}");
//! }
//! let line = cgmes.class_by_iri("http://iec.ch/TC57/CIM100#ACLineSegment").ok_or("no such class")?;
//! for a in line.all_attributes() {
//!     println!("{} : {:?}", a.iri(), a.datatype());
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod build;
mod cache;
mod diagnostic;
mod html;
mod ids;
mod json;
mod model;
mod profile;
mod rdfs;
mod registry;

pub use diagnostic::{Diagnostic, DiagnosticKind, Error, SourceLocation};
pub use html::{is_block, plain_text};
pub use ids::{
    AssocId, AttrId, ClassId, EndId, EnumId, LiteralId, ProfileId, PropertyId, ResourceId,
};
pub use model::{
    Attribute, Class, Datatype, End, Enumeration, Literal, Multiplicity, Primitive, ProfileSet,
    Unit,
};
pub use profile::{ClassUsage, Profile, Resource, Role};
pub use registry::{Registry, Source, is_constraints};
