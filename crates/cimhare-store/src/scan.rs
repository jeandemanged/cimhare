// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Access by property, for code that walks the whole dataset such as queries.

use crate::core::{Cell, Tab};
use crate::{Compound, Dataset, Fragment, Instance, InstanceId, ObjectId, Value};
use cimhare_meta::{AttrId, Class, EndId, PropertyId};
use std::fmt;

/// All fragments with exactly one class in one instance, also if the profile set does not have the
/// class. A [`Table`](crate::Table) is for known classes only, and gives columns.
#[derive(Clone, Copy)]
pub struct Group<'d> {
    ds: &'d Dataset,
    table: u32,
}

impl fmt::Debug for Group<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (class, of) = (self.class_iri(), self.instance());
        write!(f, "Group({class} in {of:?}, {} fragments)", self.len())
    }
}

impl<'d> Group<'d> {
    fn tab(self) -> &'d Tab {
        &self.ds.core.tables[self.table as usize]
    }
    /// The instance.
    pub fn instance(self) -> Instance<'d> {
        let id = InstanceId(self.tab().instance);
        Instance { ds: self.ds, id }
    }
    /// The class, `None` if the profile set does not have it.
    pub fn class(self) -> Option<Class<'d>> {
        self.tab().class.map(|c| self.ds.profiles.class(c))
    }
    /// IRI of the class as written; empty if the file gives none.
    pub fn class_iri(self) -> &'d str {
        match self.class() {
            Some(c) => c.iri(),
            None => self.ds.core.strings.get(self.tab().class_iri),
        }
    }
    /// Number of fragments, at least one.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(self) -> usize {
        self.tab().rows as usize
    }
    /// The fragments.
    pub fn fragments(self) -> impl Iterator<Item = Fragment<'d>> + 'd {
        let Group { ds, table } = self;
        (0..self.tab().rows).map(move |row| Fragment { ds, table, row })
    }
    /// Properties that at least one fragment has.
    pub fn properties(self) -> impl Iterator<Item = PropertyId> + 'd {
        let used = self.tab().cols.iter().filter(|c| !c.is_empty());
        used.map(|c| c.property)
    }
    /// Whether a fragment has properties that the profile set does not declare.
    pub fn has_undeclared(self) -> bool {
        !self.tab().undeclared.is_empty()
    }
}

impl Dataset {
    /// Every fragment of the dataset, by instance and class.
    pub fn groups(&self) -> impl Iterator<Item = Group<'_>> {
        let used = (0..).zip(&self.core.tables).filter(|(_, t)| t.rows > 0);
        used.map(|(table, _)| Group { ds: self, table })
    }
    /// Whether a compound value has properties that the profile set does not declare.
    pub fn has_undeclared_in_compounds(&self) -> bool {
        self.core.compounds.iter().any(|t| !t.undeclared.is_empty())
    }
}

impl<'d> Fragment<'d> {
    /// Where the store has it: two fragments are the same if this is. Changes with any edit.
    pub fn position(self) -> (u32, u32) {
        (self.table, self.row)
    }
    /// The values of one attribute in this instance.
    pub fn values_of(self, attribute: AttrId) -> impl Iterator<Item = Value<'d>> + 'd {
        let ds = self.ds;
        self.cells(PropertyId::Attribute(attribute))
            .map(move |c| ds.value(c))
    }
    /// The references of one end written in this instance.
    pub fn references_of(self, end: EndId) -> impl Iterator<Item = ObjectId> + 'd {
        self.cells(PropertyId::End(end)).filter_map(|c| match c {
            Cell::Object(o) => Some(o),
            _ => None,
        })
    }
}

impl Compound<'_> {
    /// Where the store has it: two compounds are the same one if this is. Changes with any edit.
    pub fn position(self) -> (u32, u32) {
        (self.table, self.row)
    }
}
