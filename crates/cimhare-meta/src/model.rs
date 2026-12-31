// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! A profile set and its structure: classes, attributes, associations and enumerations.
//!
//! [`Class`], [`Attribute`], [`End`], [`Enumeration`] and [`Literal`] are small `Copy` handles
//! that borrow the set.

use crate::build::id as to_id;
use crate::profile::{ProfileData, ResourceData};
use crate::rdfs::local_name;
use crate::{
    AttrId, ClassId, EndId, EnumId, LiteralId, Profile, ProfileId, PropertyId, Resource,
    ResourceId, SourceLocation,
};
use std::collections::HashMap;
use std::ops::Range;

/// Profiles imported together, merged into one structure. Immutable, and `Send + Sync`.
///
/// It knows only what its profiles mention, not the whole CIM.
#[derive(Debug, Default)]
pub struct ProfileSet {
    pub(crate) name: String,
    pub(crate) classes: Vec<ClassData>,
    pub(crate) attrs: Vec<AttrData>,
    pub(crate) ends: Vec<EndData>,
    pub(crate) enums: Vec<EnumData>,
    pub(crate) literals: Vec<LiteralData>,
    pub(crate) profiles: Vec<ProfileData>,
    pub(crate) resources: Vec<ResourceData>,
    pub(crate) class_index: HashMap<String, ClassId>,
    pub(crate) property_index: HashMap<String, PropertyId>,
    pub(crate) literal_index: HashMap<String, LiteralId>,
    /// (prefix, namespace)
    pub(crate) namespaces: Vec<(String, String)>,
    /// The namespace with the most elements.
    pub(crate) main_namespace: String,
}

#[derive(Debug, Default)]
pub(crate) struct Element {
    pub iri: String,
    pub documentation: Option<String>,
    pub source: SourceLocation,
    pub stereotypes: Vec<String>,
}
#[derive(Debug, Default)]
pub(crate) struct ClassData {
    pub element: Element,
    pub compound: bool,
    pub supers: Vec<ClassId>,
    pub subs: Vec<ClassId>,
    /// Nearest first.
    pub ancestors: Vec<ClassId>,
    /// Bit set of this class and its ancestors.
    pub is_a: Vec<u64>,
    pub attrs: Vec<AttrId>,
    pub ends: Vec<EndId>,
}
#[derive(Debug)]
pub(crate) struct UnitData {
    pub symbol: Option<String>,
    pub multiplier: Option<String>,
}
#[derive(Debug)]
pub(crate) struct AttrData {
    pub element: Element,
    pub domain: ClassId,
    pub datatype: Datatype,
    pub unit: Option<UnitData>,
    pub fixed: Option<String>,
    pub default: Option<String>,
}
#[derive(Debug)]
pub(crate) struct EndData {
    pub element: Element,
    pub from: ClassId,
    pub to: ClassId,
    pub exchanged: bool,
    pub aggregate: bool,
}
#[derive(Debug)]
pub(crate) struct EnumData {
    pub element: Element,
    pub literals: Range<usize>,
}
#[derive(Debug)]
pub(crate) struct LiteralData {
    pub element: Element,
    pub enumeration: EnumId,
}

impl ProfileSet {
    /// Builds the lookup tables once all elements are in place.
    pub(crate) fn index(&mut self) {
        let ids = 0..;
        self.class_index = self
            .classes
            .iter()
            .zip(ids.clone())
            .map(|(c, i)| (c.element.iri.clone(), ClassId(i)))
            .collect();
        self.literal_index = self
            .literals
            .iter()
            .zip(ids.clone())
            .map(|(c, i)| (c.element.iri.clone(), LiteralId(i)))
            .collect();
        let attrs = self
            .attrs
            .iter()
            .zip(ids.clone())
            .map(|(a, i)| (a.element.iri.clone(), PropertyId::Attribute(AttrId(i))));
        let ends = self
            .ends
            .iter()
            .zip(ids)
            .map(|(a, i)| (a.element.iri.clone(), PropertyId::End(EndId(i))));
        self.property_index = attrs.chain(ends).collect();
    }
    pub(crate) fn elements(&self) -> impl Iterator<Item = &Element> {
        let a = self
            .classes
            .iter()
            .map(|x| &x.element)
            .chain(self.attrs.iter().map(|x| &x.element));
        let b = self
            .ends
            .iter()
            .map(|x| &x.element)
            .chain(self.enums.iter().map(|x| &x.element));
        a.chain(b).chain(self.literals.iter().map(|x| &x.element))
    }

    /// Name given at load, for example `"CGMES 3.0"`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Looks up a class by full IRI.
    pub fn class_by_iri(&self, iri: &str) -> Option<Class<'_>> {
        self.class_index.get(iri).map(|i| self.class(*i))
    }
    /// Looks up an attribute or association end by full IRI. One hash lookup, no allocation.
    pub fn property_by_iri(&self, iri: &str) -> Option<PropertyId> {
        self.property_index.get(iri).copied()
    }
    /// Looks up an enum literal by full IRI.
    pub fn literal_by_iri(&self, iri: &str) -> Option<Literal<'_>> {
        self.literal_index.get(iri).map(|i| self.literal(*i))
    }
    /// All classes with this local name. More than one is possible, because namespaces differ.
    pub fn classes_by_name<'a>(&'a self, local_name: &'a str) -> impl Iterator<Item = Class<'a>> {
        self.classes().filter(move |c| c.local_name() == local_name)
    }

    /// The class with this id.
    ///
    /// # Panics
    /// This and the other lookups by id panic if the id is out of range for this set.
    /// Ids from callers that cannot be trusted (the C ABI) must be checked against the counts first.
    pub fn class(&self, id: ClassId) -> Class<'_> {
        assert!(
            (id.0 as usize) < self.classes.len(),
            "{id:?} is not from this profile set"
        );
        Class { set: self, id }
    }
    /// The attribute with this id.
    pub fn attribute(&self, id: AttrId) -> Attribute<'_> {
        assert!(
            (id.0 as usize) < self.attrs.len(),
            "{id:?} is not from this profile set"
        );
        Attribute { set: self, id }
    }
    /// The association end with this id.
    pub fn end(&self, id: EndId) -> End<'_> {
        assert!(
            (id.0 as usize) < self.ends.len(),
            "{id:?} is not from this profile set"
        );
        End { set: self, id }
    }
    /// The enumeration with this id.
    pub fn enumeration(&self, id: EnumId) -> Enumeration<'_> {
        assert!(
            (id.0 as usize) < self.enums.len(),
            "{id:?} is not from this profile set"
        );
        Enumeration { set: self, id }
    }
    /// The enum literal with this id.
    pub fn literal(&self, id: LiteralId) -> Literal<'_> {
        assert!(
            (id.0 as usize) < self.literals.len(),
            "{id:?} is not from this profile set"
        );
        Literal { set: self, id }
    }
    /// The resource with this id.
    pub fn resource(&self, id: ResourceId) -> Resource<'_> {
        assert!(
            (id.0 as usize) < self.resources.len(),
            "{id:?} is not from this profile set"
        );
        Resource { set: self, id }
    }
    /// Resources of all profiles, such as vocabularies and sets of constraints.
    pub fn resources(&self) -> impl ExactSizeIterator<Item = Resource<'_>> {
        (0..self.resources.len()).map(move |i| self.resource(ResourceId(to_id(i))))
    }
    /// The profile with this id.
    pub fn profile(&self, id: ProfileId) -> Profile<'_> {
        assert!(
            (id.0 as usize) < self.profiles.len(),
            "{id:?} is not from this profile set"
        );
        Profile { set: self, id }
    }

    /// All classes, in id order.
    pub fn classes(&self) -> impl ExactSizeIterator<Item = Class<'_>> {
        (0..self.classes.len()).map(|i| Class {
            set: self,
            id: ClassId(to_id(i)),
        })
    }
    /// All attributes, in id order.
    pub fn attributes(&self) -> impl ExactSizeIterator<Item = Attribute<'_>> {
        (0..self.attrs.len()).map(|i| Attribute {
            set: self,
            id: AttrId(to_id(i)),
        })
    }
    /// Both ends of every association, in id order.
    pub fn ends(&self) -> impl ExactSizeIterator<Item = End<'_>> {
        (0..self.ends.len()).map(|i| End {
            set: self,
            id: EndId(to_id(i)),
        })
    }
    /// All enumerations, in id order.
    pub fn enumerations(&self) -> impl ExactSizeIterator<Item = Enumeration<'_>> {
        (0..self.enums.len()).map(|i| Enumeration {
            set: self,
            id: EnumId(to_id(i)),
        })
    }
    /// All profiles, in id order.
    pub fn profiles(&self) -> impl ExactSizeIterator<Item = Profile<'_>> {
        (0..self.profiles.len()).map(|i| Profile {
            set: self,
            id: ProfileId(to_id(i)),
        })
    }

    /// The profile identified by a header URI (`md:Model.profile`). One profile can have several
    /// URIs: the CGMES 2.4.15 equipment profile has one each for core, operation and short circuit.
    pub fn profile_by_uri(&self, uri: &str) -> Option<Profile<'_>> {
        self.profiles().find(|p| p.uris().any(|u| u == uri))
    }
    /// Profiles with this keyword, for example `"SSH"`.
    pub fn profiles_by_keyword<'a>(
        &'a self,
        keyword: &'a str,
    ) -> impl Iterator<Item = Profile<'a>> {
        self.profiles()
            .filter(move |p| p.keyword() == Some(keyword))
    }
    /// The profiles that exchange a property, so the ones that can own its value.
    pub fn owners(&self, property: PropertyId) -> impl Iterator<Item = Profile<'_>> {
        let exchanged = match property {
            PropertyId::Attribute(_) => true,
            PropertyId::End(e) => self.end(e).is_exchanged(),
        };
        self.profiles()
            .filter(move |p| exchanged && p.multiplicity(property).is_some())
    }

    /// Prefix and namespace of every namespace used by the elements. The prefix comes from the source
    /// files and is empty if none declares one.
    pub fn namespaces(&self) -> impl Iterator<Item = (&str, &str)> {
        self.namespaces
            .iter()
            .map(|(p, n)| (p.as_str(), n.as_str()))
    }
    /// Writes the whole set as JSON, sorted by IRI so that two dumps can be diffed.
    pub fn write_json(&self, out: &mut dyn std::io::Write) -> std::io::Result<()> {
        crate::json::write(self, out)
    }
}

macro_rules! handle {
    ($(#[$m:meta])* $name:ident, $id:ty, $field:ident) => {
        $(#[$m])*
        #[derive(Clone, Copy)]
        pub struct $name<'m> { pub(crate) set: &'m ProfileSet, pub(crate) id: $id }
        impl std::fmt::Debug for $name<'_> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}({})", stringify!($name), self.iri())
            }
        }
        impl<'m> $name<'m> {
            /// Id within the set.
            pub fn id(self) -> $id { self.id }
            fn element(self) -> &'m Element { &self.set.$field[self.id.0 as usize].element }
            /// Full IRI.
            pub fn iri(self) -> &'m str { &self.element().iri }
            /// Part of the IRI after the namespace.
            pub fn local_name(self) -> &'m str { local_name(self.iri()) }
            /// `rdfs:comment`, if any. It is HTML: [`plain_text`](crate::plain_text) gives it without.
            pub fn documentation(self) -> Option<&'m str> { self.element().documentation.as_deref() }
            /// Where the element was first defined.
            pub fn source(self) -> &'m SourceLocation { &self.element().source }
            /// Stereotypes from any profile that this crate does not interpret, for example
            /// `European` or `deprecated`.
            pub fn stereotypes(self) -> impl Iterator<Item = &'m str> {
                self.element().stereotypes.iter().map(String::as_str)
            }
        }
    };
}
handle!(
    /** A class. */
    Class,
    ClassId,
    classes
);
handle!(
    /** An attribute. Its namespace can differ from its class's (extension attributes). */
    Attribute,
    AttrId,
    attrs
);
handle!(
    /** One end of an association. */
    End,
    EndId,
    ends
);
handle!(
    /** An enumeration. */
    Enumeration,
    EnumId,
    enums
);
handle!(
    /** A literal of an enumeration. */
    Literal,
    LiteralId,
    literals
);

impl<'m> Class<'m> {
    fn data(self) -> &'m ClassData {
        &self.set.classes[self.id.0 as usize]
    }
    /// Direct superclasses. CIM uses single inheritance, but RDFS allows more.
    pub fn superclasses(self) -> impl Iterator<Item = Class<'m>> {
        self.data().supers.iter().map(move |c| self.set.class(*c))
    }
    /// All superclasses, nearest first, without this class.
    pub fn ancestors(self) -> impl Iterator<Item = Class<'m>> {
        self.data()
            .ancestors
            .iter()
            .map(move |c| self.set.class(*c))
    }
    /// All subclasses at any depth, without this class.
    pub fn descendants(self) -> impl Iterator<Item = Class<'m>> {
        self.set
            .classes()
            .filter(move |c| c.id != self.id && c.is_a(self.id))
    }
    /// True if this class is `other` or one of its subclasses. Constant time.
    pub fn is_a(self, other: ClassId) -> bool {
        self.data()
            .is_a
            .get(other.0 as usize / 64)
            .is_some_and(|w| w >> (other.0 % 64) & 1 == 1)
    }
    /// Root class first, this class last.
    fn lineage(self) -> impl Iterator<Item = Class<'m>> {
        self.data()
            .ancestors
            .iter()
            .rev()
            .map(move |c| self.set.class(*c))
            .chain([self])
    }
    /// Attributes declared on this class.
    pub fn own_attributes(self) -> impl Iterator<Item = Attribute<'m>> {
        self.data()
            .attrs
            .iter()
            .map(move |a| self.set.attribute(*a))
    }
    /// Own and inherited attributes, from the root class down.
    pub fn all_attributes(self) -> impl Iterator<Item = Attribute<'m>> {
        self.lineage().flat_map(Class::own_attributes)
    }
    /// Association ends declared on this class: properties whose subject is this class.
    pub fn own_ends(self) -> impl Iterator<Item = End<'m>> {
        self.data().ends.iter().map(move |a| self.set.end(*a))
    }
    /// Own and inherited association ends, from the root class down.
    pub fn all_ends(self) -> impl Iterator<Item = End<'m>> {
        self.lineage().flat_map(Class::own_ends)
    }
    /// True for a compound: a structured value such as `StreetAddress`, without its own identity.
    pub fn is_compound(self) -> bool {
        self.data().compound
    }
}

impl<'m> Attribute<'m> {
    fn data(self) -> &'m AttrData {
        &self.set.attrs[self.id.0 as usize]
    }
    /// The class that declares the attribute. If the profile gives several (`schema:domainIncludes`),
    /// this is the first one in IRI order, and [`Class::own_attributes`] lists it on each of them.
    pub fn declaring_class(self) -> Class<'m> {
        self.set.class(self.data().domain)
    }
    /// Type of the value.
    pub fn datatype(self) -> Datatype {
        self.data().datatype
    }
    /// Unit and multiplier, when the type is a CIM datatype such as `Resistance`.
    pub fn unit(self) -> Option<Unit<'m>> {
        self.data().unit.as_ref().map(|u| Unit {
            symbol: u.symbol.as_deref(),
            multiplier: u.multiplier.as_deref(),
        })
    }
    /// Value fixed by the profile (`cims:isFixed`).
    pub fn fixed_value(self) -> Option<&'m str> {
        self.data().fixed.as_deref()
    }
    /// Default value (`cims:isDefault`).
    pub fn default_value(self) -> Option<&'m str> {
        self.data().default.as_deref()
    }
}

impl<'m> End<'m> {
    fn data(self) -> &'m EndData {
        &self.set.ends[self.id.0 as usize]
    }
    /// The class that carries this property (`rdfs:domain`).
    pub fn declaring_class(self) -> Class<'m> {
        self.set.class(self.data().from)
    }
    /// The class this property points to (`rdfs:range`).
    pub fn target_class(self) -> Class<'m> {
        self.set.class(self.data().to)
    }
    /// The inverse end.
    pub fn opposite(self) -> End<'m> {
        self.set.end(self.id.opposite())
    }
    /// True if files contain this end (`cims:AssociationUsed`). Normally exactly one end of a pair
    /// is exchanged; loading reports a diagnostic otherwise, and the first end in IRI order is
    /// then the stored one.
    pub fn is_exchanged(self) -> bool {
        self.data().exchanged
    }
    /// True if the profile marks the association as an aggregation (stereotype `ofAggregate`).
    /// Published profiles mark very few, so this is not a reliable list of what contains what.
    pub fn is_aggregate(self) -> bool {
        self.data().aggregate
    }
}

impl<'m> Enumeration<'m> {
    /// Literals in source order.
    pub fn literals(self) -> impl ExactSizeIterator<Item = Literal<'m>> {
        self.set.enums[self.id.0 as usize]
            .literals
            .clone()
            .map(move |i| Literal {
                set: self.set,
                id: LiteralId(to_id(i)),
            })
    }
}
impl<'m> Literal<'m> {
    /// The enumeration this literal belongs to.
    pub fn enumeration(self) -> Enumeration<'m> {
        self.set
            .enumeration(self.set.literals[self.id.0 as usize].enumeration)
    }
}

/// Type of an attribute value.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Datatype {
    /// A primitive, or a CIM datatype reduced to the primitive of its `value`.
    Primitive(Primitive),
    /// A literal of an enumeration.
    Enumeration(EnumId),
    /// A compound value, written inline.
    Compound(ClassId),
}

/// CIM primitive types.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Primitive {
    /// Text.
    String,
    /// Text with a language tag.
    LangString,
    /// Stored as `f64`; spelling is not preserved.
    Float,
    /// Stored as `f64`, like [`Primitive::Float`].
    Decimal,
    /// Stored as `i64`.
    Integer,
    /// `true` or `false`.
    Boolean,
    /// Date and time, kept as text.
    DateTime,
    /// Date, kept as text.
    Date,
    /// Time of day, kept as text.
    Time,
    /// Duration, kept as text.
    Duration,
    /// Day and month without year, kept as text.
    MonthDay,
    /// IRI, URI or URL, kept as text.
    Iri,
    /// A primitive this crate does not know. Kept as text, and reported at load.
    Other,
}

/// Unit of a CIM datatype, by literal local name, for example `ohm` and `k`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Unit<'m> {
    /// `UnitSymbol` literal, `None` if the profile fixes none.
    pub symbol: Option<&'m str>,
    /// `UnitMultiplier` literal, `None` if the profile fixes none.
    pub multiplier: Option<&'m str>,
}

/// Number of values allowed.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Multiplicity {
    /// Lower bound.
    pub min: u32,
    /// Upper bound, `None` if unbounded.
    pub max: Option<u32>,
}
impl Multiplicity {
    /// True if at least one value is required.
    pub fn is_mandatory(self) -> bool {
        self.min > 0
    }
    /// True if more than one value is allowed.
    pub fn is_many(self) -> bool {
        self.max != Some(1)
    }
}
