// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Profile sets, their description, and constants for their names.

use crate::errors;
use crate::shared::{Member, Meta, Shared};
use cimhare::binding;
use cimhare::meta::{
    self, ClassId, Datatype, EnumId, LiteralId, Primitive, ProfileId, PropertyId, ResourceId,
};
use cimhare::names::{self, NameError};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyString, PyTuple};
use std::path::PathBuf;

/// Imports RDFS files, or all .rdf files of directories, as one profile set.
#[pyfunction]
#[pyo3(signature = (*sources, name=None, cache=true))]
pub(crate) fn load_profiles(
    py: Python<'_>,
    sources: Vec<PathBuf>,
    name: Option<String>,
    cache: bool,
) -> PyResult<ProfileSet> {
    if sources.is_empty() {
        return Err(PyValueError::new_err("no RDFS files given"));
    }
    let (set, diagnostics) = py
        .detach(|| binding::load_profiles(name.as_deref(), &sources, cache))
        .map_err(errors::profiles)?;
    Ok(ProfileSet {
        meta: Shared::new(Meta::new(set)),
        diagnostics: diagnostics.iter().map(ToString::to_string).collect(),
    })
}

/// Profiles imported together. Immutable.
#[pyclass(frozen, module = "cimhare")]
pub(crate) struct ProfileSet {
    pub meta: Shared<Meta>,
    diagnostics: Vec<String>,
}
#[pymethods]
impl ProfileSet {
    /// Label for messages.
    #[getter]
    fn name(&self) -> &str {
        self.meta.set.name()
    }
    /// Quirks of the RDFS files that were repaired.
    #[getter]
    fn diagnostics(&self) -> Vec<String> {
        self.diagnostics.clone()
    }
    /// The profiles of the set.
    #[getter]
    fn profiles(&self) -> Vec<Profile> {
        let all = self.meta.set.profiles();
        all.map(|p| Profile::new(&self.meta, p.id())).collect()
    }
    /// Constants for all classes and their properties.
    #[getter]
    fn classes(&self) -> Classes {
        Classes {
            meta: self.meta.clone(),
        }
    }
    /// Describes a class and its properties, given by local name, IRI or constant.
    fn class_info(&self, name: &Bound<'_, PyAny>) -> PyResult<ClassInfo> {
        Ok(ClassInfo::new(&self.meta, class_id(&self.meta, name)?))
    }
    /// All classes, described.
    #[getter]
    fn class_infos(&self) -> Vec<ClassInfo> {
        let all = self.meta.set.classes();
        all.map(|c| ClassInfo::new(&self.meta, c.id())).collect()
    }
    /// A profile by URI, or by keyword (`EQ`) if one profile has it.
    fn profile(&self, name: &str) -> PyResult<Profile> {
        let p = names::profile(&self.meta.set, name).map_err(errors::key)?;
        Ok(Profile::new(&self.meta, p.id()))
    }
    /// All enumerations.
    #[getter]
    fn enumerations(&self) -> Vec<EnumInfo> {
        let all = self.meta.set.enumerations();
        all.map(|e| EnumInfo::new(&self.meta, e.id())).collect()
    }
    /// An enumeration by local name or IRI.
    fn enumeration(&self, name: &str) -> PyResult<EnumInfo> {
        let e = names::enumeration(&self.meta.set, name).map_err(errors::key)?;
        Ok(EnumInfo::new(&self.meta, e.id()))
    }
    fn __repr__(&self) -> String {
        format!("<ProfileSet {}>", self.name())
    }
}

// --- constants

/// Constants for the classes of a profile set, by local name.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Classes {
    meta: Shared<Meta>,
}
impl Classes {
    fn find(&self, name: &str) -> Result<ClassRef, NameError> {
        Ok(self.class(self.meta.find_class(name)?))
    }
    fn class(&self, id: ClassId) -> ClassRef {
        ClassRef {
            meta: self.meta.clone(),
            id,
        }
    }
}
#[pymethods]
impl Classes {
    fn __getattr__(&self, name: &str) -> PyResult<ClassRef> {
        self.find(name).map_err(errors::attribute)
    }
    fn __getitem__(&self, name: &str) -> PyResult<ClassRef> {
        self.find(name).map_err(errors::key)
    }
    fn __contains__(&self, name: &Bound<'_, PyAny>) -> bool {
        if let Ok(c) = name.cast::<ClassRef>() {
            return c.get().meta == self.meta;
        }
        name.extract::<&str>().is_ok_and(|n| self.find(n).is_ok())
    }
    fn __iter__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let all: Vec<_> = self
            .meta
            .set
            .classes()
            .map(|c| self.class(c.id()))
            .collect();
        PyTuple::new(py, all)?.as_any().call_method0("__iter__")
    }
    fn __len__(&self) -> usize {
        self.meta.set.classes().len()
    }
    fn __dir__(&self) -> Vec<String> {
        let names = self.meta.set.classes().map(|c| c.local_name().to_owned());
        names.collect()
    }
    fn __repr__(&self) -> String {
        format!("<{} classes of {}>", self.__len__(), self.meta.set.name())
    }
}

/// A class as a constant. Its attributes are the properties of the class.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct ClassRef {
    meta: Shared<Meta>,
    id: ClassId,
}
impl ClassRef {
    fn find(&self, name: &str) -> Result<PropertyRef, NameError> {
        let p = match self.meta.member(self.id, name)? {
            Member::Attribute(a) => PropertyId::Attribute(a),
            Member::One(e) | Member::Many(e, _) => PropertyId::End(e),
        };
        let iri = names::iri(&self.meta.set, p);
        Ok(PropertyRef {
            meta: self.meta.clone(),
            text: names::local(iri).into(),
            query: iri.into(),
            is_path: false,
        })
    }
}
#[pymethods]
impl ClassRef {
    fn __getattr__(&self, name: &str) -> PyResult<PropertyRef> {
        self.find(name).map_err(errors::attribute)
    }
    fn __getitem__(&self, name: &str) -> PyResult<PropertyRef> {
        self.find(name).map_err(errors::key)
    }
    fn __dir__(&self) -> Vec<String> {
        self.meta.short_names(self.id)
    }
    fn __str__(&self) -> &str {
        self.meta.class(self.id).local_name()
    }
    fn __repr__(&self) -> String {
        format!("<class {}>", self.__str__())
    }
}

/// A property, or a path of several, as a constant.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash, Clone)]
pub(crate) struct PropertyRef {
    meta: Shared<Meta>,
    /// Qualified names.
    text: String,
    /// The same with IRIs.
    query: String,
    is_path: bool,
}
#[pymethods]
impl PropertyRef {
    fn __truediv__(&self, other: &Bound<'_, PyAny>) -> PyResult<PropertyRef> {
        let other = Property::new(other)?;
        Ok(PropertyRef {
            meta: self.meta.clone(),
            text: format!("{}/{}", self.text, other.text),
            query: format!("{}/{}", self.query, other.query),
            is_path: true,
        })
    }
    /// `"Region" / C.SubGeographicalRegion.name`: a path that starts with a name.
    fn __rtruediv__(&self, other: &Bound<'_, PyAny>) -> PyResult<PropertyRef> {
        let other = Property::new(other)?;
        Ok(PropertyRef {
            meta: self.meta.clone(),
            text: format!("{}/{}", other.text, self.text),
            query: format!("{}/{}", other.query, self.query),
            is_path: true,
        })
    }
    fn __str__(&self) -> &str {
        &self.text
    }
    fn __repr__(&self) -> String {
        format!("<property {}>", self.text)
    }
}

/// Finds a class given as text or constant.
pub(crate) fn class_id(meta: &Shared<Meta>, name: &Bound<'_, PyAny>) -> PyResult<ClassId> {
    let found = match name.cast::<ClassRef>() {
        Ok(c) => {
            let c = c.get();
            if c.meta == *meta {
                return Ok(c.id);
            }
            // a constant of another profile set
            meta.find_class(c.meta.class(c.id).iri())
        }
        _ => match name.cast::<PyString>() {
            Ok(s) => meta.find_class(s.to_str()?),
            _ => {
                return Err(wrong_type("a class", name));
            }
        },
    };
    found.map_err(errors::key)
}

/// A property given as text or constant.
pub(crate) struct Property {
    /// As the caller knows it.
    pub text: String,
    /// What to look up.
    pub query: String,
    is_path: bool,
}
impl Property {
    pub fn new(name: &Bound<'_, PyAny>) -> PyResult<Property> {
        if let Ok(p) = name.cast::<PropertyRef>() {
            let p = p.get().clone();
            return Ok(Property {
                text: p.text,
                query: p.query,
                is_path: p.is_path,
            });
        }
        let Ok(s) = name.cast::<PyString>() else {
            return Err(wrong_type("a property", name));
        };
        let s = s.to_str()?;
        Ok(Property {
            text: s.into(),
            query: s.into(),
            is_path: false,
        })
    }
    /// For calls that take no path.
    pub fn single(name: &Bound<'_, PyAny>) -> PyResult<String> {
        let p = Property::new(name)?;
        match p.is_path {
            true => Err(PyValueError::new_err(format!(
                "{} is a path; only columns() takes paths",
                p.text
            ))),
            false => Ok(p.query),
        }
    }
}
fn wrong_type(what: &str, v: &Bound<'_, PyAny>) -> PyErr {
    let kind = v.get_type();
    PyTypeError::new_err(format!("{what} is given as text or constant, not {kind}"))
}

// --- descriptions

/// One profile of a set, such as EQ.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Profile {
    meta: Shared<Meta>,
    id: ProfileId,
}
impl Profile {
    pub fn new(meta: &Shared<Meta>, id: ProfileId) -> Self {
        let meta = meta.clone();
        Self { meta, id }
    }
}
#[pymethods]
impl Profile {
    /// Such as EQ.
    #[getter]
    fn keyword(&self) -> Option<&str> {
        self.meta.set.profile(self.id).keyword()
    }
    /// Title.
    #[getter]
    fn title(&self) -> &str {
        self.meta.set.profile(self.id).title()
    }
    /// Version.
    #[getter]
    fn version(&self) -> Option<&str> {
        self.meta.set.profile(self.id).version()
    }
    /// The URIs that name it in model headers.
    #[getter]
    fn uris(&self) -> Vec<&str> {
        self.meta.set.profile(self.id).uris().collect()
    }
    /// The name model headers use; empty if it has none.
    #[getter]
    fn iri(&self) -> &str {
        self.meta.set.profile(self.id).iri()
    }
    /// Identifier, such as a UUID.
    #[getter]
    fn identifier(&self) -> Option<&str> {
        self.meta.set.profile(self.id).identifier()
    }
    /// Description.
    #[getter]
    fn description(&self) -> Option<&str> {
        self.meta.set.profile(self.id).description()
    }
    /// The IRI of the version before.
    #[getter]
    fn prior_version(&self) -> Option<&str> {
        self.meta.set.profile(self.id).prior_version()
    }
    /// Other descriptive statements: (predicate IRI, value).
    #[getter]
    fn fields(&self) -> Vec<(&str, &str)> {
        self.meta.set.profile(self.id).fields().collect()
    }
    /// Its resources: vocabulary, constraints, specification...
    #[getter]
    fn resources(&self) -> Vec<ResourceInfo> {
        let all = self.meta.set.profile(self.id).resources();
        all.map(|r| ResourceInfo::new(&self.meta, r.id())).collect()
    }
    /// Its resources with this role.
    fn resources_with(&self, role: &Role) -> Vec<ResourceInfo> {
        let all = self.meta.set.profile(self.id).resources();
        let all = all.filter(|r| Role::of(r.role()) == *role);
        all.map(|r| ResourceInfo::new(&self.meta, r.id())).collect()
    }
    /// Its vocabularies, which give its classes: usually one; empty if its RDFS is not loaded.
    #[getter]
    fn vocabularies(&self) -> Vec<ResourceInfo> {
        let all = self.meta.set.profile(self.id).vocabularies();
        all.map(|v| ResourceInfo::new(&self.meta, v.id())).collect()
    }
    /// Classes it mentions.
    #[getter]
    fn classes(&self) -> Vec<ClassInfo> {
        let all = self.meta.set.profile(self.id).classes();
        all.map(|(c, _)| ClassInfo::new(&self.meta, c.id()))
            .collect()
    }
    /// How it uses a class, or None if it does not mention it.
    fn usage(&self, class_info: &ClassInfo) -> Option<ClassUsage> {
        if class_info.meta != self.meta {
            return None;
        }
        let usage = self.meta.set.profile(self.id).class_usage(class_info.id)?;
        Some(match usage {
            meta::ClassUsage::Concrete => ClassUsage::CONCRETE,
            meta::ClassUsage::Extended => ClassUsage::EXTENDED,
            meta::ClassUsage::Abstract => ClassUsage::ABSTRACT,
        })
    }
    fn __repr__(&self) -> String {
        format!("<Profile {}>", self.keyword().unwrap_or(self.title()))
    }
}

/// A resource of one or more profiles: a vocabulary, constraints, a specification...
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct ResourceInfo {
    meta: Shared<Meta>,
    id: ResourceId,
}
impl ResourceInfo {
    fn new(meta: &Shared<Meta>, id: ResourceId) -> Self {
        let meta = meta.clone();
        Self { meta, id }
    }
    fn get(&self) -> meta::Resource<'_> {
        self.meta.set.resource(self.id)
    }
}
#[pymethods]
impl ResourceInfo {
    /// Its IRI.
    #[getter]
    fn iri(&self) -> &str {
        self.get().iri()
    }
    /// What it is for.
    #[getter]
    fn role(&self) -> Role {
        Role::of(self.get().role())
    }
    /// The IRI of its role, also one cimhare does not know.
    #[getter]
    fn role_iri(&self) -> Option<&str> {
        self.get().role_iri()
    }
    /// Where its files are, as written: URLs that cimhare does not fetch.
    #[getter]
    fn artifacts(&self) -> Vec<&str> {
        self.get().artifacts().collect()
    }
    /// Media type.
    #[getter]
    fn format(&self) -> Option<&str> {
        self.get().format()
    }
    /// Standards it follows, such as http://www.w3.org/ns/shacl.
    #[getter]
    fn conforms_to(&self) -> Vec<&str> {
        self.get().conforms_to().collect()
    }
    /// Label.
    #[getter]
    fn label(&self) -> Option<&str> {
        self.get().label()
    }
    /// Description.
    #[getter]
    fn description(&self) -> Option<&str> {
        self.get().description()
    }
    /// The profiles that list it.
    #[getter]
    fn profiles(&self) -> Vec<Profile> {
        let all = self.get().profiles();
        all.map(|p| Profile::new(&self.meta, p.id())).collect()
    }
    fn __repr__(&self) -> String {
        format!("<ResourceInfo {}>", self.iri())
    }
}

/// What a resource of a profile is for, after the W3C Profiles Vocabulary.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub(crate) enum Role {
    /// The terms the profile uses: its RDFS.
    VOCABULARY,
    /// Rules that data must follow, such as SHACL shapes.
    CONSTRAINTS,
    /// What to run to check that data conforms.
    VALIDATION,
    /// The document that specifies the profile.
    SPECIFICATION,
    /// Advice on using the profile.
    GUIDANCE,
    /// A schema of the data.
    SCHEMA,
    /// Example data.
    EXAMPLE,
    /// A mapping to or from another vocabulary.
    MAPPING,
    /// Another role, or none: see ResourceInfo.role_iri.
    OTHER,
}
impl Role {
    fn of(r: meta::Role) -> Self {
        match r {
            meta::Role::Vocabulary => Self::VOCABULARY,
            meta::Role::Constraints => Self::CONSTRAINTS,
            meta::Role::Validation => Self::VALIDATION,
            meta::Role::Specification => Self::SPECIFICATION,
            meta::Role::Guidance => Self::GUIDANCE,
            meta::Role::Schema => Self::SCHEMA,
            meta::Role::Example => Self::EXAMPLE,
            meta::Role::Mapping => Self::MAPPING,
            _ => Self::OTHER,
        }
    }
}

/// How a profile uses a class.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub(crate) enum ClassUsage {
    /// Files define objects of this class.
    CONCRETE,
    /// Files add properties to objects defined in another profile.
    EXTENDED,
    /// Only a superclass or a reference target.
    ABSTRACT,
}

/// Kind of the values of a property.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
pub(crate) enum ValueType {
    /// float
    FLOAT,
    /// int
    INTEGER,
    /// bool
    BOOLEAN,
    /// str: also dates, durations and IRIs.
    TEXT,
    /// A literal of an enumeration.
    ENUMERATION,
    /// An object: the property is an association.
    OBJECT,
    /// A value with parts.
    COMPOUND,
}

/// Number of values allowed in one profile.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Multiplicity {
    /// Lower bound.
    #[pyo3(get)]
    min: u32,
    /// Upper bound, None if unbounded.
    #[pyo3(get)]
    max: Option<u32>,
}
#[pymethods]
impl Multiplicity {
    /// At least one value is required.
    #[getter]
    fn is_mandatory(&self) -> bool {
        self.min > 0
    }
    /// More than one value is allowed.
    #[getter]
    fn is_many(&self) -> bool {
        self.max != Some(1)
    }
    fn __repr__(&self) -> String {
        let max = self.max.map_or("n".into(), |m| m.to_string());
        format!("<Multiplicity {}..{max}>", self.min)
    }
}

fn profile_list(meta: &Shared<Meta>, all: impl Iterator<Item = ProfileId>) -> Vec<Profile> {
    all.map(|p| Profile::new(meta, p)).collect()
}

/// Description of a class.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct ClassInfo {
    meta: Shared<Meta>,
    id: ClassId,
}
impl ClassInfo {
    pub fn new(meta: &Shared<Meta>, id: ClassId) -> Self {
        let meta = meta.clone();
        Self { meta, id }
    }
    fn info(&self, id: PropertyId) -> PropertyInfo {
        PropertyInfo::new(&self.meta, id)
    }
}
#[pymethods]
impl ClassInfo {
    /// Number of it in its profile set, the one Java and C use.
    #[getter]
    fn id(&self) -> u32 {
        self.id.index()
    }
    /// Local name.
    #[getter]
    fn name(&self) -> &str {
        self.meta.class(self.id).local_name()
    }
    /// Full IRI.
    #[getter]
    fn iri(&self) -> &str {
        self.meta.class(self.id).iri()
    }
    /// Text from the RDFS files.
    #[getter]
    fn documentation(&self) -> Option<&str> {
        self.meta.class(self.id).documentation()
    }
    /// Stereotypes that cimhare does not interpret.
    #[getter]
    fn stereotypes(&self) -> Vec<&str> {
        self.meta.class(self.id).stereotypes().collect()
    }
    /// Direct superclasses.
    #[getter]
    fn superclasses(&self) -> Vec<ClassInfo> {
        let all = self.meta.class(self.id).superclasses();
        all.map(|c| ClassInfo::new(&self.meta, c.id())).collect()
    }
    /// Direct subclasses.
    #[getter]
    fn subclasses(&self) -> Vec<ClassInfo> {
        let all = names::subclasses(self.meta.class(self.id));
        all.map(|c| ClassInfo::new(&self.meta, c.id())).collect()
    }
    /// Whether it is this class or one of its subclasses.
    fn is_a(&self, other: &ClassInfo) -> bool {
        other.meta == self.meta && self.meta.class(self.id).is_a(other.id)
    }
    /// Attributes and associations, with inherited ones.
    #[getter]
    fn properties(&self) -> Vec<PropertyInfo> {
        let all = names::properties(self.meta.class(self.id));
        all.map(|p| self.info(p.0)).collect()
    }
    /// Attributes and associations it declares itself.
    #[getter]
    fn own_properties(&self) -> Vec<PropertyInfo> {
        let all = names::own_properties(self.meta.class(self.id));
        all.map(|p| self.info(p)).collect()
    }
    /// A property, also an inherited one, by short name, local name or IRI.
    fn property(&self, name: &str) -> PyResult<PropertyInfo> {
        let found = names::property(self.meta.class(self.id), name);
        Ok(self.info(found.map_err(errors::key)?))
    }
    /// Whether it is a type of values and not of objects.
    #[getter]
    fn is_compound(&self) -> bool {
        self.meta.class(self.id).is_compound()
    }
    /// The profiles that mention it.
    #[getter]
    fn profiles(&self) -> Vec<Profile> {
        let all = self.meta.set.profiles();
        let all = all.filter(|p| p.class_usage(self.id).is_some());
        profile_list(&self.meta, all.map(|p| p.id()))
    }
    fn __repr__(&self) -> String {
        format!("<ClassInfo {}>", self.name())
    }
}

/// Description of a property.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct PropertyInfo {
    meta: Shared<Meta>,
    id: PropertyId,
}
impl PropertyInfo {
    fn new(meta: &Shared<Meta>, id: PropertyId) -> Self {
        let meta = meta.clone();
        Self { meta, id }
    }
    fn datatype(&self) -> Option<Datatype> {
        match self.id {
            PropertyId::Attribute(a) => Some(self.meta.set.attribute(a).datatype()),
            PropertyId::End(_) => None,
        }
    }
}
#[pymethods]
impl PropertyInfo {
    /// Number of it in its profile set, the one Java and C use.
    #[getter]
    fn id(&self) -> u32 {
        // attributes first, then association ends, as in C
        match self.id {
            PropertyId::Attribute(a) => a.index(),
            PropertyId::End(e) => self.meta.set.attributes().len() as u32 + e.index(),
        }
    }
    /// Short name.
    #[getter]
    fn name(&self) -> &str {
        names::short(self.iri())
    }
    /// Full IRI.
    #[getter]
    fn iri(&self) -> &str {
        names::iri(&self.meta.set, self.id)
    }
    /// Text from the RDFS files.
    #[getter]
    fn documentation(&self) -> Option<&str> {
        names::documentation(&self.meta.set, self.id)
    }
    /// Stereotypes that cimhare does not interpret.
    #[getter]
    fn stereotypes(&self) -> Vec<&str> {
        names::stereotypes(&self.meta.set, self.id)
    }
    /// The class that declares it.
    #[getter]
    fn declaring_class(&self) -> ClassInfo {
        let c = names::declaring_class(&self.meta.set, self.id);
        ClassInfo::new(&self.meta, c.id())
    }
    /// Primitive (`Float`, `DateTime`), or name of the enumeration, compound or target class.
    #[getter]
    fn r#type(&self) -> String {
        names::type_name(&self.meta.set, self.id)
    }
    /// Kind of its values.
    #[getter]
    fn value_type(&self) -> ValueType {
        match self.datatype() {
            None => ValueType::OBJECT,
            Some(Datatype::Primitive(Primitive::Float | Primitive::Decimal)) => ValueType::FLOAT,
            Some(Datatype::Primitive(Primitive::Integer)) => ValueType::INTEGER,
            Some(Datatype::Primitive(Primitive::Boolean)) => ValueType::BOOLEAN,
            Some(Datatype::Primitive(_)) => ValueType::TEXT,
            Some(Datatype::Enumeration(_)) => ValueType::ENUMERATION,
            Some(Datatype::Compound(_)) => ValueType::COMPOUND,
        }
    }
    /// Whether it is an association.
    #[getter]
    fn is_association(&self) -> bool {
        matches!(self.id, PropertyId::End(_))
    }
    /// Whether objects return a list.
    #[getter]
    fn is_many(&self) -> bool {
        match self.id {
            PropertyId::End(e) => names::is_many(&self.meta.set, e),
            PropertyId::Attribute(_) => false,
        }
    }
    /// False for the end of an association that files do not write.
    #[getter]
    fn is_exchanged(&self) -> bool {
        match self.id {
            PropertyId::End(e) => self.meta.set.end(e).is_exchanged(),
            PropertyId::Attribute(_) => true,
        }
    }
    /// Such as kV.
    #[getter]
    fn unit(&self) -> Option<String> {
        binding::unit(&self.meta.set, self.id)
    }
    /// The enumeration of its values.
    #[getter]
    fn enumeration(&self) -> Option<EnumInfo> {
        match self.datatype()? {
            Datatype::Enumeration(e) => Some(EnumInfo::new(&self.meta, e)),
            _ => None,
        }
    }
    /// Target class of an association, or class of a compound.
    #[getter]
    fn target(&self) -> Option<ClassInfo> {
        let c = match self.id {
            PropertyId::End(e) => self.meta.set.end(e).target_class().id(),
            PropertyId::Attribute(_) => match self.datatype()? {
                Datatype::Compound(c) => c,
                _ => return None,
            },
        };
        Some(ClassInfo::new(&self.meta, c))
    }
    /// The other end of an association.
    #[getter]
    fn inverse(&self) -> Option<PropertyInfo> {
        let PropertyId::End(e) = self.id else {
            return None;
        };
        let other = self.meta.set.end(e).opposite().id();
        Some(PropertyInfo::new(&self.meta, PropertyId::End(other)))
    }
    /// The profiles that include it.
    #[getter]
    fn profiles(&self) -> Vec<Profile> {
        let all = self.meta.set.profiles();
        let all = all.filter(|p| p.multiplicity(self.id).is_some());
        profile_list(&self.meta, all.map(|p| p.id()))
    }
    /// Multiplicity in a profile, or None if the profile does not include it.
    fn multiplicity(&self, profile: &Profile) -> Option<Multiplicity> {
        if profile.meta != self.meta {
            return None;
        }
        let m = self.meta.set.profile(profile.id).multiplicity(self.id)?;
        Some(Multiplicity {
            min: m.min,
            max: m.max,
        })
    }
    fn __repr__(&self) -> String {
        format!("<PropertyInfo {}>", names::local(self.iri()))
    }
}

/// Description of an enumeration.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct EnumInfo {
    meta: Shared<Meta>,
    id: EnumId,
}
impl EnumInfo {
    fn new(meta: &Shared<Meta>, id: EnumId) -> Self {
        let meta = meta.clone();
        Self { meta, id }
    }
}
#[pymethods]
impl EnumInfo {
    /// Number of it in its profile set, the one Java and C use.
    #[getter]
    fn id(&self) -> u32 {
        self.id.index()
    }
    /// Local name.
    #[getter]
    fn name(&self) -> &str {
        self.meta.set.enumeration(self.id).local_name()
    }
    /// Full IRI.
    #[getter]
    fn iri(&self) -> &str {
        self.meta.set.enumeration(self.id).iri()
    }
    /// Text from the RDFS files.
    #[getter]
    fn documentation(&self) -> Option<&str> {
        self.meta.set.enumeration(self.id).documentation()
    }
    /// Its literals, in the order of the RDFS files.
    #[getter]
    fn literals(&self) -> Vec<LiteralInfo> {
        let all = self.meta.set.enumeration(self.id).literals();
        let new = |id| LiteralInfo {
            meta: self.meta.clone(),
            id,
        };
        all.map(|l| new(l.id())).collect()
    }
    fn __repr__(&self) -> String {
        format!("<EnumInfo {}>", self.name())
    }
}

/// Description of a literal of an enumeration.
#[pyclass(frozen, eq, hash, module = "cimhare")]
#[derive(PartialEq, Eq, Hash)]
pub(crate) struct LiteralInfo {
    meta: Shared<Meta>,
    id: LiteralId,
}
#[pymethods]
impl LiteralInfo {
    /// Number of it in its profile set, the one Java and C use.
    #[getter]
    fn id(&self) -> u32 {
        self.id.index()
    }
    /// Name without the enumeration, such as `kV` or `s`.
    #[getter]
    fn name(&self) -> &str {
        let local = self.meta.set.literal(self.id).local_name();
        local.split_once('.').map_or(local, |(_, n)| n)
    }
    /// Full IRI.
    #[getter]
    fn iri(&self) -> &str {
        self.meta.set.literal(self.id).iri()
    }
    /// Text from the RDFS files.
    #[getter]
    fn documentation(&self) -> Option<&str> {
        self.meta.set.literal(self.id).documentation()
    }
    /// Its enumeration.
    #[getter]
    fn enumeration(&self) -> EnumInfo {
        let e = self.meta.set.literal(self.id).enumeration().id();
        EnumInfo::new(&self.meta, e)
    }
    fn __repr__(&self) -> String {
        format!("<LiteralInfo {}>", names::local(self.iri()))
    }
}
