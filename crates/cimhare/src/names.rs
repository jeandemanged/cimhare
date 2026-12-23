// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Finds classes and properties by name.
//!
//! - **Class:** local name (`ACLineSegment`) or IRI. If several classes of the set have the local name,
//!   only the IRI works.
//! - **Property:** short name (`r`), local name (`ACLineSegment.r`) or IRI. Inherited ones count.
//!
//! Each call goes through the class or the set. Keep the id to read many objects.

use crate::meta::{Class, ClassId, Datatype, EndId, Enumeration, Profile, ProfileSet, PropertyId};
use crate::store::{Dataset, InstanceId};

/// A name that cannot be used.
#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NameError {
    /// Nothing has the name.
    #[error("{place} has no {name:?}{}", hint(.similar))]
    Unknown {
        /// The name as given.
        name: String,
        /// Where it was looked for.
        place: String,
        /// Names that look like it.
        similar: Vec<String>,
    },
    /// Several things have the name.
    #[error("{name:?} is not unique, use one of: {}", .candidates.join(", "))]
    Ambiguous {
        /// The name as given.
        name: String,
        /// Their IRIs.
        candidates: Vec<String>,
    },
    /// No file of the dataset has the profile.
    #[error("no file has the profile {name:?}")]
    NoFile {
        /// The profile as given.
        name: String,
    },
    /// One file is needed, but several have the profile.
    #[error("{} files have the profile {name:?}: {}", .files.len(), .files.join(", "))]
    ManyFiles {
        /// The profile as given.
        name: String,
        /// Names of the files.
        files: Vec<String>,
    },
    /// One target is needed, but the profiles allow several.
    #[error("{name:?} can have several targets")]
    Many {
        /// The name as given.
        name: String,
    },
    /// An association is needed and this is an attribute, or the reverse.
    #[error("{name:?} is not {expected}")]
    WrongKind {
        /// The name as given.
        name: String,
        /// What is needed, for example `an association`.
        expected: &'static str,
    },
}

fn hint(similar: &[String]) -> String {
    match similar {
        [] => String::new(),
        s => format!("; similar: {}", s.join(", ")),
    }
}

/// Finds a class of a profile set.
pub fn class<'m>(set: &'m ProfileSet, name: &str) -> Result<Class<'m>, NameError> {
    if let Some(c) = set.class_by_iri(name) {
        return Ok(c);
    }
    let found: Vec<_> = set.classes().filter(|c| c.local_name() == name).collect();
    match found[..] {
        [one] => Ok(one),
        [] => Err(NameError::Unknown {
            name: name.into(),
            place: "the profile set".into(),
            similar: similar(name, set.classes().map(Class::local_name)),
        }),
        _ => Err(NameError::Ambiguous {
            name: name.into(),
            candidates: found.iter().map(|c| c.iri().to_owned()).collect(),
        }),
    }
}

/// Finds a property of a class.
pub fn property(class: Class<'_>, name: &str) -> Result<PropertyId, NameError> {
    let mut found = matching(class, name);
    let Some(first) = found.pop() else {
        return Err(NameError::Unknown {
            name: name.into(),
            place: class.local_name().into(),
            similar: similar(name, properties(class).map(|(_, iri)| short(iri))),
        });
    };
    if found.is_empty() {
        return Ok(first.0);
    }
    found.push(first);
    Err(NameError::Ambiguous {
        name: name.into(),
        candidates: found.iter().map(|p| p.1.to_owned()).collect(),
    })
}

/// Attributes and association ends of a class with their IRIs, with inherited ones, from the root
/// class down.
pub fn properties(class: Class<'_>) -> impl Iterator<Item = (PropertyId, &str)> {
    let attributes = class
        .all_attributes()
        .map(|a| (PropertyId::Attribute(a.id()), a.iri()));
    attributes.chain(class.all_ends().map(|e| (PropertyId::End(e.id()), e.iri())))
}

/// IRI of a property.
pub fn iri(set: &ProfileSet, property: PropertyId) -> &str {
    match property {
        PropertyId::Attribute(a) => set.attribute(a).iri(),
        PropertyId::End(e) => set.end(e).iri(),
    }
}

/// Part of an IRI after the namespace: `ACLineSegment.r`.
pub fn local(iri: &str) -> &str {
    iri.rfind(['#', '/']).map_or(iri, |i| &iri[i + 1..])
}

/// Short name of a property: `r`.
pub fn short(iri: &str) -> &str {
    let name = local(iri);
    name.split_once('.').map_or(name, |(_, short)| short)
}

/// Whether an object can have several targets, in any profile of the set.
pub fn is_many(set: &ProfileSet, end: EndId) -> bool {
    let mut uses = set
        .profiles()
        .filter_map(|p| p.multiplicity(PropertyId::End(end)))
        .peekable();
    uses.peek().is_none() || uses.any(|m| m.is_many())
}

/// Finds a profile by URI, or by keyword (`EQ`) if one profile of the set has it.
pub fn profile<'m>(set: &'m ProfileSet, name: &str) -> Result<Profile<'m>, NameError> {
    if let Some(p) = set.profile_by_uri(name) {
        return Ok(p);
    }
    let found: Vec<_> = set
        .profiles()
        .filter(|p| p.keyword() == Some(name))
        .collect();
    match found[..] {
        [one] => Ok(one),
        [] => Err(NameError::Unknown {
            name: name.into(),
            place: "the profile set".into(),
            similar: similar(name, set.profiles().filter_map(Profile::keyword)),
        }),
        _ => Err(NameError::Ambiguous {
            name: name.into(),
            candidates: found
                .iter()
                .filter_map(|p| p.uris().next().map(str::to_owned))
                .collect(),
        }),
    }
}

/// The files that have a profile, in load order. It is named as in [`profile`].
pub fn instances(ds: &Dataset, name: &str) -> Result<Vec<InstanceId>, NameError> {
    let wanted = profile(ds.profile_set(), name)?.id();
    let all = ds.instances();
    let found = all.filter(|i| i.profiles().any(|p| p.id() == wanted));
    Ok(found.map(|i| i.id()).collect())
}

/// The only file that has a profile. It is named as in [`profile`].
pub fn instance(ds: &Dataset, name: &str) -> Result<InstanceId, NameError> {
    let name = name.to_owned();
    match instances(ds, &name)?[..] {
        [one] => Ok(one),
        [] => Err(NameError::NoFile { name }),
        ref all => {
            let files = all.iter().map(|i| ds.instance(*i).info().name.clone());
            let files = files.collect();
            Err(NameError::ManyFiles { name, files })
        }
    }
}

/// Finds an enumeration by local name or IRI.
pub fn enumeration<'m>(set: &'m ProfileSet, name: &str) -> Result<Enumeration<'m>, NameError> {
    let found: Vec<_> = set
        .enumerations()
        .filter(|e| e.iri() == name || e.local_name() == name)
        .collect();
    if let Some(e) = found.iter().find(|e| e.iri() == name) {
        return Ok(*e);
    }
    match found[..] {
        [one] => Ok(one),
        [] => Err(NameError::Unknown {
            name: name.into(),
            place: "the profile set".into(),
            similar: similar(name, set.enumerations().map(Enumeration::local_name)),
        }),
        _ => Err(NameError::Ambiguous {
            name: name.into(),
            candidates: found.iter().map(|e| e.iri().to_owned()).collect(),
        }),
    }
}

/// Direct subclasses of a class.
pub fn subclasses(class: Class<'_>) -> impl Iterator<Item = Class<'_>> {
    let id = class.id();
    class
        .descendants()
        .filter(move |c| c.superclasses().any(|s| s.id() == id))
}

/// Own attributes and association ends of a class, without inherited ones.
pub fn own_properties(class: Class<'_>) -> impl Iterator<Item = PropertyId> + '_ {
    let attributes = class
        .own_attributes()
        .map(|a| PropertyId::Attribute(a.id()));
    attributes.chain(class.own_ends().map(|e| PropertyId::End(e.id())))
}

/// `rdfs:comment` of a property.
pub fn documentation(set: &ProfileSet, property: PropertyId) -> Option<&str> {
    match property {
        PropertyId::Attribute(a) => set.attribute(a).documentation(),
        PropertyId::End(e) => set.end(e).documentation(),
    }
}

/// Stereotypes of a property that cimhare does not interpret.
pub fn stereotypes(set: &ProfileSet, property: PropertyId) -> Vec<&str> {
    match property {
        PropertyId::Attribute(a) => set.attribute(a).stereotypes().collect(),
        PropertyId::End(e) => set.end(e).stereotypes().collect(),
    }
}

/// Class that declares a property.
pub fn declaring_class(set: &ProfileSet, property: PropertyId) -> Class<'_> {
    match property {
        PropertyId::Attribute(a) => set.attribute(a).declaring_class(),
        PropertyId::End(e) => set.end(e).declaring_class(),
    }
}

/// Name of the type of a property: the primitive (`Float`, `DateTime`), or the name of the
/// enumeration, compound or target class.
pub fn type_name(set: &ProfileSet, property: PropertyId) -> String {
    match property {
        PropertyId::End(e) => set.end(e).target_class().local_name().into(),
        PropertyId::Attribute(a) => match set.attribute(a).datatype() {
            Datatype::Primitive(p) => format!("{p:?}"),
            Datatype::Enumeration(e) => set.enumeration(e).local_name().into(),
            Datatype::Compound(c) => set.class(c).local_name().into(),
        },
    }
}

/// Properties of a class that the name fits, each once.
pub(crate) fn matching<'m>(class: Class<'m>, name: &str) -> Vec<(PropertyId, &'m str)> {
    let mut found: Vec<_> = properties(class)
        .filter(|(_, iri)| short(iri) == name || local(iri) == name || *iri == name)
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}
/// The same for a class or, if it has none, its subclasses.
pub(crate) fn matching_below(set: &ProfileSet, class: ClassId, name: &str) -> Vec<PropertyId> {
    let class = set.class(class);
    let mut found = matching(class, name);
    if found.is_empty() {
        found = class
            .descendants()
            .flat_map(|c| matching(c, name))
            .collect();
        found.sort_unstable();
        found.dedup();
    }
    found.into_iter().map(|p| p.0).collect()
}

/// Up to three names within a few typing errors, best first.
pub(crate) fn similar<'a>(name: &str, all: impl Iterator<Item = &'a str>) -> Vec<String> {
    let wanted: Vec<char> = name.to_lowercase().chars().take(100).collect();
    let mut found: Vec<(usize, &str)> = all
        .map(|n| (distance(&wanted, n), n))
        .filter(|(d, _)| *d <= 1 + wanted.len() / 4)
        .collect();
    found.sort_unstable();
    found.dedup();
    found.iter().take(3).map(|f| f.1.to_owned()).collect()
}
/// Levenshtein distance, ignoring case.
fn distance(a: &[char], b: &str) -> usize {
    let mut row: Vec<usize> = (0..=a.len()).collect();
    for (j, y) in b.to_lowercase().chars().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], j + 1);
        for (i, x) in a.iter().enumerate() {
            let best = (diagonal + usize::from(*x != y)).min(1 + row[i].min(row[i + 1]));
            diagonal = std::mem::replace(&mut row[i + 1], best);
        }
    }
    row[a.len()]
}
