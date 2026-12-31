// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Profiles, enumerations and literals of a profile set, and multiplicity per profile.

use crate::support::*;
use crate::{cimhare_ids, cimhare_profiles, cimhare_status, cimhare_str, cimhare_strs};
use cimhare::meta::{ClassUsage, EnumId, LiteralId, ProfileId, ProfileSet, ResourceId, Role};
use cimhare::names;

/// One profile of a set, such as EQ.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_profile_info {
    /// The name model headers use; empty if it has none.
    pub iri: cimhare_str,
    /// Such as `EQ`; `ptr` is NULL if the profile has none.
    pub keyword: cimhare_str,
    /// Title.
    pub title: cimhare_str,
    /// `ptr` is NULL if there is none.
    pub version: cimhare_str,
    /// URIs that name it in model headers.
    pub uris: cimhare_strs,
    /// Classes it mentions, see `cimhare_profile_class_usage`.
    pub classes: cimhare_ids,
    /// `ptr` is NULL if there is none.
    pub identifier: cimhare_str,
    /// `ptr` is NULL if there is none.
    pub description: cimhare_str,
    /// The IRI of the version before; `ptr` is NULL if there is none.
    pub prior_version: cimhare_str,
    /// Other descriptive statements: predicate IRIs, with their values in `field_values`.
    pub field_predicates: cimhare_strs,
    /// Values of the statements in `field_predicates`, in the same order.
    pub field_values: cimhare_strs,
    /// Its resources, see `cimhare_resource_describe`.
    pub resources: cimhare_ids,
    /// Its vocabularies, which give its classes: usually one; none if its RDFS is not loaded.
    pub vocabularies: cimhare_ids,
}
/// What a resource of a profile is for, after the W3C Profiles Vocabulary.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_role {
    /// The terms the profile uses: its RDFS.
    Vocabulary = 0,
    /// Rules that data must follow, such as SHACL shapes.
    Constraints = 1,
    /// What to run to check that data conforms.
    Validation = 2,
    /// The document that specifies the profile.
    Specification = 3,
    /// Advice on using the profile.
    Guidance = 4,
    /// A schema of the data.
    Schema = 5,
    /// Example data.
    Example = 6,
    /// A mapping to or from another vocabulary.
    Mapping = 7,
    /// Another role, or none: see `role_iri`.
    Other = 8,
}
/// A resource of one or more profiles: a vocabulary, constraints, a specification...
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_resource_info {
    /// Its IRI.
    pub iri: cimhare_str,
    /// What it is for.
    pub role: cimhare_role,
    /// The IRI of its role; `ptr` is NULL if it has none.
    pub role_iri: cimhare_str,
    /// Where its files are, as written: URLs that cimhare does not fetch.
    pub artifacts: cimhare_strs,
    /// Media type; `ptr` is NULL if there is none.
    pub format: cimhare_str,
    /// Standards it follows, such as `http://www.w3.org/ns/shacl`.
    pub conforms_to: cimhare_strs,
    /// `ptr` is NULL if there is none.
    pub label: cimhare_str,
    /// `ptr` is NULL if there is none.
    pub description: cimhare_str,
    /// The profiles that list it.
    pub profiles: cimhare_ids,
}
/// How a profile uses a class.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_class_usage {
    /// The profile does not mention it.
    None = 0,
    /// Files define objects of this class.
    Concrete = 1,
    /// Files add properties to objects defined in another profile.
    Extended = 2,
    /// Only a superclass or a reference target.
    Abstract = 3,
}
/// An enumeration.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_enumeration_info {
    /// Full IRI.
    pub iri: cimhare_str,
    /// Local name.
    pub name: cimhare_str,
    /// HTML. `ptr` is NULL if there is none.
    pub documentation: cimhare_str,
    /// Its literals, in the order of the RDFS files; see `cimhare_literal_describe`.
    pub literals: cimhare_ids,
}
/// A literal of an enumeration.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_literal_info {
    /// Full IRI.
    pub iri: cimhare_str,
    /// Name without the enumeration, such as `kV` or `s`.
    pub name: cimhare_str,
    /// HTML. `ptr` is NULL if there is none.
    pub documentation: cimhare_str,
    /// Its enumeration.
    pub enumeration: u32,
}

fn to_profile(set: &ProfileSet, profile: u32) -> Result<ProfileId, Failure> {
    match (profile as usize) < set.profiles().len() {
        true => Ok(ProfileId::from_index(profile)),
        false => Err(argument("there is no profile with this id")),
    }
}
fn to_enumeration(set: &ProfileSet, e: u32) -> Result<EnumId, Failure> {
    match (e as usize) < set.enumerations().len() {
        true => Ok(EnumId::from_index(e)),
        false => Err(argument("there is no enumeration with this id")),
    }
}
fn optional(s: Option<&str>) -> cimhare_str {
    s.map_or(cimhare_str::NONE, cimhare_str::of)
}
/// Literal name without its enumeration: `UnitSymbol.kV` gives `kV`.
fn literal_name(local: &str) -> &str {
    local.split_once('.').map_or(local, |(_, n)| n)
}

/// Number of profiles. Their ids are `0` to the number minus 1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_profile_count(profiles: *const cimhare_profiles) -> u32 {
    // SAFETY: the caller follows the rules at the top of the header
    let found = unsafe { get(profiles) };
    found.map_or(0, |p| p.set.profiles().len() as u32)
}
/// Finds a profile by URI, or by keyword (`EQ`) if only one profile of the set has it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_profile(
    profiles: *const cimhare_profiles,
    name: cimhare_str,
    out: *mut u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, name, out) = unsafe { (get(profiles)?, text(name)?, result(out)?) };
        out.write(names::profile(&p.set, name)?.id().index());
        Ok(())
    })
}
/// Describes a profile.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_profile_describe(
    profiles: *const cimhare_profiles,
    profile: u32,
    out: *mut cimhare_profile_info,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, out) = unsafe { (get(profiles)?, result(out)?) };
        let f = p.set.profile(to_profile(&p.set, profile)?);
        let classes = f.classes().map(|(c, _)| c.id().index()).collect();
        let resources = f.resources().map(|r| r.id().index()).collect();
        out.write(cimhare_profile_info {
            iri: cimhare_str::of(f.iri()),
            keyword: optional(f.keyword()),
            title: cimhare_str::of(f.title()),
            version: optional(f.version()),
            uris: keep.strs(f.uris()),
            classes: keep.ids(classes),
            identifier: optional(f.identifier()),
            description: optional(f.description()),
            prior_version: optional(f.prior_version()),
            field_predicates: keep.strs(f.fields().map(|(p, _)| p)),
            field_values: keep.strs(f.fields().map(|(_, v)| v)),
            resources: keep.ids(resources),
            vocabularies: keep.ids(f.vocabularies().map(|v| v.id().index()).collect()),
        });
        Ok(())
    })
}
/// Number of resources of all profiles. Their ids are `0` to the number minus 1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_resource_count(profiles: *const cimhare_profiles) -> u32 {
    // SAFETY: the caller follows the rules at the top of the header
    let found = unsafe { get(profiles) };
    found.map_or(0, |p| p.set.resources().len() as u32)
}
/// Describes a resource.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_resource_describe(
    profiles: *const cimhare_profiles,
    resource: u32,
    out: *mut cimhare_resource_info,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, out) = unsafe { (get(profiles)?, result(out)?) };
        if resource as usize >= p.set.resources().len() {
            return Err(argument("there is no resource with this id"));
        }
        let r = p.set.resource(ResourceId::from_index(resource));
        let profiles = r.profiles().map(|f| f.id().index()).collect();
        out.write(cimhare_resource_info {
            iri: cimhare_str::of(r.iri()),
            role: match r.role() {
                Role::Vocabulary => cimhare_role::Vocabulary,
                Role::Constraints => cimhare_role::Constraints,
                Role::Validation => cimhare_role::Validation,
                Role::Specification => cimhare_role::Specification,
                Role::Guidance => cimhare_role::Guidance,
                Role::Schema => cimhare_role::Schema,
                Role::Example => cimhare_role::Example,
                Role::Mapping => cimhare_role::Mapping,
                _ => cimhare_role::Other,
            },
            role_iri: optional(r.role_iri()),
            artifacts: keep.strs(r.artifacts()),
            format: optional(r.format()),
            conforms_to: keep.strs(r.conforms_to()),
            label: optional(r.label()),
            description: optional(r.description()),
            profiles: keep.ids(profiles),
        });
        Ok(())
    })
}
/// How a profile uses a class.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_profile_class_usage(
    profiles: *const cimhare_profiles,
    profile: u32,
    class_id: u32,
    out: *mut cimhare_class_usage,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, out) = unsafe { (get(profiles)?, result(out)?) };
        let f = p.set.profile(to_profile(&p.set, profile)?);
        out.write(match f.class_usage(to_class(&p.set, class_id)?) {
            None => cimhare_class_usage::None,
            Some(ClassUsage::Concrete) => cimhare_class_usage::Concrete,
            Some(ClassUsage::Extended) => cimhare_class_usage::Extended,
            Some(ClassUsage::Abstract) => cimhare_class_usage::Abstract,
        });
        Ok(())
    })
}
/// Multiplicity of a property in a profile. `present` is false if the profile does not include it;
/// `max` is `UINT32_MAX` if unbounded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_property_multiplicity(
    profiles: *const cimhare_profiles,
    property: u32,
    profile: u32,
    min: *mut u32,
    max: *mut u32,
    present: *mut bool,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, min, max, present) =
            unsafe { (get(profiles)?, result(min)?, result(max)?, result(present)?) };
        let property = property_id(&p.set, property)?;
        let m = p
            .set
            .profile(to_profile(&p.set, profile)?)
            .multiplicity(property);
        present.write(m.is_some());
        min.write(m.map_or(0, |m| m.min));
        max.write(m.and_then(|m| m.max).unwrap_or(NO_ID));
        Ok(())
    })
}

/// Number of enumerations. Their ids are `0` to the number minus 1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_enumeration_count(profiles: *const cimhare_profiles) -> u32 {
    // SAFETY: the caller follows the rules at the top of the header
    let found = unsafe { get(profiles) };
    found.map_or(0, |p| p.set.enumerations().len() as u32)
}
/// Finds an enumeration by local name, or by IRI if several have the same local name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_enumeration(
    profiles: *const cimhare_profiles,
    name: cimhare_str,
    out: *mut u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, name, out) = unsafe { (get(profiles)?, text(name)?, result(out)?) };
        out.write(names::enumeration(&p.set, name)?.id().index());
        Ok(())
    })
}
/// Describes an enumeration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_enumeration_describe(
    profiles: *const cimhare_profiles,
    enumeration: u32,
    out: *mut cimhare_enumeration_info,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, out) = unsafe { (get(profiles)?, result(out)?) };
        let e = p.set.enumeration(to_enumeration(&p.set, enumeration)?);
        out.write(cimhare_enumeration_info {
            iri: cimhare_str::of(e.iri()),
            name: cimhare_str::of(e.local_name()),
            documentation: optional(e.documentation()),
            literals: keep.ids(e.literals().map(|l| l.id().index()).collect()),
        });
        Ok(())
    })
}
/// Describes a literal.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_literal_describe(
    profiles: *const cimhare_profiles,
    literal: u32,
    out: *mut cimhare_literal_info,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, out) = unsafe { (get(profiles)?, result(out)?) };
        let count = p
            .set
            .enumerations()
            .map(|e| e.literals().len())
            .sum::<usize>();
        if literal as usize >= count {
            return Err(argument("there is no literal with this id"));
        }
        let l = p.set.literal(LiteralId::from_index(literal));
        out.write(cimhare_literal_info {
            iri: cimhare_str::of(l.iri()),
            name: cimhare_str::of(literal_name(l.local_name())),
            documentation: optional(l.documentation()),
            enumeration: l.enumeration().id().index(),
        });
        Ok(())
    })
}
