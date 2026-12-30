// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! From the statements of a file to the store: name lookup, checks and warnings. Independent of the
//! file format.

use crate::header::{DCATCIM, DM, Header};
use crate::write::OwnedValue;
use crate::{Mode, ReadError, ReadOptions, Warning, WarningKind};
use cimhare_meta::{
    AttrId, ClassId, Datatype, EndId, Primitive, ProfileSet, PropertyId, SourceLocation,
};
use cimhare_store::{InstanceBuilder, InstanceInfo, RowId, Spelling, Statement, StatementValue};
use hashbrown::HashMap;
use std::hash::Hasher;
use std::sync::Arc;

pub(crate) const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

/// Distinct IRIs of classes and properties in one file.
#[derive(Default, Clone)]
pub(crate) struct Names {
    ids: HashMap<String, Name>,
    iris: Vec<String>,
}
/// Index in [`Names`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Name(u32);

impl Names {
    pub fn add(&mut self, iri: &str) -> Name {
        if let Some(n) = self.ids.get(iri) {
            return *n;
        }
        let n = Name(self.iris.len() as u32);
        self.ids.insert(iri.into(), n);
        self.iris.push(iri.into());
        n
    }
    pub fn iri(&self, n: Name) -> &str {
        &self.iris[n.0 as usize]
    }
}

/// A resource in memory, for what cannot be streamed: the header, nested values, and objects that
/// give their class last.
#[derive(Debug, Default)]
pub(crate) struct Node {
    /// `None` if the file does not say.
    pub class: Option<Name>,
    pub id: Id,
    pub properties: Vec<Property>,
    pub line: u32,
}
#[derive(Debug)]
pub(crate) struct Property {
    pub name: Name,
    pub line: u32,
    pub value: NodeValue,
}
#[derive(Debug)]
pub(crate) enum NodeValue {
    Reference(String),
    Text {
        text: String,
        datatype: Option<String>,
        language: Option<String>,
    },
    Node(Node),
    /// A blank node that is not nested, as `_:label`.
    Local(String),
}
#[derive(Debug, Default, Clone)]
pub(crate) enum Id {
    #[default]
    None,
    /// As written, and how.
    Iri(String, Spelling),
    /// A label valid only in this file.
    Local(String),
}

/// What is known about a file before its objects.
#[derive(Default)]
pub(crate) struct Head {
    pub names: Names,
    pub prefixes: Vec<(String, String)>,
    pub base: Option<String>,
    pub header: Option<Node>,
    pub is_difference: bool,
    /// In TriG: the named graph that is the instance; `None` for the default graph.
    pub graph: Option<String>,
    /// Name of the instance, if not that of the file: a file with several graphs.
    pub name: Option<String>,
}

impl Id {
    /// Identifier of a model, so that `rdf:about` with it names the same.
    fn model(&self) -> &str {
        match self {
            Id::Iri(i, _) => i,
            _ => "",
        }
    }
}

impl Head {
    pub fn header(&self) -> Option<Header<'_>> {
        let h = self.header.as_ref()?;
        let id = h.id.model();
        Some(Header::new(
            id,
            h.properties
                .iter()
                .map(|p| header_statement(p, &self.names)),
        ))
    }
    /// The statements of the header, without the parts of a difference: an empty one looks like text.
    pub fn header_statements(&self) -> Vec<(String, OwnedValue)> {
        let all = self.header.iter().flat_map(|h| &h.properties);
        let all = all.map(|p| header_statement(p, &self.names));
        let is_part = |p: &str| {
            let name = p.strip_prefix(DM).or_else(|| p.strip_prefix(DCATCIM));
            name.is_some_and(|n| {
                n.starts_with("forwardDifference")
                    || n.starts_with("reverseDifference")
                    || n == "preconditions"
            })
        };
        all.filter(|s| !is_part(s.predicate))
            .filter_map(|s| Some((s.predicate.to_owned(), OwnedValue::of(&s.value)?)))
            .collect()
    }
    pub fn profiles(&self) -> Vec<&str> {
        self.header().map_or_else(Vec::new, |h| h.profiles)
    }
}

fn header_statement<'n>(p: &'n Property, names: &'n Names) -> Statement<'n> {
    let value = match &p.value {
        NodeValue::Reference(r) | NodeValue::Local(r) => StatementValue::Iri(r),
        NodeValue::Text {
            text,
            datatype,
            language,
        } => StatementValue::Text {
            text,
            datatype: datatype.as_deref(),
            language: language.as_deref(),
        },
        NodeValue::Node(n) => {
            let class = n.class.map(|c| type_statement(names.iri(c)));
            let inner = n.properties.iter().map(|p| header_statement(p, names));
            StatementValue::Nested(class.into_iter().chain(inner).collect())
        }
    };
    Statement {
        predicate: names.iri(p.name),
        value,
    }
}
pub(crate) const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
fn type_statement(class: &str) -> Statement<'_> {
    Statement {
        predicate: TYPE,
        value: StatementValue::Iri(class),
    }
}

/// Where values go: an object or a compound.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    row: RowId,
    class: Option<ClassId>,
}

/// What the profile set knows about a property name.
#[derive(Clone, Copy)]
enum Kind {
    /// `rdf:type`, after the first.
    Type,
    Attribute(AttrId, Datatype),
    End(EndId),
    Undeclared,
}
struct Known {
    kind: Kind,
    /// Class for which the property was last found to be right.
    fits: Option<ClassId>,
}

pub(crate) struct Fill<'a> {
    file: &'a str,
    set: &'a Arc<ProfileSet>,
    options: &'a ReadOptions,
    /// Namespaces to replace: as written, as in the profile set; see [`aliases`](crate::read).
    aliases: &'a [(String, String)],
    /// Which aliases the file used.
    used: Vec<bool>,
    builder: InstanceBuilder,
    /// Of a difference: the statements to remove, while `builder` has those to add.
    removed: Option<InstanceBuilder>,
    pub names: Names,
    /// The header was read before, and is not an object.
    pub has_header: bool,
    /// Class of the header.
    pub header_class: Option<Name>,
    known: Vec<Option<Known>>,
    classes: HashMap<Name, Option<ClassId>>,
    warnings: Vec<Warning>,
    /// Position in `warnings`.
    reported: HashMap<(WarningKind, u32), usize>,
    /// Form of the first reference: `urn:uuid:`, or `#`.
    urn: Option<bool>,
    base: Option<String>,
    model: String,
}

/// How an identifier departs from the standard. The text completes "identifiers …".
fn oddity(id: &str, spelling: Option<Spelling>) -> Option<(u32, &'static str)> {
    if let Some(r) = id.strip_prefix("urn:uuid:") {
        return if r.starts_with('_') {
            Some((0, "with an underscore after urn:uuid:"))
        } else if r.len() != 36 {
            Some((1, "with urn:uuid: that are not UUIDs"))
        } else {
            None
        };
    }
    match id.strip_prefix('#') {
        Some(_) if spelling == Some(Spelling::Id) => Some((6, "with # in rdf:ID")),
        Some(l) if !l.starts_with('_') => Some((2, "without an underscore")),
        Some(_) => None,
        None if spelling == Some(Spelling::Id) => {
            (!id.starts_with('_')).then_some((2, "without an underscore"))
        }
        None if id.rsplit_once('#').is_some_and(|(_, l)| l.starts_with('_')) => {
            Some((3, "with a full IRI before #_"))
        }
        None if !id.contains(':') => Some((4, "without #")),
        None => None,
    }
}
fn shorten(s: &str) -> String {
    let mut t: String = s.chars().take(200).collect();
    if t.len() < s.len() {
        t.push('…');
    }
    t
}

impl<'a> Fill<'a> {
    pub fn new(
        file: &'a str,
        head: Head,
        set: &'a Arc<ProfileSet>,
        options: &'a ReadOptions,
        aliases: &'a [(String, String)],
    ) -> Result<Self, ReadError> {
        let uris: Vec<String> = head.profiles().into_iter().map(str::to_owned).collect();
        let mut info = InstanceInfo {
            name: file.into(),
            ..InstanceInfo::default()
        };
        for p in uris.iter().filter_map(|u| set.profile_by_uri(u)) {
            if !info.profiles.contains(&p.id()) {
                info.profiles.push(p.id());
            }
        }
        info.prefixes = head.prefixes;
        info.base = head.base.clone();
        let builder = InstanceBuilder::new(Arc::clone(set), info);
        let mut f = Fill {
            file,
            set,
            options,
            aliases,
            used: vec![false; aliases.len()],
            builder,
            removed: None,
            names: head.names,
            has_header: head.header.is_some(),
            header_class: head.header.as_ref().and_then(|h| h.class),
            known: vec![],
            classes: HashMap::new(),
            warnings: vec![],
            reported: HashMap::new(),
            urn: None,
            base: head.base,
            model: String::new(),
        };
        let Some(h) = &head.header else {
            f.warn(WarningKind::NoHeader, 0, 1, || {
                "the file has no model header".into()
            })?;
            return Ok(f);
        };
        match &h.id {
            Id::Iri(i, spelling) => {
                f.model.clone_from(i);
                f.odd(i, Some(*spelling), h.line)?;
            }
            _ => f.warn(WarningKind::NoIdentifier, 0, h.line, || {
                "the model header has no identifier".into()
            })?,
        }
        f.builder.info_mut().model = Some(f.model.clone());
        for p in &h.properties {
            let s = header_statement(p, &f.names);
            f.builder.header(s.predicate, s.value);
        }
        for (i, u) in (0..).zip(&uris) {
            match set.profile_by_uri(u) {
                None => f.warn(WarningKind::UnknownProfile, i, h.line, || {
                    format!("{} has no profile {u}", set.name())
                })?,
                Some(p) if p.vocabularies().len() == 0 => {
                    f.warn(WarningKind::ProfileNotLoaded, i, h.line, || {
                        format!(
                            "{} describes profile {u}, but its vocabulary is not loaded",
                            set.name()
                        )
                    })?;
                }
                Some(_) => {}
            }
        }
        Ok(f)
    }

    /// Says that the file is a difference: objects without class are normal.
    pub fn start_difference(&mut self) {
        let info = InstanceInfo::default();
        self.removed = Some(InstanceBuilder::new(Arc::clone(self.set), info));
    }
    /// Changes between the statements to add, at first, and those to remove.
    pub fn swap(&mut self) {
        if let Some(r) = &mut self.removed {
            std::mem::swap(r, &mut self.builder);
        }
    }
    /// What to remove, and what to add.
    pub fn finish_difference(self) -> (InstanceBuilder, InstanceBuilder, Vec<Warning>) {
        let empty = || InstanceBuilder::new(Arc::clone(self.set), InstanceInfo::default());
        let removed = self.removed.unwrap_or_else(empty);
        (removed, self.builder, self.warnings)
    }

    pub fn finish(mut self) -> (InstanceBuilder, Vec<Warning>) {
        self.builder.info_mut().urn_references = self.urn == Some(true);
        let used = self.aliases.iter().zip(&self.used).filter(|u| *u.1);
        self.builder.info_mut().aliases = used.map(|u| u.0.clone()).collect();
        (self.builder, self.warnings)
    }

    /// Reports the use of a namespace alias.
    pub fn alias(&mut self, i: usize, line: u32) -> Result<(), ReadError> {
        let (wrong, right) = &self.aliases[i];
        self.used[i] = true;
        self.warn(WarningKind::NamespaceAlias, i as u32, line, || {
            format!("namespace {wrong} read as {right}")
        })
    }
    /// Reports once per `key`, then counts.
    fn warn(
        &mut self,
        kind: WarningKind,
        key: u32,
        line: u32,
        message: impl FnOnce() -> String,
    ) -> Result<(), ReadError> {
        if let Some(&i) = self.reported.get(&(kind, key)) {
            self.warnings[i].count += 1;
            return Ok(());
        }
        let location = SourceLocation {
            source: self.file.into(),
            line,
        };
        let w = Warning {
            kind,
            location,
            message: message(),
            count: 1,
        };
        if self.options.mode == Mode::Strict {
            return Err(ReadError::Strict(w));
        }
        self.reported.insert((kind, key), self.warnings.len());
        self.warnings.push(w);
        Ok(())
    }
    fn odd(&mut self, id: &str, spelling: Option<Spelling>, line: u32) -> Result<(), ReadError> {
        match oddity(id, spelling) {
            Some((key, what)) => self.warn(WarningKind::OddIdentifier, key, line, || {
                format!("identifiers {what}, such as {id}")
            }),
            None => Ok(()),
        }
    }
    /// An identifier that is the same each time the file is read.
    fn new_id(&self, label: &str) -> String {
        let hash = |salt: u8| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for part in [&self.model, self.file, label] {
                h.write(part.as_bytes());
                h.write_u8(salt);
            }
            h.finish()
        };
        let (a, b) = (hash(1), hash(2));
        // version 8, variant 1: a UUID made by a private rule
        format!(
            "_{:08x}-{:04x}-8{:03x}-{:04x}-{:012x}",
            a >> 32,
            (a >> 16) & 0xffff,
            a & 0xfff,
            0x8000 | (b >> 48) & 0x3fff,
            b & 0xffff_ffff_ffff
        )
    }

    /// Starts an object.
    pub fn object(&mut self, class: Option<Name>, id: &Id, line: u32) -> Result<Place, ReadError> {
        let new;
        let (iri, spelling) = match id {
            Id::Iri(i, s) => {
                self.odd(i, Some(*s), line)?;
                (i, *s)
            }
            Id::Local(_) | Id::None => {
                new = self.local(id, line)?;
                (&new, Spelling::Id)
            }
        };
        let known = class.and_then(|n| {
            let (set, names) = (self.set, &self.names);
            *self
                .classes
                .entry(n)
                .or_insert_with(|| set.class_by_iri(names.iri(n)).map(|c| c.id()))
        });
        let row = match (known, class) {
            (Some(c), _) => self.builder.object(iri, spelling, c),
            (None, Some(n)) => {
                let message = format!("class {} is not in {}", self.names.iri(n), self.set.name());
                self.warn(WarningKind::UnknownClass, n.0, line, || message)?;
                self.builder
                    .unknown_object(iri, spelling, self.names.iri(n))
            }
            (None, None) if self.removed.is_some() => {
                self.builder.unknown_object(iri, spelling, "")
            }
            (None, None) => {
                self.warn(WarningKind::UnknownClass, u32::MAX, line, || {
                    format!("object {iri} has no class")
                })?;
                self.builder.unknown_object(iri, spelling, "")
            }
        };
        Ok(Place { row, class: known })
    }
    /// New identifier for an object without one.
    fn local(&mut self, id: &Id, line: u32) -> Result<String, ReadError> {
        self.warn(WarningKind::NoIdentifier, 1, line, || {
            "object without identifier; it gets a new one".into()
        })?;
        Ok(match id {
            Id::Local(l) => self.new_id(&format!("node {l}")),
            _ => {
                let n = self.warnings[self.reported[&(WarningKind::NoIdentifier, 1)]].count;
                self.new_id(&format!("object {n}"))
            }
        })
    }

    /// Looks the property up, and checks that the class has it.
    fn kind(&mut self, place: Place, name: Name, line: u32) -> Result<Kind, ReadError> {
        let i = name.0 as usize;
        if self.known.len() <= i {
            self.known.resize_with(self.names.iris.len(), || None);
        }
        let (set, iri) = (self.set, &self.names.iris[i]);
        let known = self.known[i].get_or_insert_with(|| {
            let kind = match set.property_by_iri(iri) {
                _ if iri == TYPE => Kind::Type,
                Some(PropertyId::Attribute(a)) => Kind::Attribute(a, set.attribute(a).datatype()),
                Some(PropertyId::End(e)) => Kind::End(e),
                None => Kind::Undeclared,
            };
            Known { kind, fits: None }
        });
        let kind = known.kind;
        let Some(class) = place.class.filter(|c| known.fits != Some(*c)) else {
            if let Kind::Undeclared = kind {
                let message = format!("property {iri} is not in {}", set.name());
                self.warn(WarningKind::UndeclaredProperty, name.0, line, || message)?;
            }
            return Ok(kind);
        };
        let c = set.class(class);
        let (right, wrong_end) = match kind {
            Kind::Attribute(a, _) => (c.all_attributes().any(|x| x.id() == a), false),
            Kind::End(e) => {
                let e = set.end(e);
                (c.is_a(e.declaring_class().id()), !e.is_exchanged())
            }
            Kind::Type => (true, false),
            Kind::Undeclared => {
                let message = format!("property {iri} is not in {}", set.name());
                self.warn(WarningKind::UndeclaredProperty, name.0, line, || message)?;
                return Ok(kind);
            }
        };
        if right && !wrong_end {
            known.fits = Some(class);
            return Ok(kind);
        }
        let iri = iri.clone();
        if !right {
            let message = format!("{iri} does not belong to class {}", c.iri());
            self.warn(WarningKind::WrongClass, name.0, line, || message)?;
        }
        if wrong_end {
            let message = format!("{iri} is the end that should not be exchanged");
            self.warn(WarningKind::WrongEnd, name.0, line, || message)?;
        }
        Ok(kind)
    }

    /// Reports a value that is one too many, after it was added.
    fn check_count(&mut self, place: Place, name: Name, line: u32) -> Result<(), ReadError> {
        let Some(most) = self.builder.too_many().filter(|_| self.removed.is_none()) else {
            return Ok(());
        };
        let property = self.names.iri(name).to_owned();
        let object = self.builder.iri_of(place.row);
        self.warn(WarningKind::TooManyValues, name.0, line, || {
            let object = if object.is_empty() {
                "a compound"
            } else {
                &object
            };
            format!(
                "{object} has more values of {property} than the profiles allow, which is {most}"
            )
        })
    }

    /// Adds a value that refers to something. `to` is as written.
    pub fn reference(
        &mut self,
        place: Place,
        name: Name,
        to: &str,
        line: u32,
    ) -> Result<(), ReadError> {
        let replaced = self.aliases.iter().find_map(|(wrong, right)| {
            Some(format!("{right}{}", to.strip_prefix(wrong.as_str())?))
        });
        let to = replaced.as_deref().unwrap_or(to);
        let kind = self.kind(place, name, line)?;
        // the file means several references; one to `_a#_b` would lead nowhere
        if to.starts_with("#_") && to[2..].contains("#_") && !matches!(kind, Kind::Attribute(..)) {
            let message = format!("{} joins several references", self.names.iri(name));
            self.warn(WarningKind::JoinedReferences, name.0, line, || message)?;
            for part in to.split("#_").skip(1) {
                let target = self.target(&format!("#_{part}"), line)?;
                if let Kind::End(e) = kind {
                    self.builder.reference(place.row, e, target);
                    self.check_count(place, name, line)?;
                } else {
                    self.builder.undeclared(
                        place.row,
                        self.names.iri(name),
                        StatementValue::Object(target),
                    );
                }
            }
            return Ok(());
        }
        match kind {
            Kind::End(e) => {
                let target = self.target(to, line)?;
                self.builder.reference(place.row, e, target);
                self.check_count(place, name, line)?;
            }
            Kind::Attribute(_, Datatype::Primitive(p)) if !is_text(p) => {
                self.invalid(name, to, line)?;
                self.builder
                    .undeclared(place.row, self.names.iri(name), StatementValue::Iri(to));
            }
            Kind::Attribute(_, Datatype::Compound(_)) => {
                self.invalid(name, to, line)?;
                self.builder
                    .undeclared(place.row, self.names.iri(name), StatementValue::Iri(to));
            }
            Kind::Attribute(a, datatype) => {
                let full = self
                    .base
                    .as_ref()
                    .filter(|_| to.starts_with('#'))
                    .map(|b| format!("{}{to}", b.split('#').next().unwrap_or("")));
                let to = full.as_deref().unwrap_or(to);
                let valid = self.builder.attribute(place.row, a, to);
                self.check_count(place, name, line)?;
                if !valid {
                    self.invalid(name, to, line)?;
                } else if !matches!(datatype, Datatype::Enumeration(_)) {
                    let message =
                        format!("{} has a reference instead of text", self.names.iri(name));
                    self.warn(WarningKind::InvalidValue, name.0, line, || message)?;
                }
            }
            Kind::Undeclared if to.starts_with('#') || to.starts_with("urn:uuid:") => {
                let target = self.target(to, line)?;
                self.builder.undeclared(
                    place.row,
                    self.names.iri(name),
                    StatementValue::Object(target),
                );
            }
            Kind::Undeclared | Kind::Type => {
                self.builder
                    .undeclared(place.row, self.names.iri(name), StatementValue::Iri(to));
            }
        }
        Ok(())
    }
    fn target(&mut self, to: &str, line: u32) -> Result<cimhare_store::ObjectId, ReadError> {
        self.odd(to, None, line)?;
        let urn = to.starts_with("urn:uuid:");
        if *self.urn.get_or_insert(urn) != urn {
            self.warn(WarningKind::OddIdentifier, 5, line, || {
                format!("references in both forms, #_x and urn:uuid:x, such as {to}")
            })?;
        }
        Ok(self.builder.intern(to))
    }
    fn invalid(&mut self, name: Name, text: &str, line: u32) -> Result<(), ReadError> {
        let message = format!(
            "{:?} is not a valid value of {}",
            shorten(text),
            self.names.iri(name)
        );
        self.warn(WarningKind::InvalidValue, name.0, line, || message)
    }

    /// Adds a text value.
    pub fn text(
        &mut self,
        place: Place,
        name: Name,
        text: &str,
        datatype: Option<&str>,
        language: Option<&str>,
        line: u32,
    ) -> Result<(), ReadError> {
        match self.kind(place, name, line)? {
            Kind::Attribute(a, Datatype::Primitive(p)) if language.is_some() && is_text(p) => {
                self.builder
                    .lang_text(place.row, a, text, language.unwrap_or(""));
                self.check_count(place, name, line)?;
            }
            Kind::Attribute(a, Datatype::Enumeration(e)) => {
                let message = format!("{} has text instead of a reference", self.names.iri(name));
                self.warn(WarningKind::InvalidValue, name.0, line, || message)?;
                let literal = self.set.literal_by_iri(text.trim());
                if literal.is_some_and(|l| l.enumeration().id() == e) {
                    self.builder.attribute(place.row, a, text);
                    self.check_count(place, name, line)?;
                } else {
                    // an invalid value of an enumeration stands for a reference, and this is none
                    let value = StatementValue::Text {
                        text,
                        datatype,
                        language,
                    };
                    self.builder
                        .undeclared(place.row, self.names.iri(name), value);
                }
            }
            Kind::Attribute(a, _) => {
                let valid = self.builder.attribute(place.row, a, text);
                self.check_count(place, name, line)?;
                if !valid {
                    self.invalid(name, text, line)?;
                }
            }
            kind => {
                if let Kind::End(_) = kind {
                    let message =
                        format!("{} has text instead of a reference", self.names.iri(name));
                    self.warn(WarningKind::InvalidValue, name.0, line, || message)?;
                }
                self.builder.undeclared(
                    place.row,
                    self.names.iri(name),
                    StatementValue::Text {
                        text,
                        datatype,
                        language,
                    },
                );
            }
        }
        Ok(())
    }

    /// Adds an object that was read into memory.
    pub fn node(&mut self, node: &Node) -> Result<(), ReadError> {
        let place = self.object(node.class, &node.id, node.line)?;
        self.properties(place, &node.properties)
    }
    pub fn properties(&mut self, place: Place, properties: &[Property]) -> Result<(), ReadError> {
        for p in properties {
            match &p.value {
                NodeValue::Reference(r) => self.reference(place, p.name, r, p.line)?,
                NodeValue::Text {
                    text,
                    datatype,
                    language,
                } => {
                    self.text(
                        place,
                        p.name,
                        text,
                        datatype.as_deref(),
                        language.as_deref(),
                        p.line,
                    )?;
                }
                NodeValue::Node(n) => self.nested(place, p.name, n, p.line)?,
                NodeValue::Local(l) => {
                    let label = l.strip_prefix("_:").unwrap_or(l);
                    self.local_reference(place, p.name, label, p.line)?;
                }
            }
        }
        Ok(())
    }
    /// Adds a reference to an object that has only a label.
    pub fn local_reference(
        &mut self,
        place: Place,
        name: Name,
        label: &str,
        line: u32,
    ) -> Result<(), ReadError> {
        let id = self.local(&Id::Local(label.into()), line)?;
        self.reference(place, name, &format!("#{id}"), line)
    }
    /// Adds a value that is written in place: a compound, or a whole object.
    pub fn nested(
        &mut self,
        place: Place,
        name: Name,
        node: &Node,
        line: u32,
    ) -> Result<(), ReadError> {
        match (&node.id, self.kind(place, name, line)?) {
            (Id::None, Kind::Attribute(a, datatype)) => {
                let compound = if let Datatype::Compound(c) = datatype {
                    Some(c)
                } else {
                    None
                };
                let declared = compound.map(|c| self.set.class(c));
                let same = node
                    .class
                    .zip(declared)
                    .is_none_or(|(n, d)| self.names.iri(n) == d.iri());
                if compound.is_none() || !same {
                    let message = format!(
                        "{} has a nested value of another type",
                        self.names.iri(name)
                    );
                    self.warn(WarningKind::InvalidValue, name.0, line, || message)?;
                }
                let inner = Place {
                    row: self.builder.compound(place.row, a),
                    class: compound,
                };
                self.check_count(place, name, line)?;
                // the store only knows the class that the attribute declares
                if let Some(n) = node.class.filter(|_| !same || compound.is_none()) {
                    let class = StatementValue::Iri(self.names.iri(n));
                    self.builder.undeclared(inner.row, TYPE, class);
                }
                self.properties(inner, &node.properties)
            }
            (Id::None, Kind::Undeclared | Kind::Type) => {
                let mut objects = vec![];
                let value = statements(node, &self.names, &mut self.builder, &mut objects);
                self.builder
                    .undeclared(place.row, self.names.iri(name), value);
                objects.into_iter().try_for_each(|n| self.node(n))
            }
            // an object inside another one is the same as a reference to it
            (id, _) => {
                let id = match id {
                    Id::Iri(i, s) => Id::Iri(i.clone(), *s),
                    other => Id::Iri(self.local(other, line)?, Spelling::Id),
                };
                if let Id::Iri(i, s) = &id {
                    let to = if *s == Spelling::Id {
                        format!("#{i}")
                    } else {
                        i.clone()
                    };
                    self.reference(place, name, &to, line)?;
                }
                let inner = self.object(node.class, &id, node.line)?;
                self.properties(inner, &node.properties)
            }
        }
    }
}

/// Value of an undeclared property. Objects found in it are added to `objects`.
fn statements<'n, 'o: 'n>(
    node: &'o Node,
    names: &'n Names,
    builder: &mut InstanceBuilder,
    objects: &mut Vec<&'o Node>,
) -> StatementValue<'n> {
    let mut out: Vec<_> = node
        .class
        .map(|c| type_statement(names.iri(c)))
        .into_iter()
        .collect();
    for p in &node.properties {
        let value = match &p.value {
            NodeValue::Reference(r) if r.starts_with('#') || r.starts_with("urn:uuid:") => {
                StatementValue::Object(builder.intern(r))
            }
            NodeValue::Node(n) => match &n.id {
                Id::Iri(i, _) => {
                    objects.push(n);
                    StatementValue::Object(builder.intern(i))
                }
                _ => statements(n, names, builder, objects),
            },
            _ => header_statement(p, names).value,
        };
        out.push(Statement {
            predicate: names.iri(p.name),
            value,
        });
    }
    StatementValue::Nested(out)
}

fn is_text(p: Primitive) -> bool {
    !matches!(
        p,
        Primitive::Float | Primitive::Decimal | Primitive::Integer | Primitive::Boolean
    )
}
