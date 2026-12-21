// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Profiles: which part of a profile set one kind of file exchanges, and how.

use std::collections::BTreeMap;

use crate::{
    Attribute, Class, ClassId, Multiplicity, ProfileId, ProfileSet, PropertyId, ResourceId,
};

/// One profile of a profile set, for example SSH in CGMES 3.0.
#[derive(Clone, Copy)]
pub struct Profile<'m> {
    pub(crate) set: &'m ProfileSet,
    pub(crate) id: ProfileId,
}

#[derive(Debug, Default)]
pub(crate) struct ProfileData {
    pub keyword: Option<String>,
    pub title: String,
    pub version: Option<String>,
    pub uris: Vec<String>,
    pub classes: BTreeMap<ClassId, ClassUsage>,
    pub multiplicity: BTreeMap<PropertyId, Multiplicity>,
    pub dependencies: Vec<ProfileId>,
    pub identifier: Option<String>,
    pub description: Option<String>,
    pub prior_version: Option<String>,
    pub fields: Vec<(String, String)>,
    pub resources: Vec<ResourceId>,
    /// Its vocabulary resources, if its RDFS is loaded: they give the classes.
    pub vocabularies: Vec<ResourceId>,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct ResourceData {
    pub iri: String,
    pub role: Option<String>,
    pub artifacts: Vec<String>,
    pub format: Option<String>,
    pub conforms_to: Vec<String>,
    pub label: Option<String>,
    pub description: Option<String>,
}

/// Namespace of the roles of the W3C Profiles Vocabulary.
pub(crate) const ROLES: &str = "http://www.w3.org/ns/dx/prof/role/";

/// What a resource is for in its profile: the roles of the W3C Profiles Vocabulary.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Role {
    /// The terms the profile uses: its RDFS.
    Vocabulary,
    /// Rules that data must follow, such as SHACL shapes.
    Constraints,
    /// What to run to check that data conforms.
    Validation,
    /// The document that specifies the profile.
    Specification,
    /// Advice on using the profile.
    Guidance,
    /// A schema of the data, in a language such as XML Schema.
    Schema,
    /// Example data.
    Example,
    /// A mapping to or from another vocabulary.
    Mapping,
    /// Another role, or none: see [`Resource::role_iri`].
    Other,
}
impl Role {
    pub(crate) fn of(iri: Option<&str>) -> Role {
        match iri.and_then(|i| i.strip_prefix(ROLES)) {
            Some("vocabulary") => Role::Vocabulary,
            Some("constraints") => Role::Constraints,
            Some("validation") => Role::Validation,
            Some("specification") => Role::Specification,
            Some("guidance") => Role::Guidance,
            Some("schema") => Role::Schema,
            Some("example") => Role::Example,
            Some("mapping") => Role::Mapping,
            _ => Role::Other,
        }
    }
}

/// A resource of profiles, as the W3C Profiles Vocabulary describes it (`prof:ResourceDescriptor`):
/// a vocabulary, a set of constraints, a specification. Several profiles can share one.
#[derive(Clone, Copy)]
pub struct Resource<'m> {
    pub(crate) set: &'m ProfileSet,
    pub(crate) id: ResourceId,
}
impl std::fmt::Debug for Resource<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Resource({})", self.iri())
    }
}
impl<'m> Resource<'m> {
    fn data(self) -> &'m ResourceData {
        &self.set.resources[self.id.0 as usize]
    }
    /// Id within the set.
    pub fn id(self) -> ResourceId {
        self.id
    }
    /// Its IRI, such as `https://ap-voc.cim4.eu/Contingency/2.3`.
    pub fn iri(self) -> &'m str {
        &self.data().iri
    }
    /// What it is for.
    pub fn role(self) -> Role {
        Role::of(self.role_iri())
    }
    /// The IRI of its role, also one this crate does not know; `None` if it has none.
    pub fn role_iri(self) -> Option<&'m str> {
        self.data().role.as_deref()
    }
    /// Where its files are, as written: URLs that this crate does not fetch.
    pub fn artifacts(self) -> impl Iterator<Item = &'m str> {
        self.data().artifacts.iter().map(String::as_str)
    }
    /// Media type, such as `https://www.iana.org/assignments/media-types/text/turtle`.
    pub fn format(self) -> Option<&'m str> {
        self.data().format.as_deref()
    }
    /// Standards it follows, such as `http://www.w3.org/ns/shacl`.
    pub fn conforms_to(self) -> impl Iterator<Item = &'m str> {
        self.data().conforms_to.iter().map(String::as_str)
    }
    /// Label.
    pub fn label(self) -> Option<&'m str> {
        self.data().label.as_deref()
    }
    /// Description.
    pub fn description(self) -> Option<&'m str> {
        self.data().description.as_deref()
    }
    /// The profiles that list it.
    pub fn profiles(self) -> impl Iterator<Item = Profile<'m>> {
        let id = self.id;
        self.set
            .profiles()
            .filter(move |p| p.data().resources.contains(&id))
    }
}

/// How a profile uses a class.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum ClassUsage {
    /// Files define objects of this class (`rdf:ID`).
    Concrete,
    /// Files add properties to objects defined in another profile (`rdf:about`, stereotype
    /// `Description`).
    Extended,
    /// Only a superclass or a reference target; never written as an object of this class.
    Abstract,
}

impl std::fmt::Debug for Profile<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Profile({})", self.title())
    }
}

impl<'m> Profile<'m> {
    fn data(self) -> &'m ProfileData {
        &self.set.profiles[self.id.0 as usize]
    }
    /// Id within the set.
    pub fn id(self) -> ProfileId {
        self.id
    }
    /// Short keyword, for example `SSH`. `None` if the files give none, as for the CGMES 2.4.15 header.
    pub fn keyword(self) -> Option<&'m str> {
        self.data().keyword.as_deref()
    }
    /// Human-readable title.
    pub fn title(self) -> &'m str {
        &self.data().title
    }
    /// URIs that identify the profile in model headers.
    pub fn uris(self) -> impl Iterator<Item = &'m str> {
        self.data().uris.iter().map(String::as_str)
    }
    /// Version of the profile itself, for example `3.0.0`.
    pub fn version(self) -> Option<&'m str> {
        self.data().version.as_deref()
    }
    /// The name that data declares (`dct:conformsTo`, `md:Model.profile`): with PROF, the profile's
    /// IRI; otherwise the first name that the RDFS gives. Empty if there is none.
    pub fn iri(self) -> &'m str {
        self.data().uris.first().map_or("", String::as_str)
    }
    /// Identifier, such as a UUID.
    pub fn identifier(self) -> Option<&'m str> {
        self.data().identifier.as_deref()
    }
    /// Description.
    pub fn description(self) -> Option<&'m str> {
        self.data().description.as_deref()
    }
    /// The IRI of the version it replaces.
    pub fn prior_version(self) -> Option<&'m str> {
        self.data().prior_version.as_deref()
    }
    /// Other statements of its description, such as publisher and license: (predicate IRI, value).
    pub fn fields(self) -> impl Iterator<Item = (&'m str, &'m str)> {
        self.data()
            .fields
            .iter()
            .map(|(p, v)| (p.as_str(), v.as_str()))
    }
    /// Its resources, in the order of its description.
    pub fn resources(self) -> impl Iterator<Item = Resource<'m>> {
        self.data()
            .resources
            .iter()
            .map(move |r| self.set.resource(*r))
    }
    /// Its resources with a role.
    pub fn resources_with(self, role: Role) -> impl Iterator<Item = Resource<'m>> {
        self.resources().filter(move |r| r.role() == role)
    }
    /// Its vocabularies, which give the classes: usually one, four for the EQ of CGMES 2.4.15.
    /// Empty for a profile described with PROF whose RDFS is not loaded.
    pub fn vocabularies(self) -> impl ExactSizeIterator<Item = Resource<'m>> {
        self.data()
            .vocabularies
            .iter()
            .map(|&r| self.set.resource(r))
    }
    /// Profiles of the set that define the classes this profile only extends or references.
    pub fn dependencies(self) -> impl Iterator<Item = Profile<'m>> {
        self.data()
            .dependencies
            .iter()
            .map(move |p| self.set.profile(*p))
    }

    /// How the profile uses a class, or `None` if it does not mention it.
    pub fn class_usage(self, class: ClassId) -> Option<ClassUsage> {
        self.data().classes.get(&class).copied()
    }
    /// Whether files of this profile define objects of exactly this class, and do not only add to them.
    ///
    /// Not the same as [`ClassUsage::Concrete`]: SSH has `Equipment` as a concrete class, but only adds
    /// to its subclasses, so it defines none.
    pub fn defines(self, class: ClassId) -> bool {
        let extended = |c: Class<'_>| self.class_usage(c.id()) == Some(ClassUsage::Extended);
        self.class_usage(class) == Some(ClassUsage::Concrete)
            && !self.set.class(class).descendants().any(extended)
    }
    /// Multiplicity of a property in this profile, or `None` if the profile does not include it.
    pub fn multiplicity(self, property: PropertyId) -> Option<Multiplicity> {
        self.data().multiplicity.get(&property).copied()
    }
    /// Classes the profile mentions, with their usage.
    pub fn classes(self) -> impl Iterator<Item = (Class<'m>, ClassUsage)> {
        self.data()
            .classes
            .iter()
            .map(move |(c, u)| (self.set.class(*c), *u))
    }
    /// Own and inherited attributes of a class that this profile includes.
    pub fn attributes_of(
        self,
        class: ClassId,
    ) -> impl Iterator<Item = (Attribute<'m>, Multiplicity)> {
        self.set
            .class(class)
            .all_attributes()
            .filter_map(move |a| Some((a, self.multiplicity(PropertyId::Attribute(a.id()))?)))
    }
    /// Concrete classes of this profile that are `class` or a subclass of it.
    pub fn concrete_subclasses(self, class: ClassId) -> impl Iterator<Item = Class<'m>> {
        self.classes()
            .filter(move |(c, u)| *u == ClassUsage::Concrete && c.is_a(class))
            .map(|(c, _)| c)
    }
}
