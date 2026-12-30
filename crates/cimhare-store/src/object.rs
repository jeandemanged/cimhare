// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
use crate::core::{Cell, Tab, of_row};
use crate::value::same_values;
use crate::{Dataset, Entry, Instance, InstanceId, ObjectId, Spelling, Statement, Value};
use cimhare_meta::{AttrId, Class, EndId, PropertyId};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// An object, merged over all instances. Cheap to copy.
#[derive(Clone, Copy)]
pub struct Object<'d> {
    pub(crate) ds: &'d Dataset,
    pub(crate) id: ObjectId,
}

impl fmt::Debug for Object<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Object({}, {})", self.id.0, self.iri())
    }
}

impl<'d> Object<'d> {
    /// References in the direction they are written, in load order, possibly repeated.
    fn written(self, end: EndId) -> impl Iterator<Item = ObjectId> + 'd {
        self.fragments()
            .flat_map(move |f| f.cells(PropertyId::End(end)))
            .filter_map(|c| match c {
                Cell::Object(o) => Some(o),
                _ => None,
            })
    }
    /// Objects that write the other end of the association towards this one.
    fn written_by_others(self, end: EndId) -> &'d [(EndId, ObjectId)] {
        let all = self.ds.referrers_of(self.id);
        let end = end.opposite();
        let start = all.partition_point(|r| r.0 < end);
        &all[start..start + all[start..].partition_point(|r| r.0 == end)]
    }
    pub(crate) fn conflicts(self) -> Vec<Conflict<'d>> {
        let mut found = vec![];
        if self.ds.fragments_of(self.id).len() < 2 {
            return found;
        }
        let mut by_property: BTreeMap<PropertyId, BTreeMap<InstanceId, Vec<Cell>>> =
            BTreeMap::new();
        for f in self.fragments() {
            for c in &f.tab().cols {
                let cells: Vec<_> = c.cells(f.row).collect();
                if !cells.is_empty() {
                    let i = InstanceId(f.tab().instance);
                    by_property
                        .entry(c.property)
                        .or_default()
                        .entry(i)
                        .or_default()
                        .extend(cells);
                }
            }
        }
        for (property, values) in by_property {
            let agree = |a: &Vec<Cell>, b: &Vec<Cell>| match property {
                PropertyId::Attribute(p) => {
                    let v = |c: &Vec<Cell>| c.iter().map(|c| (p, self.ds.value(*c))).collect();
                    same_values(v(a), v(b))
                }
                PropertyId::End(_) => {
                    let v = |c: &Vec<Cell>| -> BTreeSet<ObjectId> {
                        c.iter()
                            .filter_map(|c| {
                                if let Cell::Object(o) = c {
                                    Some(*o)
                                } else {
                                    None
                                }
                            })
                            .collect()
                    };
                    v(a) == v(b)
                }
            };
            let all: Vec<_> = values.values().collect();
            if all.windows(2).all(|w| agree(w[0], w[1])) {
                continue;
            }
            // several targets from several instances are normal, unless only one is allowed
            let single = || {
                self.ds
                    .profiles
                    .profiles()
                    .filter_map(|p| p.multiplicity(property))
                    .all(|m| m.max == Some(1))
            };
            if matches!(property, PropertyId::Attribute(_)) || single() {
                found.push(Conflict {
                    object: self,
                    property,
                    instances: values.into_keys().collect(),
                });
            }
        }
        found
    }

    /// Id in the dataset.
    pub fn id(self) -> ObjectId {
        self.id
    }
    /// Normalized IRI: `urn:uuid:…` for UUIDs, otherwise the identifier as written, without `#`.
    pub fn iri(self) -> String {
        self.ds.core.ids.iri(self.id)
    }
    /// The CIM mRID: the `IdentifiedObject.mRID` value if a file gives one, otherwise the identifier
    /// without `urn:uuid:` and a leading `_`. CGMES 2.4.15 files usually carry the mRID only in
    /// `rdf:ID`, as `_` and the mRID.
    pub fn mrid(self) -> String {
        let attribute = self.class().and_then(|c| {
            c.all_attributes()
                .find(|a| a.local_name() == "IdentifiedObject.mRID")
        });
        let given = attribute.and_then(|a| match self.get(a.id()) {
            Some(crate::Value::Text(t)) => Some(t.to_owned()),
            Some(crate::Value::LangText { text, .. }) => Some(text.to_owned()),
            _ => None,
        });
        given.unwrap_or_else(|| {
            let iri = self.iri();
            let bare = iri.strip_prefix("urn:uuid:").unwrap_or(&iri);
            bare.strip_prefix('_').unwrap_or(bare).to_owned()
        })
    }
    /// The class. If instances give different classes, the most specific one.
    ///
    /// `None` if the object is unresolved or the profile set does not have its class. In that case
    /// [`Fragment::class_iri`] has the name.
    pub fn class(self) -> Option<Class<'d>> {
        let mut classes = self.fragments().filter_map(Fragment::class);
        let first = classes.next()?;
        Some(classes.fold(first, |best, c| if c.is_a(best.id()) { c } else { best }))
    }
    /// Whether an instance defines the object, as opposed to only adding to it: SSH adds to equipment
    /// that EQ defines. An instance defines it if it writes `rdf:ID`, or if one of its profiles defines
    /// the class.
    pub fn is_defined(self) -> bool {
        self.fragments().any(Fragment::defines)
    }
    /// Whether any instance describes the object, as opposed to only referring to it.
    pub fn is_resolved(self) -> bool {
        !self.ds.fragments_of(self.id).is_empty()
    }

    /// Value of an attribute.
    ///
    /// If several instances have a value, the first in load order wins.
    /// [`Dataset::conflicts`](crate::Dataset::conflicts) finds those that disagree.
    pub fn get(self, attribute: AttrId) -> Option<Value<'d>> {
        self.get_all(attribute).next().map(|v| v.1)
    }
    /// All values of an attribute with the instance of each.
    pub fn get_all(self, attribute: AttrId) -> impl Iterator<Item = (InstanceId, Value<'d>)> {
        self.fragments().flat_map(move |f| {
            f.cells(PropertyId::Attribute(attribute))
                .map(move |c| (InstanceId(f.tab().instance), self.ds.value(c)))
        })
    }

    /// Objects at the other side of an association, each once. Works for both ends, exchanged or
    /// not, and includes unresolved objects. The order is not significant.
    pub fn targets(self, end: EndId) -> impl Iterator<Item = Object<'d>> {
        let mut written: Vec<_> = self.written(end).collect();
        written.sort_unstable();
        written.dedup();
        let others = self.written_by_others(end).iter().map(|r| r.1);
        let others: Vec<_> = others
            .filter(|o| written.binary_search(o).is_err())
            .collect();
        written
            .into_iter()
            .chain(others)
            .map(move |id| Object { ds: self.ds, id })
    }
    /// All targets of an association with the instance that says each. A file that says one twice gives it twice.
    /// First those that this object refers to, in load order, then those that refer to it.
    pub fn targets_all(self, end: EndId) -> impl Iterator<Item = (InstanceId, Object<'d>)> {
        let ds = self.ds;
        let own = self.fragments().flat_map(move |f| {
            let targets = ds.references((f.table, f.row), end);
            targets.map(move |id| (f.instance().id(), Object { ds, id }))
        });
        let others = self.written_by_others(end).iter();
        let others = others.flat_map(move |(end, id)| {
            let from = Object { ds, id: *id };
            from.fragments().flat_map(move |f| {
                let own = ds.references((f.table, f.row), *end);
                own.filter(move |o| *o == self.id)
                    .map(move |_| (f.instance().id(), from))
            })
        });
        own.chain(others)
    }
    /// The target of an end that allows one. If instances disagree, the first in load order.
    pub fn target(self, end: EndId) -> Option<Object<'d>> {
        let other = || self.written_by_others(end).first().map(|r| r.1);
        self.written(end)
            .next()
            .or_else(other)
            .map(|id| Object { ds: self.ds, id })
    }
    /// Every object that refers to this one, with the exchanged end it uses.
    pub fn referrers(self) -> impl Iterator<Item = (EndId, Object<'d>)> {
        self.ds.referrers_of(self.id).iter().map(move |r| {
            (
                r.0,
                Object {
                    ds: self.ds,
                    id: r.1,
                },
            )
        })
    }

    /// What each instance says about the object, in load order.
    pub fn fragments(self) -> impl Iterator<Item = Fragment<'d>> {
        self.ds.fragments_of(self.id).iter().map(move |f| Fragment {
            ds: self.ds,
            table: f.0,
            row: f.1,
        })
    }
}

/// What one instance says about one object.
#[derive(Clone, Copy)]
pub struct Fragment<'d> {
    pub(crate) ds: &'d Dataset,
    pub(crate) table: u32,
    pub(crate) row: u32,
}

impl fmt::Debug for Fragment<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fragment({:?} in {:?})", self.object(), self.instance())
    }
}

impl<'d> Fragment<'d> {
    pub(crate) fn tab(self) -> &'d Tab {
        &self.ds.core.tables[self.table as usize]
    }
    pub(crate) fn cells(self, property: PropertyId) -> impl Iterator<Item = Cell> + 'd {
        self.tab()
            .col(property)
            .into_iter()
            .flat_map(move |c| c.cells(self.row))
    }
    /// The object.
    pub fn object(self) -> Object<'d> {
        Object {
            ds: self.ds,
            id: self.tab().objects[self.row as usize],
        }
    }
    /// The instance.
    pub fn instance(self) -> Instance<'d> {
        Instance {
            ds: self.ds,
            id: InstanceId(self.tab().instance),
        }
    }
    /// Class written in this instance, `None` if the profile set does not have it.
    pub fn class(self) -> Option<Class<'d>> {
        self.tab().class.map(|c| self.ds.profiles.class(c))
    }
    /// IRI of the class as written.
    pub fn class_iri(self) -> &'d str {
        match self.class() {
            Some(c) => c.iri(),
            None => self.ds.core.strings.get(self.tab().class_iri),
        }
    }
    /// Whether the instance defines the object: see [`Object::is_defined`].
    pub fn defines(self) -> bool {
        let class = self.class().map(|c| c.id());
        let by_profile = |c| self.instance().profiles().any(|p| p.defines(c));
        self.spelling() == Spelling::Id || class.is_some_and(by_profile)
    }
    /// How the file wrote the identifier.
    pub fn spelling(self) -> Spelling {
        self.tab().spelling[self.row as usize]
    }
    /// Attribute values in this instance. An attribute with several values comes several times.
    pub fn attributes(self) -> impl Iterator<Item = (AttrId, Value<'d>)> {
        self.tab()
            .attributes(self.row)
            .map(move |(a, c)| (a, self.ds.value(c)))
    }
    /// References written in this instance. Normally exchanged ends only; a file that writes the
    /// other end is kept as it is.
    pub fn references(self) -> impl Iterator<Item = (EndId, ObjectId)> + 'd {
        self.tab().cols.iter().flat_map(move |c| {
            c.cells(self.row)
                .filter_map(move |x| match (c.property, x) {
                    (PropertyId::End(e), Cell::Object(o)) => Some((e, o)),
                    _ => None,
                })
        })
    }
    /// Properties that the profile set does not declare.
    pub fn undeclared(self) -> impl Iterator<Item = Statement<'d>> {
        of_row(&self.tab().undeclared, self.row)
            .iter()
            .map(move |(_, s)| self.ds.statement(s))
    }
    /// Everything the instance says about the object except its class, for writers.
    pub fn entries(self) -> impl Iterator<Item = Entry<'d>> {
        self.ds.entries(self.tab(), self.row)
    }
}

/// Instances that disagree on one property of one object.
#[derive(Clone, Debug)]
pub struct Conflict<'d> {
    /// The object.
    pub object: Object<'d>,
    /// An attribute, or an end that allows only one target in every profile.
    pub property: PropertyId,
    /// The instances that have a value, in load order. The first one wins.
    pub instances: Vec<InstanceId>,
}
