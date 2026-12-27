// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What every language needs from a profile set, with names already chosen for one language.

use crate::Error;
use crate::names::{Lang, Style, camel, plural, safe, snake, upper_first};
use cimhare::meta::{ClassId, Datatype, EnumId, Primitive, ProfileSet, PropertyId};
use cimhare::names;
use std::collections::{HashMap, HashSet};

/// The classes and enumerations of a profile set.
#[derive(Debug)]
#[non_exhaustive]
pub struct Model {
    /// Classes, superclasses first. Compound classes are left out: their values are kept as they are.
    pub classes: Vec<Class>,
    /// Enumerations.
    pub enums: Vec<Enum>,
    /// Profiles that have a keyword of their own.
    pub profiles: Vec<Keyword>,
    /// The language the names are for.
    pub lang: Lang,
}

/// The keyword of a profile.
#[derive(Debug)]
#[non_exhaustive]
pub struct Keyword {
    /// As in the files: `EQ`.
    pub keyword: String,
    /// Name in the language.
    pub name: String,
    /// Title of the profile, and the URI that headers use.
    pub doc: String,
}

/// A class.
#[derive(Debug)]
#[non_exhaustive]
pub struct Class {
    /// IRI.
    pub iri: String,
    /// Name in the language.
    pub name: String,
    /// Name of its typed collection on the dataset: `ac_line_segments`.
    pub plural: String,
    /// Name of its lookup by IRI on the dataset: `ac_line_segment`.
    pub singular: String,
    /// Name of the method that creates one: `create_ac_line_segment`; `None` if no profile defines objects of
    /// exactly this class.
    pub create: Option<String>,
    /// IRI of its mRID attribute, if a profile that defines the class makes it mandatory.
    pub mrid: Option<String>,
    /// Positions of its superclasses in [`Model::classes`].
    pub supers: Vec<usize>,
    /// From the RDFS files.
    pub doc: Option<String>,
    /// Attributes it declares.
    pub attrs: Vec<Attr>,
    /// Association ends it declares.
    pub ends: Vec<End>,
}

/// An attribute.
#[derive(Debug)]
#[non_exhaustive]
pub struct Attr {
    /// IRI.
    pub iri: String,
    /// Name in the language.
    pub name: String,
    /// Its type.
    pub kind: AttrKind,
    /// From the RDFS files.
    pub doc: Option<String>,
    /// Such as kV.
    pub unit: Option<String>,
    /// What the profile set must say for the type, as `PropertyInfo.type` gives it.
    pub check: String,
}

/// Type of an attribute in the language.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum AttrKind {
    /// A number with a fraction.
    Float,
    /// A whole number.
    Integer,
    /// True or false.
    Boolean,
    /// Text, also dates and IRIs.
    Text,
    /// A literal of the enumeration at this position in [`Model::enums`].
    Enum(usize),
    /// A compound value.
    Compound,
}

/// One end of an association.
#[derive(Debug)]
#[non_exhaustive]
pub struct End {
    /// IRI.
    pub iri: String,
    /// Name in the language.
    pub name: String,
    /// Position of the target class in [`Model::classes`]; `None` for a compound class.
    pub target: Option<usize>,
    /// Whether objects can have several targets.
    pub many: bool,
    /// From the RDFS files.
    pub doc: Option<String>,
    /// What the profile set must say for the target, as `PropertyInfo.type` gives it.
    pub check: String,
}

/// An enumeration.
#[derive(Debug)]
#[non_exhaustive]
pub struct Enum {
    /// IRI.
    pub iri: String,
    /// Name in the language.
    pub name: String,
    /// Literals: name as in the files, name in the language, and text from the RDFS files. Case is
    /// kept.
    pub literals: Vec<(String, String, Option<String>)>,
    /// From the RDFS files.
    pub doc: Option<String>,
}

impl Model {
    /// Gathers the profile set for a language. `docs` keeps the text of the RDFS files.
    pub fn new(set: &ProfileSet, lang: Lang, docs: bool) -> Result<Model, Error> {
        let style = Style(lang);
        let (members, class_words, literal_words) =
            (style.members(), style.classes(), style.literals());
        let doc = |d: Option<&str>| if docs { d.map(str::to_owned) } else { None };
        let prefix_of = |iri: &str| -> String {
            let ns = &iri[..iri.len() - names::local(iri).len()];
            let found = set.namespaces().find(|(_, n)| *n == ns).map(|(p, _)| p);
            snake(found.unwrap_or("ext"))
        };
        // classes, superclasses first
        let objects: Vec<ClassId> = set
            .classes()
            .filter(|c| !c.is_compound())
            .map(|c| c.id())
            .collect();
        let mut order: Vec<ClassId> = vec![];
        let mut seen = HashSet::new();
        fn visit(
            set: &ProfileSet,
            c: ClassId,
            seen: &mut HashSet<ClassId>,
            order: &mut Vec<ClassId>,
        ) {
            if !seen.insert(c) {
                return;
            }
            for s in set.class(c).superclasses() {
                if !s.is_compound() {
                    visit(set, s.id(), seen, order);
                }
            }
            order.push(c);
        }
        for c in &objects {
            visit(set, *c, &mut seen, &mut order);
        }
        let position: HashMap<ClassId, usize> =
            order.iter().enumerate().map(|(i, c)| (*c, i)).collect();
        // class names: the local name, with the namespace prefix where two namespaces have it
        let mut by_local: HashMap<&str, usize> = HashMap::new();
        for c in &order {
            *by_local.entry(set.class(*c).local_name()).or_default() += 1;
        }
        let class_name = |c: ClassId| {
            let class = set.class(c);
            let local = class.local_name();
            let n = match by_local.get(local).copied().unwrap_or(0) > 1 {
                true => format!("{}_{local}", prefix_of(class.iri())),
                false => local.to_owned(),
            };
            safe(&n, &class_words)
        };
        // enumerations
        let mut enums = vec![];
        let mut enum_pos: HashMap<EnumId, usize> = HashMap::new();
        for e in set.enumerations() {
            let mut literals = vec![];
            let mut taken = HashSet::new();
            for l in e.literals() {
                let cim = names::short(l.iri()).to_owned();
                let name = safe(&cim, &literal_words);
                if !taken.insert(name.clone()) {
                    return Err(Error::Collision(format!(
                        "{}: two literals give {name}",
                        e.iri()
                    )));
                }
                literals.push((cim, name, doc(l.documentation())));
            }
            enum_pos.insert(e.id(), enums.len());
            enums.push(Enum {
                iri: e.iri().to_owned(),
                name: safe(e.local_name(), &class_words),
                literals,
                doc: doc(e.documentation()),
            });
        }
        // property names: snake case of the short name; where a class sees two properties with the same
        // name from different namespaces, both get their namespace prefix
        let mut prefixed: HashSet<PropertyId> = HashSet::new();
        for c in &order {
            let mut by_name: HashMap<String, Vec<PropertyId>> = HashMap::new();
            for (p, iri) in names::properties(set.class(*c)) {
                by_name.entry(snake(names::short(iri))).or_default().push(p);
            }
            for (_, ps) in by_name {
                if ps.len() > 1 {
                    prefixed.extend(ps);
                }
            }
        }
        let base_name = |p: PropertyId| {
            let iri = names::iri(set, p);
            let short = names::short(iri);
            // Java keeps a CIM name that is already a member name, such as `mRID`, rather than
            // going through snake case (`mRid`)
            let own = matches!(style.0, Lang::Java)
                && short.starts_with(|c: char| c.is_ascii_lowercase())
                && short.chars().all(|c| c.is_ascii_alphanumeric());
            if own {
                let n = match prefixed.contains(&p) {
                    true => format!("{}{}", camel(&prefix_of(iri)), upper_first(short)),
                    false => short.to_owned(),
                };
                return safe(&n, &members);
            }
            let n = snake(short);
            let n = match prefixed.contains(&p) {
                true => format!("{}_{n}", prefix_of(iri)),
                false => n,
            };
            safe(&style.member(&n), &members)
        };
        // a name that is a helper of another property in a class (`has_version` next to `version`)
        // gets a trailing underscore
        let mut helper_clash: HashSet<PropertyId> = HashSet::new();
        for c in &order {
            let all: Vec<(PropertyId, String)> = names::properties(set.class(*c))
                .map(|(p, _)| (p, base_name(p)))
                .collect();
            let taken: HashSet<String> = all.iter().flat_map(|(_, n)| style.helpers(n)).collect();
            helper_clash.extend(
                all.iter()
                    .filter(|(_, n)| taken.contains(n))
                    .map(|(p, _)| *p),
            );
        }
        let property_name = |p: PropertyId| match helper_clash.contains(&p) {
            true => format!("{}_", base_name(p)),
            false => base_name(p),
        };
        let mut classes = vec![];
        let mut dataset_names: HashSet<String> =
            style.dataset().iter().map(|s| (*s).to_owned()).collect();
        for c in &order {
            let class = set.class(*c);
            let name = class_name(*c);
            let attrs = class.own_attributes().map(|a| {
                let (kind, check) = match a.datatype() {
                    Datatype::Primitive(p) => (
                        match p {
                            Primitive::Float | Primitive::Decimal => AttrKind::Float,
                            Primitive::Integer => AttrKind::Integer,
                            Primitive::Boolean => AttrKind::Boolean,
                            _ => AttrKind::Text,
                        },
                        format!("{p:?}"),
                    ),
                    Datatype::Enumeration(e) => (
                        AttrKind::Enum(enum_pos[&e]),
                        set.enumeration(e).local_name().to_owned(),
                    ),
                    Datatype::Compound(k) => {
                        (AttrKind::Compound, set.class(k).local_name().to_owned())
                    }
                };
                Attr {
                    iri: a.iri().to_owned(),
                    name: property_name(PropertyId::Attribute(a.id())),
                    kind,
                    doc: doc(a.documentation()),
                    unit: cimhare::binding::unit(set, PropertyId::Attribute(a.id())),
                    check,
                }
            });
            let ends = class.own_ends().map(|e| End {
                iri: e.iri().to_owned(),
                name: property_name(PropertyId::End(e.id())),
                target: position.get(&e.target_class().id()).copied(),
                many: names::is_many(set, e.id()),
                doc: doc(e.documentation()),
                check: e.target_class().local_name().to_owned(),
            });
            // not the names of the methods that all datasets have
            let safe = |n: &str| safe(&safe(&style.member(n), &members), style.dataset());
            let singular = safe(&snake(&name));
            let plural = safe(&plural(&snake(&name)));
            for n in [&singular, &plural] {
                if !dataset_names.insert(n.clone()) {
                    return Err(Error::Collision(format!(
                        "{}: the dataset already has {n}",
                        class.iri()
                    )));
                }
            }
            // headers are written by cimhare, not created as objects
            let header = [
                "http://iec.ch/TC57/61970-552/ModelDescription/1#",
                "http://www.w3.org/ns/dcat#",
            ]
            .iter()
            .any(|ns| class.iri().starts_with(ns));
            let definers: Vec<_> = set
                .profiles()
                .filter(|p| !header && p.defines(*c))
                .collect();
            let create = (!definers.is_empty()).then(|| match lang {
                Lang::Python => format!("create_{}", snake(&name)),
                Lang::Java => format!("create{}", upper_first(&name)),
            });
            if let Some(n) = &create
                && !dataset_names.insert(n.clone())
            {
                return Err(Error::Collision(format!(
                    "{}: the dataset already has {n}",
                    class.iri()
                )));
            }
            let mrid = class
                .all_attributes()
                .find(|a| names::local(a.iri()) == "IdentifiedObject.mRID")
                .filter(|a| {
                    let property = PropertyId::Attribute(a.id());
                    definers
                        .iter()
                        .any(|p| p.multiplicity(property).is_some_and(|m| m.min > 0))
                })
                .map(|a| a.iri().to_owned());
            let supers = class
                .superclasses()
                .filter_map(|s| position.get(&s.id()).copied());
            classes.push(Class {
                iri: class.iri().to_owned(),
                name,
                plural,
                singular,
                create,
                mrid,
                supers: supers.collect(),
                doc: doc(class.documentation()),
                attrs: attrs.collect(),
                ends: ends.collect(),
            });
        }
        let mut profiles: Vec<Keyword> = vec![];
        for p in set.profiles() {
            // others cannot be found by keyword either
            let Some(keyword) = p.keyword() else { continue };
            if set.profiles_by_keyword(keyword).count() > 1 {
                continue;
            }
            let name = safe(keyword, &literal_words);
            if profiles.iter().any(|other| other.name == name) {
                return Err(Error::Collision(format!(
                    "two profile keywords give {name}"
                )));
            }
            let uri = p.uris().next().map(|u| format!(", {u}"));
            profiles.push(Keyword {
                keyword: keyword.to_owned(),
                name,
                doc: format!("{}{}.", p.title(), uri.unwrap_or_default()),
            });
        }
        profiles.sort_by(|a, b| a.name.cmp(&b.name));
        let model = Model {
            classes,
            enums,
            profiles,
            lang,
        };
        model.check_members()?;
        Ok(model)
    }

    /// Every member a class gets, its own and inherited, must have its own name.
    fn check_members(&self) -> Result<(), Error> {
        let mut names_of: Vec<HashMap<String, String>> = vec![];
        for c in &self.classes {
            let mut names: HashMap<String, String> = HashMap::new();
            for s in &c.supers {
                for (n, iri) in &names_of[*s] {
                    names.insert(n.clone(), iri.clone());
                }
            }
            let own = c
                .attrs
                .iter()
                .map(|a| (&a.name, &a.iri))
                .chain(c.ends.iter().map(|e| (&e.name, &e.iri)));
            for (name, iri) in own {
                let helpers = Style(self.lang).helpers(name);
                for n in std::iter::once(name.clone()).chain(helpers) {
                    if let Some(other) = names.insert(n.clone(), iri.clone())
                        && other != *iri
                    {
                        return Err(Error::Collision(format!(
                            "{}: {n} is for {other} and {iri}",
                            c.iri
                        )));
                    }
                }
            }
            names_of.push(names);
        }
        // one file per class or enumeration: names must differ also ignoring case, as on Windows and macOS
        if self.lang == Lang::Java {
            // classes and enumerations are in two directories
            let mut seen: HashMap<(bool, String), &str> = HashMap::new();
            let all = self
                .classes
                .iter()
                .map(|c| (false, &c.name, &c.iri))
                .chain(self.enums.iter().map(|e| (true, &e.name, &e.iri)));
            for (is_enum, name, iri) in all {
                if let Some(other) = seen.insert((is_enum, name.to_lowercase()), iri) {
                    return Err(Error::Collision(format!(
                        "{other} and {iri} give files that differ only by case"
                    )));
                }
            }
        }
        Ok(())
    }
}
