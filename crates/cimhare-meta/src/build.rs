// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Merges the files of a profile set, and checks that they agree.

use crate::model::{
    AttrData, ClassData, Element, EndData, EnumData, LiteralData, ProfileSet, UnitData,
};
use crate::profile::{ClassUsage, ProfileData, ResourceData, ROLES};
use crate::rdfs::ProfResource;
use crate::rdfs::{local_name, File, Subject};
use crate::ResourceId;
use crate::{
    AttrId, ClassId, Datatype, Diagnostic, DiagnosticKind, EndId, EnumId, Error, Multiplicity,
    Primitive, ProfileId, PropertyId, SourceLocation,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A subject merged over all files.
struct Merged {
    at: SourceLocation,
    order: (usize, usize),
    stereotypes: Vec<String>,
    comment: Option<String>,
    supers: Vec<String>,
    domains: Vec<String>,
    datatype: Option<String>,
    range: Option<String>,
    inverse: Option<String>,
    used: Option<bool>,
    fixed: Option<String>,
    default: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Class,
    Compound,
    Enumeration,
    Primitive,
    CimDatatype,
}

impl Merged {
    fn kind(&self) -> Kind {
        let is = |s: &str| self.stereotypes.iter().any(|x| x == s);
        if is("enumeration") {
            Kind::Enumeration
        } else if is("Primitive") || is("ConstrainedPrimitive") {
            Kind::Primitive
        } else if is("CIMDatatype") {
            Kind::CimDatatype
        } else if is("Compound") {
            Kind::Compound
        } else {
            Kind::Class
        }
    }
    fn element(&self, iri: &str) -> Element {
        // stereotypes with a meaning of their own in this crate
        const KNOWN: [&str; 8] = [
            "attribute",
            "concrete",
            "abstract",
            "Description",
            "Compound",
            "enumeration",
            "enum",
            "ofAggregate",
        ];
        Element {
            iri: iri.into(),
            documentation: self.comment.clone(),
            source: self.at.clone(),
            stereotypes: self
                .stereotypes
                .iter()
                .filter(|s| !KNOWN.contains(&s.as_str()))
                .cloned()
                .collect(),
        }
    }
}

struct Diags(Vec<Diagnostic>);
impl Diags {
    fn add(&mut self, kind: DiagnosticKind, iri: &str, at: &SourceLocation, message: String) {
        self.0.push(Diagnostic {
            kind,
            iri: iri.into(),
            message,
            location: at.clone(),
        });
    }
}

/// Keeps the first value; a different second one is an error.
fn structural(
    slot: &mut Option<String>,
    new: &Option<String>,
    what: &str,
    iri: &str,
    first: &SourceLocation,
    second: SourceLocation,
) -> Result<(), Error> {
    match (&slot, new) {
        (Some(a), Some(b)) if a != b => Err(Error::Conflict {
            iri: iri.into(),
            first: first.clone(),
            second,
            message: format!("{what} is {a} or {b}"),
        }),
        (None, Some(b)) => {
            *slot = Some(b.clone());
            Ok(())
        }
        _ => Ok(()),
    }
}

fn merge<'a>(
    files: &'a [File],
    keep: impl Fn(&'a str, &'a Subject) -> bool,
    diags: &mut Diags,
) -> Result<BTreeMap<&'a str, Merged>, Error> {
    let mut out: BTreeMap<&str, Merged> = BTreeMap::new();
    for (fi, f) in files.iter().enumerate() {
        for (iri, s) in f.subjects.iter().filter(|(i, s)| keep(i, s)) {
            let m = out.entry(iri).or_insert_with(|| Merged {
                at: f.at(s),
                order: (fi, s.order),
                stereotypes: vec![],
                comment: None,
                supers: vec![],
                domains: vec![],
                datatype: None,
                range: None,
                inverse: None,
                used: None,
                fixed: None,
                default: None,
            });
            for x in &s.stereotypes {
                if !m.stereotypes.contains(x) {
                    m.stereotypes.push(x.clone());
                }
            }
            m.comment = m.comment.take().or_else(|| s.comment.clone());
            let first = m.at.clone();
            for (slot, new, what) in [
                (&mut m.supers, &s.supers, "superclass"),
                (&mut m.domains, &s.domains, "domain"),
            ] {
                if slot.is_empty() {
                    slot.clone_from(new);
                } else if !new.is_empty() && slot != new {
                    return Err(Error::Conflict {
                        iri: (*iri).clone(),
                        first,
                        second: f.at(s),
                        message: format!("{what} is {} or {}", slot.join(", "), new.join(", ")),
                    });
                }
            }
            structural(
                &mut m.datatype,
                &s.datatype,
                "datatype",
                iri,
                &first,
                f.at(s),
            )?;
            structural(&mut m.range, &s.range, "range", iri, &first, f.at(s))?;
            structural(&mut m.inverse, &s.inverse, "inverse", iri, &first, f.at(s))?;
            m.used = match (m.used, s.used) {
                (Some(a), Some(b)) if a != b => {
                    return Err(Error::Conflict {
                        iri: (*iri).clone(),
                        first,
                        second: f.at(s),
                        message: "one profile exchanges this end, another its inverse".into(),
                    })
                }
                (a, b) => a.or(b),
            };
            for (slot, new, what) in [
                (&mut m.fixed, &s.fixed, "fixed value"),
                (&mut m.default, &s.default, "default value"),
            ] {
                match (&slot, new) {
                    (Some(a), Some(b)) if a != b => diags.add(
                        DiagnosticKind::ConflictingDetail,
                        iri,
                        &f.at(s),
                        format!(
                            "{what} is {b:?}, but {a:?} in {}; the first is kept",
                            first.source
                        ),
                    ),
                    (None, Some(b)) => *slot = Some(b.clone()),
                    _ => {}
                }
            }
        }
    }
    Ok(out)
}

fn primitive(name: &str) -> Option<Primitive> {
    Some(match name {
        "String" | "StringFixedLanguage" | "UUID" | "Version" | "Language" => Primitive::String,
        "LangString" => Primitive::LangString,
        "Float" => Primitive::Float,
        "Decimal" => Primitive::Decimal,
        "Integer" => Primitive::Integer,
        "Boolean" => Primitive::Boolean,
        "DateTime" | "DateTimeStamp" => Primitive::DateTime,
        "Date" => Primitive::Date,
        "Time" => Primitive::Time,
        "Duration" => Primitive::Duration,
        "MonthDay" => Primitive::MonthDay,
        "IRI" | "URI" | "URL" | "StringIRI" => Primitive::Iri,
        _ => return None,
    })
}

/// One half of an association before ids are assigned.
struct Half<'a> {
    iri: String,
    prop: Option<&'a Merged>,
    from: String,
    to: String,
}

pub(crate) fn build(name: &str, files: &[File]) -> Result<(ProfileSet, Vec<Diagnostic>), Error> {
    let mut diags = Diags(vec![]);
    let mut classes = merge(files, |_, s| s.is_class(), &mut diags)?;
    let props = merge(files, |_, s| s.is_property(), &mut diags)?;

    // classes that are mentioned but never defined
    let mut undefined: BTreeMap<&str, SourceLocation> = BTreeMap::new();
    for f in files {
        for s in f
            .subjects
            .values()
            .filter(|s| s.is_class() || s.is_property())
        {
            for r in s.supers.iter().chain(&s.domains).chain(&s.range) {
                if !classes.contains_key(r.as_str()) {
                    undefined.entry(r).or_insert_with(|| f.at(s));
                }
            }
        }
    }
    for (iri, at) in undefined {
        diags.add(
            DiagnosticKind::UndefinedClass,
            iri,
            &at,
            "class is used but not defined; an empty class is created".into(),
        );
        classes.insert(
            iri,
            Merged {
                at,
                order: (usize::MAX, 0),
                stereotypes: vec![],
                comment: None,
                supers: vec![],
                domains: vec![],
                datatype: None,
                range: None,
                inverse: None,
                used: None,
                fixed: None,
                default: None,
            },
        );
    }

    // ids follow IRI order, so they do not depend on file order
    let kinds: HashMap<&str, Kind> = classes.iter().map(|(i, m)| (*i, m.kind())).collect();
    let of_kind = |ks: &'static [Kind]| classes.iter().filter(move |(_, m)| ks.contains(&m.kind()));
    let class_ids: HashMap<&str, ClassId> = of_kind(&[Kind::Class, Kind::Compound])
        .zip(0..)
        .map(|((i, _), n)| (*i, ClassId(n)))
        .collect();
    let enum_ids: HashMap<&str, EnumId> = of_kind(&[Kind::Enumeration])
        .zip(0..)
        .map(|((i, _), n)| (*i, EnumId(n)))
        .collect();

    let mut set = ProfileSet {
        name: name.into(),
        ..ProfileSet::default()
    };
    for (iri, m) in of_kind(&[Kind::Class, Kind::Compound]) {
        set.classes.push(ClassData {
            element: m.element(iri),
            supers: m
                .supers
                .iter()
                .filter_map(|s| class_ids.get(s.as_str()).copied())
                .collect(),
            compound: m.kind() == Kind::Compound,
            ..ClassData::default()
        });
    }
    ancestors(&mut set, &mut diags);

    // enum literals are subjects typed with an enumeration
    let literals = merge(
        files,
        |_, s| s.types.iter().any(|t| enum_ids.contains_key(t.as_str())),
        &mut diags,
    )?;
    let owner: HashMap<&str, EnumId> = files
        .iter()
        .flat_map(|f| &f.subjects)
        .flat_map(|(i, s)| s.types.iter().map(move |t| (i, t)))
        .filter_map(|(i, t)| Some((i.as_str(), *enum_ids.get(t.as_str())?)))
        .collect();
    let mut by_enum: Vec<Vec<(&str, &Merged)>> = vec![vec![]; enum_ids.len()];
    for (iri, m) in &literals {
        if let Some(e) = owner.get(iri) {
            by_enum[e.0 as usize].push((iri, m));
        }
    }
    for ((iri, m), mut lits) in of_kind(&[Kind::Enumeration]).zip(by_enum) {
        let id = enum_ids[iri];
        let start = set.literals.len();
        lits.sort_by_key(|(_, m)| m.order);
        for (i, m) in lits {
            set.literals.push(LiteralData {
                element: m.element(i),
                enumeration: id,
            });
        }
        set.enums.push(EnumData {
            element: m.element(iri),
            literals: start..set.literals.len(),
        });
    }

    // attributes and association ends
    let mut halves: BTreeMap<&str, Half> = BTreeMap::new();
    for (iri, m) in &props {
        // `Resistance.value` and the like describe a datatype, they are not attributes of objects
        if m.domains.iter().any(|d| {
            matches!(
                kinds.get(d.as_str()),
                Some(Kind::Primitive | Kind::CimDatatype | Kind::Enumeration)
            )
        }) {
            continue;
        }
        let mut domains: Vec<ClassId> = m
            .domains
            .iter()
            .filter_map(|d| class_ids.get(d.as_str()).copied())
            .collect();
        if domains.is_empty() {
            let guess = iri.rsplit_once('.').and_then(|(c, _)| class_ids.get(c));
            let Some(&c) = guess else {
                diags.add(
                    DiagnosticKind::MissingDomain,
                    iri,
                    &m.at,
                    "property has no domain and its name does not give a class; it is ignored"
                        .into(),
                );
                continue;
            };
            diags.add(
                DiagnosticKind::MissingDomain,
                iri,
                &m.at,
                "property has no domain; the class is taken from its name".into(),
            );
            domains.push(c);
        }
        let ty = m.datatype.as_deref().or(m.range.as_deref());
        match (ty.and_then(|t| kinds.get(t)), ty) {
            (Some(Kind::Class), Some(to)) => {
                let from = set.classes[domains[0].0 as usize].element.iri.clone();
                halves.insert(
                    iri,
                    Half {
                        iri: (*iri).to_owned(),
                        prop: Some(m),
                        from,
                        to: to.to_owned(),
                    },
                );
            }
            (kind, ty) => {
                let (datatype, unit) = datatype(
                    iri,
                    m,
                    kind.copied(),
                    ty,
                    &props,
                    &class_ids,
                    &enum_ids,
                    &mut diags,
                );
                let id = AttrId(id(set.attrs.len()));
                for d in &domains {
                    set.classes[d.0 as usize].attrs.push(id);
                }
                set.attrs.push(AttrData {
                    element: m.element(iri),
                    domain: domains[0],
                    datatype,
                    unit,
                    fixed: m.fixed.clone(),
                    default: m.default.clone(),
                });
            }
        }
    }
    associations(&mut set, halves, &class_ids, &mut diags);
    set.index();
    profiles(&mut set, files, &mut diags);
    namespaces(&mut set, files);
    Ok((set, diags.0))
}

/// Counts stay far below `u32::MAX`: each element takes many bytes of source text.
pub(crate) fn id(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[allow(clippy::too_many_arguments)]
fn datatype(
    iri: &str,
    m: &Merged,
    kind: Option<Kind>,
    ty: Option<&str>,
    props: &BTreeMap<&str, Merged>,
    class_ids: &HashMap<&str, ClassId>,
    enum_ids: &HashMap<&str, EnumId>,
    diags: &mut Diags,
) -> (Datatype, Option<UnitData>) {
    let mut unit = None;
    let mut prim = ty;
    match (kind, ty) {
        (Some(Kind::Enumeration), Some(t)) => {
            if let Some(&e) = enum_ids.get(t) {
                return (Datatype::Enumeration(e), None);
            }
        }
        (Some(Kind::Compound), Some(t)) => {
            if let Some(&c) = class_ids.get(t) {
                return (Datatype::Compound(c), None);
            }
        }
        (Some(Kind::CimDatatype), Some(t)) => {
            let part = |p: &str| props.get(format!("{t}.{p}").as_str());
            unit = Some(UnitData {
                symbol: part("unit").and_then(|u| u.fixed.clone()),
                multiplier: part("multiplier").and_then(|u| u.fixed.clone()),
            });
            prim = part("value").and_then(|v| v.datatype.as_deref());
        }
        _ => {}
    }
    let p = prim
        .and_then(|p| primitive(local_name(p)))
        .unwrap_or_else(|| {
            diags.add(
                DiagnosticKind::UnknownPrimitive,
                iri,
                &m.at,
                format!(
                    "type {} is not known; values are handled as text",
                    prim.or(ty).unwrap_or("(none)")
                ),
            );
            Primitive::Other
        });
    (Datatype::Primitive(p), unit)
}

/// Fills ancestor lists and bit sets; breaks inheritance cycles.
fn ancestors(set: &mut ProfileSet, diags: &mut Diags) {
    let n = set.classes.len();
    for c in 0..n {
        let mut order: Vec<ClassId> = vec![];
        let mut next = set.classes[c].supers.clone();
        while !next.is_empty() {
            let mut further = vec![];
            for s in next {
                if s.0 as usize == c {
                    let e = &set.classes[c].element;
                    diags.add(
                        DiagnosticKind::ConflictingDetail,
                        &e.iri,
                        &e.source,
                        "class inherits from itself; the cycle is ignored".into(),
                    );
                } else if !order.contains(&s) {
                    order.push(s);
                    further.extend(&set.classes[s.0 as usize].supers);
                }
            }
            next = further;
        }
        let mut bits = vec![0u64; n.div_ceil(64)];
        for i in order.iter().map(|a| a.0 as usize).chain([c]) {
            bits[i / 64] |= 1 << (i % 64);
        }
        for s in set.classes[c].supers.clone() {
            set.classes[s.0 as usize].subs.push(ClassId(id(c)));
        }
        set.classes[c].ancestors = order;
        set.classes[c].is_a = bits;
    }
}

/// Pairs inverse ends. The two ends of association `n` get the ids `2n` and `2n + 1`, in IRI order.
fn associations(
    set: &mut ProfileSet,
    halves: BTreeMap<&str, Half>,
    class_ids: &HashMap<&str, ClassId>,
    diags: &mut Diags,
) {
    let names = |h: &Half, iri: &str| h.prop.and_then(|p| p.inverse.as_deref()) == Some(iri);
    let fits = |h: &Half, p: &Half| h.from == p.to && h.to == p.from && h.iri != p.iri;
    let mut partners: BTreeMap<&str, &str> = BTreeMap::new();
    for (a, h) in &halves {
        let Some((b, p)) = h
            .prop
            .and_then(|p| halves.get_key_value(p.inverse.as_deref()?))
        else {
            continue;
        };
        if names(p, a) && fits(h, p) {
            partners.insert(a, b);
        }
    }
    // then ends where only one side names the other
    for (a, h) in &halves {
        let Some((b, p)) = h
            .prop
            .and_then(|p| halves.get_key_value(p.inverse.as_deref()?))
        else {
            continue;
        };
        if fits(h, p) && !partners.contains_key(a) && !partners.contains_key(b) {
            partners.insert(a, b);
            partners.insert(b, a);
            if let Some(m) = p.prop {
                let says = m.inverse.as_deref().unwrap_or("nothing");
                diags.add(
                    DiagnosticKind::MissingInverse,
                    b,
                    &m.at,
                    format!("names {says} as its inverse, but {a} names this end; they are paired"),
                );
            }
        }
    }
    let mut taken: BTreeSet<String> = set.attrs.iter().map(|a| a.element.iri.clone()).collect();
    taken.extend(halves.keys().map(|i| (*i).to_owned()));
    let mut done: BTreeSet<&str> = BTreeSet::new();
    for (iri, h) in &halves {
        if done.contains(iri) {
            continue;
        }
        let Some(m) = h.prop else { continue };
        let invented;
        let other = match partners.get(iri).and_then(|i| halves.get(i)) {
            Some(p) => {
                done.insert(&p.iri);
                p
            }
            None => {
                let mut i = m
                    .inverse
                    .clone()
                    .unwrap_or_else(|| format!("{iri}.inverse"));
                if taken.contains(&i) {
                    i = format!("{iri}.inverse");
                }
                while !taken.insert(i.clone()) {
                    i.push('_');
                }
                diags.add(
                    DiagnosticKind::MissingInverse,
                    iri,
                    &m.at,
                    format!("no end is defined as its inverse; {i} is created"),
                );
                invented = Half {
                    iri: i,
                    prop: None,
                    from: h.to.clone(),
                    to: h.from.clone(),
                };
                &invented
            }
        };
        let (a, b) = if h.iri < other.iri {
            (h, other)
        } else {
            (other, h)
        };
        let used = |h: &Half| h.prop.and_then(|p| p.used).unwrap_or(false);
        let first = match (used(a), used(b)) {
            (true, false) => true,
            (false, true) => false,
            (both, _) => {
                diags.add(
                    DiagnosticKind::AmbiguousExchangedEnd,
                    iri,
                    &m.at,
                    format!(
                        "{} of {} and {} marked as exchanged; {} is used",
                        if both { "both" } else { "neither" },
                        a.iri,
                        b.iri,
                        a.iri
                    ),
                );
                true
            }
        };
        for (h, exchanged) in [(a, first), (b, !first)] {
            let (Some(&from), Some(&to)) =
                (class_ids.get(h.from.as_str()), class_ids.get(h.to.as_str()))
            else {
                continue;
            };
            set.classes[from.0 as usize]
                .ends
                .push(EndId(id(set.ends.len())));
            set.ends.push(EndData {
                element: h.prop.map_or_else(
                    || Element {
                        iri: h.iri.clone(),
                        documentation: None,
                        source: m.at.clone(),
                        stereotypes: vec![],
                    },
                    |p| p.element(&h.iri),
                ),
                from,
                to,
                exchanged,
                aggregate: h
                    .prop
                    .is_some_and(|p| p.stereotypes.iter().any(|s| s == "ofAggregate")),
            });
        }
    }
}

/// Files that share a profile URI are variants of one profile (CGMES 2.4.15 has four for EQ).
fn profiles(set: &mut ProfileSet, files: &[File], diags: &mut Diags) {
    // the profile each RDFS file went into, by file name, for PROF artifacts
    let mut rdfs_files: Vec<(String, usize)> = vec![];
    for f in files.iter().filter(|f| f.prof.is_empty()) {
        let h = &f.header;
        let at = set
            .profiles
            .iter()
            .position(|p| p.uris.iter().any(|u| h.uris.contains(u)))
            .unwrap_or_else(|| {
                set.profiles.push(ProfileData {
                    keyword: h.keyword.clone(),
                    title: h.title.clone().unwrap_or_else(|| {
                        f.name
                            .rsplit(['/', '\\'])
                            .next()
                            .unwrap_or("")
                            .trim_end_matches(".rdf")
                            .to_owned()
                    }),
                    version: h.version.clone(),
                    identifier: h.identifier.clone(),
                    description: h.description.clone(),
                    prior_version: h.prior_version.clone(),
                    fields: h.fields.clone(),
                    ..ProfileData::default()
                });
                set.profiles.len() - 1
            });
        rdfs_files.push((file_name(&f.name), at));
        let p = &mut set.profiles[at];
        for u in &h.uris {
            if !p.uris.contains(u) {
                p.uris.push(u.clone());
            }
        }

        for (iri, s) in &f.subjects {
            if let Some(&c) = set.class_index.get(iri.as_str()) {
                let usage = if s.is("Description") {
                    ClassUsage::Extended
                } else if s.is("concrete") {
                    ClassUsage::Concrete
                } else {
                    ClassUsage::Abstract
                };
                p.classes
                    .entry(c)
                    .and_modify(|u| *u = (*u).min(usage))
                    .or_insert(usage);
            }
            let (Some(&prop), Some(m)) = (set.property_index.get(iri.as_str()), s.multiplicity)
            else {
                continue;
            };
            let slot = p.multiplicity.entry(prop).or_insert(m);
            if *slot != m {
                let wide = Multiplicity {
                    min: slot.min.min(m.min),
                    max: slot.max.zip(m.max).map(|(a, b)| a.max(b)),
                };
                diags.add(
                    DiagnosticKind::ConflictingDetail,
                    iri,
                    &f.at(s),
                    "files of one profile disagree on multiplicity; the widest is used".into(),
                );
                *slot = wide;
            }
        }
    }
    prof(set, files, &rdfs_files, diags);
    // dependencies: who defines the objects this profile extends or points to
    let defines = |p: &ProfileData, c: ClassId| {
        p.classes
            .iter()
            .any(|(k, u)| *u == ClassUsage::Concrete && set.class(*k).is_a(c))
    };
    let deps: Vec<Vec<ProfileId>> = set
        .profiles
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let extended = p
                .classes
                .iter()
                .filter(|(_, u)| **u == ClassUsage::Extended)
                .map(|(c, _)| *c);
            let targets = p.multiplicity.keys().filter_map(|k| match k {
                PropertyId::End(e) if set.ends[e.0 as usize].exchanged => {
                    Some(set.ends[e.0 as usize].to)
                }
                _ => None,
            });
            let needed: BTreeSet<ClassId> = extended
                .chain(targets)
                .filter(|c| !defines(p, *c))
                .collect();
            let others = set
                .profiles
                .iter()
                .enumerate()
                .filter(|(j, q)| *j != i && needed.iter().any(|c| defines(q, *c)));
            others.map(|(j, _)| ProfileId(id(j))).collect()
        })
        .collect();
    for (p, d) in set.profiles.iter_mut().zip(deps) {
        p.dependencies = d;
    }
}

/// Profiles described with PROF: each takes over the profile of its vocabulary, or is a profile
/// without classes if that vocabulary is not loaded.
fn file_name(n: &str) -> String {
    n.rsplit(['/', '\\']).next().unwrap_or(n).to_owned()
}

fn prof(set: &mut ProfileSet, files: &[File], rdfs_files: &[(String, usize)], diags: &mut Diags) {
    let vocabulary = format!("{ROLES}vocabulary");
    // resources described in any PROF file, by IRI; the first description wins
    let mut described: BTreeMap<&str, &ProfResource> = BTreeMap::new();
    for r in files.iter().flat_map(|f| &f.resources) {
        described.entry(&r.iri).or_insert(r);
    }
    let mut ids: BTreeMap<String, ResourceId> = BTreeMap::new();
    let mut taken: BTreeMap<usize, String> = BTreeMap::new();
    // the profiles that RDFS files give, before any PROF one is added
    let from_rdfs = set.profiles.len();
    for f in files {
        for pp in &f.prof {
            let h = &pp.header;
            let at = SourceLocation {
                source: f.name.clone(),
                line: 1,
            };
            let name = h.uris.first().cloned().unwrap_or_default();
            let mut resources = vec![];
            let mut vocabs = vec![];
            for iri in &pp.resources {
                let r = *ids.entry(iri.clone()).or_insert_with(|| {
                    let data = described.get(iri.as_str()).map_or_else(
                        || ResourceData {
                            iri: iri.clone(),
                            ..ResourceData::default()
                        },
                        |d| ResourceData {
                            iri: d.iri.clone(),
                            role: d.role.clone(),
                            artifacts: d.artifacts.clone(),
                            format: d.format.clone(),
                            conforms_to: d.conforms_to.clone(),
                            label: d.label.clone(),
                            description: d.description.clone(),
                        },
                    );
                    set.resources.push(data);
                    ResourceId(id(set.resources.len() - 1))
                });
                if set.resources[r.0 as usize].role.as_deref() == Some(vocabulary.as_str()) {
                    vocabs.push(r);
                }
                resources.push(r);
            }
            // the loaded profile of this vocabulary: named as the vocabulary (NC), named as the
            // profile (CGMES 3.0), or read from the vocabulary's file
            let named = |iri: &str| {
                set.profiles[..from_rdfs]
                    .iter()
                    .position(|p| p.uris.iter().any(|u| u == iri))
            };
            let vocs: Vec<&ResourceData> = vocabs
                .iter()
                .map(|r| &set.resources[r.0 as usize])
                .collect();
            let loaded = vocs
                .iter()
                .find_map(|v| named(&v.iri))
                .or_else(|| (!vocs.is_empty()).then(|| named(&name)).flatten())
                .or_else(|| {
                    let artifacts = vocs
                        .iter()
                        .flat_map(|v| v.artifacts.iter().map(|a| file_name(a)));
                    artifacts
                        .into_iter()
                        .find_map(|a| rdfs_files.iter().find(|(f, _)| *f == a).map(|(_, i)| *i))
                });
            let at_profile = match loaded {
                Some(i) if taken.contains_key(&i) => {
                    diags.add(
                        DiagnosticKind::ConflictingDetail,
                        &name,
                        &at,
                        format!(
                            "{} already describes this vocabulary; this profile has no classes",
                            taken[&i]
                        ),
                    );
                    None
                }
                other => other,
            };
            let p = match at_profile {
                Some(i) => {
                    taken.insert(i, name.clone());
                    let p = &mut set.profiles[i];
                    if let (Some(a), Some(b)) = (&p.keyword, &h.keyword) {
                        if a != b {
                            diags.add(
                                DiagnosticKind::ConflictingDetail,
                                &name,
                                &at,
                                format!("the RDFS gives keyword {a}, PROF {b}; PROF is used"),
                            );
                        }
                    }
                    p.vocabularies = vocabs;
                    i
                }
                None => {
                    set.profiles.push(ProfileData::default());
                    set.profiles.len() - 1
                }
            };
            let p = &mut set.profiles[p];
            // PROF's name first; the RDFS ones stay, as data may use them: CGMES 2.4.15 EQ files
            // name EquipmentOperation and EquipmentShortCircuit, which its PROF does not
            let rdfs = std::mem::replace(&mut p.uris, h.uris.clone());
            for u in rdfs {
                if !p.uris.contains(&u) {
                    p.uris.push(u);
                }
            }
            p.keyword = h.keyword.clone().or(p.keyword.take());
            if let Some(t) = &h.title {
                p.title = t.clone();
            }
            p.version = h.version.clone().or(p.version.take());
            p.identifier = h.identifier.clone();
            p.description = h.description.clone();
            p.prior_version = h.prior_version.clone();
            p.fields = h.fields.clone();
            p.resources = resources;
        }
    }
    // without PROF, the vocabulary is the RDFS itself, under the profile's name
    for i in (0..from_rdfs).filter(|i| !taken.contains_key(i)) {
        let r = ResourceId(id(set.resources.len()));
        let p = &mut set.profiles[i];
        set.resources.push(ResourceData {
            iri: p.uris.first().cloned().unwrap_or_default(),
            role: Some(vocabulary.clone()),
            label: Some(p.title.clone()),
            description: p.description.clone(),
            ..ResourceData::default()
        });
        p.vocabularies = vec![r];
        p.resources = vec![r];
    }
}

fn namespaces(set: &mut ProfileSet, files: &[File]) {
    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    for e in set.elements() {
        let ns = &e.iri[..e.iri.len() - local_name(&e.iri).len()];
        *used.entry(ns.to_owned()).or_default() += 1;
    }
    set.main_namespace = used
        .iter()
        .max_by_key(|(_, n)| **n)
        .map(|(k, _)| k.clone())
        .unwrap_or_default();
    let prefix = |ns: &str| {
        files
            .iter()
            .flat_map(|f| &f.prefixes)
            .find(|(_, n)| n == ns)
            .map(|(p, _)| p.clone())
    };
    set.namespaces = used
        .into_keys()
        .map(|ns| (prefix(&ns).unwrap_or_default(), ns))
        .collect();
}
