// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Compact identifiers.
//!
//! Element ids are dense `u32` indexes **within one profile set**: an id from one set
//! means nothing in another. They are stable for the life of a registry, not across runs, so never
//! write them to a file without the [fingerprint](crate::ProfileSet::fingerprint) of the profile
//! set: the same fingerprint gives the same ids. Otherwise use IRIs.

macro_rules! id {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
        #[repr(transparent)]
        pub struct $name(pub(crate) u32);
        impl $name {
            /// Position in `0..count`, for use as an array index or across the C ABI.
            pub fn index(self) -> u32 { self.0 }
            /// The id at a position, for callers that only have the number. It is not checked here: the
            /// lookups of the profile set panic if it is out of range.
            pub fn from_index(index: u32) -> Self { Self(index) }
        }
    };
}
id!(
    /** A class, including compounds. Datatypes and enumerations are not classes here. */
    ClassId
);
id!(
    /** An attribute: a property with a literal or enum value. */
    AttrId
);
id!(
    /** An association: a pair of inverse ends. */
    AssocId
);
id!(
    /** One end of an association, as it appears as a property IRI. */
    EndId
);
id!(
    /** An enumeration. */
    EnumId
);
id!(
    /** A literal of an enumeration. */
    LiteralId
);
id!(
    /** A profile of one profile set. */
    ProfileId
);

impl EndId {
    /// The association this end belongs to.
    pub fn association(self) -> AssocId {
        AssocId(self.0 / 2)
    }
    /// The inverse end. `e.opposite().opposite() == e`.
    pub fn opposite(self) -> EndId {
        EndId(self.0 ^ 1)
    }
}

id!(
    /** A resource of a profile, such as its vocabulary or a set of constraints. */
    ResourceId
);

/// What a property IRI in a file refers to. This is the reader's main lookup result.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum PropertyId {
    /// A literal or enum property.
    Attribute(AttrId),
    /// A reference to another object.
    End(EndId),
}
