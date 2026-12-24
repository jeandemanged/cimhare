// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Writes CIM/XML.

use crate::fill::{RDF, TYPE};
use crate::header::{DCATCIM, DM, MD, Vocabulary};
use crate::write::OwnedValue;
use crate::{Style, WriteError};
use cimhare_meta::{AttrId, ClassId, Datatype, EndId, Primitive, PropertyId};
use cimhare_store::{
    Dataset, Difference, Entry, Fragment, Instance, InstanceId, ObjectId, Part, Spelling,
    Statement, StatementValue, Value,
};
use hashbrown::HashMap;
use std::fmt::Write as _;
use std::io::Write;
use std::rc::Rc;

/// Text is handed on in pieces of about this size.
const PIECE: usize = 1 << 16;

/// Name of an element.
struct Name {
    iri: String,
    /// With prefix.
    tag: String,
    /// ` xmlns:…` if the root does not declare the prefix, else empty.
    declaration: String,
}

/// What cannot be written. The caller adds the object.
struct Bad(String);
type Done = Result<(), Bad>;

struct Xml<'d> {
    ds: &'d Dataset,
    instance: Instance<'d>,
    canonical: bool,
    urn: bool,
    out: String,
    /// Prefix, namespace; declared on the root.
    prefixes: Vec<(String, String)>,
    /// Namespace of the profile set, namespace the file used instead; none in canonical style.
    aliases: Vec<(String, String)>,
    /// Prefix of RDF attributes.
    rdf: String,
    /// A prefix that the root does not declare.
    free: String,
    attributes: HashMap<AttrId, Rc<Name>>,
    ends: HashMap<EndId, Rc<Name>>,
    others: HashMap<String, Option<Rc<Name>>>,
    /// Whether the profiles define objects of the class here, for canonical style.
    defines: HashMap<ClassId, bool>,
}

pub(crate) fn write(
    ds: &Dataset,
    instance: InstanceId,
    out: &mut dyn Write,
    style: Style,
) -> Result<(), WriteError> {
    let instance = ds.instance(instance);
    let info = instance.info();
    let canonical = style == Style::Canonical;
    let mut x = Xml::new(instance, ds, canonical, None);
    let mut flush = |text: &mut String, limit: usize| flush(out, &info.name, text, limit);
    let model = || info.model.clone().unwrap_or_else(|| info.name.clone());
    x.root().map_err(bad(model()))?;
    x.header().map_err(bad(model()))?;
    if canonical {
        let mut all: Vec<_> = instance
            .fragments()
            .map(|f| (f.class_iri(), f.object().iri(), f))
            .collect();
        all.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        for (_, iri, f) in all {
            x.object(f, &iri).map_err(bad(iri))?;
            flush(&mut x.out, PIECE)?;
        }
    } else {
        for f in instance.fragments() {
            let iri = f.object().iri();
            x.object(f, &iri).map_err(bad(iri))?;
            flush(&mut x.out, PIECE)?;
        }
    }
    let _ = writeln!(x.out, "</{}:RDF>", x.rdf);
    flush(&mut x.out, 0)
}

fn bad(object: String) -> impl FnOnce(Bad) -> WriteError {
    |Bad(message)| WriteError::NotRepresentable { object, message }
}
/// Hands on the text if there is enough.
fn flush(
    out: &mut dyn Write,
    name: &str,
    text: &mut String,
    limit: usize,
) -> Result<(), WriteError> {
    if text.len() < limit {
        return Ok(());
    }
    let r = out.write_all(text.as_bytes());
    text.clear();
    r.map_err(|source| WriteError::Io {
        path: name.to_owned(),
        source,
    })
}

/// A difference model to write.
pub(crate) struct Document<'d> {
    /// The instance that it leads to: it gives the prefixes and spellings.
    pub instance: Instance<'d>,
    /// Model id.
    pub id: &'d str,
    pub header: &'d [(String, OwnedValue)],
    pub difference: &'d Difference<'d>,
}

/// Writes a `dm:DifferenceModel`, or a `dcatcim:DifferenceSet` if the header is of DCAT.
pub(crate) fn write_difference(
    d: &Document<'_>,
    out: &mut dyn Write,
    style: Style,
) -> Result<(), WriteError> {
    let info = d.instance.info();
    let canonical = style == Style::Canonical;
    let predicates = d.header.iter().map(|s| s.0.as_str());
    // the Network Codes have their own names: those of the vocabulary, not of the ENTSO-E example
    let (prefix, namespace, class, plural) = match Vocabulary::of(predicates) {
        Vocabulary::FullModel => ("dm", DM, "DifferenceModel", "s"),
        Vocabulary::Dcat => ("dcatcim", DCATCIM, "DifferenceSet", ""),
    };
    let new = d.difference.new;
    let mut x = Xml::new(d.instance, new, canonical, Some((prefix, namespace)));
    let model = || bad(d.id.to_owned());
    x.root().map_err(model())?;
    let name = x.element(&format!("{namespace}{class}")).map_err(model())?;
    x.open(1, &name);
    x.rdf_attribute("about", d.id).map_err(model())?;
    x.out.push_str(">\n");
    let header = d.header.iter().map(|(p, v)| {
        Entry::Undeclared(Statement {
            predicate: p,
            value: v.get(),
        })
    });
    x.properties(2, header).map_err(model())?;
    for (word, ds, parts) in [
        ("reverse", d.difference.old, &d.difference.removed),
        ("forward", new, &d.difference.added),
    ] {
        x.ds = ds;
        let section = format!("{namespace}{word}Difference{plural}");
        let section = x.element(&section).map_err(model())?;
        x.open(2, &section);
        x.rdf_attribute("parseType", "Statements")
            .map_err(model())?;
        x.out.push_str(">\n");
        let mut all: Vec<_> = parts.iter().map(|p| (p.class, p.object.iri(), p)).collect();
        if canonical {
            all.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        }
        for (_, iri, p) in all {
            x.part(p, &iri).map_err(bad(iri))?;
            flush(out, &info.name, &mut x.out, PIECE)?;
        }
        x.indent(2);
        x.close(&section);
    }
    x.indent(1);
    x.close(&name);
    let _ = writeln!(x.out, "</{}:RDF>", x.rdf);
    flush(out, &info.name, &mut x.out, 0)
}

// --- names

fn is_name_start(c: char) -> bool {
    matches!(c, 'A'..='Z' | 'a'..='z' | '_' | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}'
        | '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}'
        | '\u{200C}'..='\u{200D}' | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}'
        | '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}'
        | '\u{10000}'..='\u{EFFFF}')
}
fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || matches!(c, '0'..='9' | '-' | '.' | '\u{B7}' | '\u{300}'..='\u{36F}'
            | '\u{203F}'..='\u{2040}')
}
/// Whether this is an XML name without colon.
pub(crate) fn is_name(s: &str) -> bool {
    s.starts_with(is_name_start) && s.chars().all(is_name_char)
}

fn unused(prefixes: &[(String, String)], wanted: &str) -> String {
    let free = |p: &String| prefixes.iter().all(|x| x.0 != *p);
    let numbered = (1..).map(|i| format!("{wanted}{i}"));
    let all = std::iter::once(wanted.to_owned()).chain(numbered);
    all.into_iter().find(free).unwrap_or_default()
}

/// Prefixes for the root: those of the source, or else of the profile set.
fn prefixes(ds: &Dataset, source: &[(String, String)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for (p, ns) in source {
        let valid = p.is_empty() || (is_name(p) && p != "xml" && p != "xmlns");
        if valid && !ns.is_empty() && out.iter().all(|x| x.0 != *p) {
            out.push((p.clone(), ns.clone()));
        }
    }
    let add = |out: &mut Vec<(String, String)>, p: &str, ns: &str| {
        let wanted = if is_name(p) && !p.starts_with("xml") {
            p
        } else {
            "ns"
        };
        let p = unused(out, wanted);
        out.push((p, ns.to_owned()));
    };
    let is_new = out.is_empty();
    // attributes do not use the default namespace
    if !out.iter().any(|x| x.1 == RDF && !x.0.is_empty()) {
        add(&mut out, "rdf", RDF);
    }
    if is_new {
        add(&mut out, "md", MD);
        let mut all: Vec<_> = ds.profile_set().namespaces().collect();
        all.sort_by_key(|(_, ns)| *ns);
        for (p, ns) in all {
            if !ns.is_empty() && out.iter().all(|x| x.1 != ns) {
                add(&mut out, p, ns);
            }
        }
    }
    out
}

impl<'d> Xml<'d> {
    /// For an instance. `more` is a prefix and namespace that the root needs as well.
    fn new(
        instance: Instance<'d>,
        ds: &'d Dataset,
        canonical: bool,
        more: Option<(&str, &str)>,
    ) -> Self {
        let info = instance.info();
        let mut prefixes = prefixes(ds, if canonical { &[] } else { &info.prefixes });
        if let Some((prefix, ns)) = more
            && prefixes.iter().all(|p| p.1 != ns)
        {
            let prefix = unused(&prefixes, prefix);
            prefixes.push((prefix, ns.to_owned()));
        }
        let rdf = prefixes.iter().find(|p| p.1 == RDF && !p.0.is_empty());
        Xml {
            ds,
            instance,
            canonical,
            urn: info.urn_references && !canonical,
            out: String::with_capacity(PIECE * 2),
            rdf: rdf.map_or_else(String::new, |p| p.0.clone()),
            free: unused(&prefixes, "ns"),
            prefixes,
            aliases: if canonical {
                vec![]
            } else {
                info.aliases
                    .iter()
                    .map(|(a, b)| (b.clone(), a.clone()))
                    .collect()
            },
            attributes: HashMap::new(),
            ends: HashMap::new(),
            others: HashMap::new(),
            defines: HashMap::new(),
        }
    }
    /// `None` if the IRI does not end in an XML name.
    fn make_name(&self, iri: &str) -> Option<Name> {
        let mut best: Option<(&str, &str)> = None;
        for (p, ns) in &self.prefixes {
            let local = iri.strip_prefix(ns.as_str()).filter(|l| is_name(l));
            if let Some(l) = local.filter(|l| best.is_none_or(|b| l.len() < b.1.len())) {
                best = Some((p, l));
            }
        }
        if let Some((p, l)) = best {
            let tag = if p.is_empty() {
                l.to_owned()
            } else {
                format!("{p}:{l}")
            };
            return Some(Name {
                iri: iri.into(),
                tag,
                declaration: String::new(),
            });
        }
        let tail = iri.trim_end_matches(is_name_char).len();
        let starts = iri[tail..].match_indices(is_name_start);
        // the namespace must not be empty, even if all of the IRI is a name
        let start = starts.map(|(i, _)| tail + i).find(|i| *i > 0)?;
        let (ns, local) = iri.split_at(start);
        let mut declaration = format!(" xmlns:{}=\"", self.free);
        escape(ns, true, &mut declaration).ok()?;
        declaration.push('"');
        Some(Name {
            iri: iri.into(),
            tag: format!("{}:{local}", self.free),
            declaration,
        })
    }
    /// The IRI in the namespace that the file used.
    fn outward<'i>(&self, iri: &'i str) -> std::borrow::Cow<'i, str> {
        for (ns, written) in &self.aliases {
            if let Some(local) = iri.strip_prefix(ns.as_str()) {
                return format!("{written}{local}").into();
            }
        }
        iri.into()
    }
    fn name(&mut self, iri: &str) -> Option<Rc<Name>> {
        if let Some(n) = self.others.get(iri) {
            return n.clone();
        }
        let n = self.make_name(&self.outward(iri)).map(Rc::new);
        self.others.insert(iri.into(), n.clone());
        n
    }
    fn property_name(&mut self, property: PropertyId) -> Result<Rc<Name>, Bad> {
        let set = self.ds.profile_set();
        let (known, iri) = match property {
            PropertyId::Attribute(a) => (self.attributes.get(&a), set.attribute(a).iri()),
            PropertyId::End(e) => (self.ends.get(&e), set.end(e).iri()),
        };
        if let Some(n) = known {
            return Ok(Rc::clone(n));
        }
        let n = self.name(iri).ok_or_else(|| no_name(iri))?;
        match property {
            PropertyId::Attribute(a) => self.attributes.insert(a, Rc::clone(&n)),
            PropertyId::End(e) => self.ends.insert(e, Rc::clone(&n)),
        };
        Ok(n)
    }
}

fn no_name(iri: &str) -> Bad {
    Bad(format!("{iri:?} does not end in a name that XML allows"))
}

// --- text

fn escape(s: &str, attribute: bool, out: &mut String) -> Done {
    // 0xEF starts the two characters that XML excludes, among others
    let special = |b: u8| b < 0x20 || matches!(b, b'&' | b'<' | b'>' | b'"' | 0xEF);
    if !s.bytes().any(special) {
        out.push_str(s);
        return Ok(());
    }
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            '\t' | '\n' if !attribute => out.push(c),
            // a parser would turn these into others
            '\t' | '\n' | '\r' => {
                let _ = write!(out, "&#{};", u32::from(c));
            }
            '\0'..='\x1F' | '\u{FFFE}' | '\u{FFFF}' => {
                return Err(Bad(format!("XML has no character {c:?}")));
            }
            c => out.push(c),
        }
    }
    Ok(())
}

/// Shortest text that reads back as the same number, in XML Schema spelling.
pub(crate) fn float(x: f64, decimal: bool, out: &mut String) {
    let _ = match x {
        _ if x.is_nan() => write!(out, "NaN"),
        _ if x.is_infinite() => write!(out, "{}INF", if x < 0.0 { "-" } else { "" }),
        // `xsd:decimal` has no exponent
        _ if decimal || x == 0.0 || (1e-5..1e16).contains(&x.abs()) => write!(out, "{x}"),
        _ => write!(out, "{x:e}"),
    };
}

impl<'d> Xml<'d> {
    fn indent(&mut self, depth: usize) {
        for _ in 0..depth {
            self.out.push_str("  ");
        }
    }
    /// Starts a tag: `<name`.
    fn open(&mut self, depth: usize, n: &Name) {
        self.indent(depth);
        self.out.push('<');
        self.out.push_str(&n.tag);
        self.out.push_str(&n.declaration);
    }
    fn close(&mut self, n: &Name) {
        self.out.push_str("</");
        self.out.push_str(&n.tag);
        self.out.push_str(">\n");
    }
    /// Adds ` rdf:name="value"`.
    fn rdf_attribute(&mut self, name: &str, value: &str) -> Done {
        self.out.push(' ');
        self.out.push_str(&self.rdf);
        self.out.push(':');
        self.out.push_str(name);
        self.out.push_str("=\"");
        escape(value, true, &mut self.out)?;
        self.out.push('"');
        Ok(())
    }
    fn text(
        &mut self,
        depth: usize,
        n: &Name,
        text: &str,
        datatype: Option<&str>,
        language: Option<&str>,
    ) -> Done {
        self.open(depth, n);
        if let Some(l) = language {
            self.out.push_str(" xml:lang=\"");
            escape(l, true, &mut self.out)?;
            self.out.push('"');
        }
        if let Some(d) = datatype {
            self.rdf_attribute("datatype", d)?;
        }
        if text.is_empty() {
            self.out.push_str("/>\n");
            return Ok(());
        }
        self.out.push('>');
        escape(text, false, &mut self.out)?;
        self.close(n);
        Ok(())
    }
    fn resource(&mut self, depth: usize, n: &Name, to: &str) -> Done {
        self.open(depth, n);
        let to = self.outward(to);
        self.rdf_attribute("resource", &to)?;
        self.out.push_str("/>\n");
        Ok(())
    }

    // --- identifiers

    /// An IRI for `rdf:resource` or `rdf:about` that is read as the same object.
    fn object_iri(&self, o: ObjectId, iri: &str, urn: bool) -> String {
        if let Some(uuid) = iri.strip_prefix("urn:uuid:") {
            return if urn {
                iri.to_owned()
            } else {
                format!("#_{uuid}")
            };
        }
        match iri.strip_prefix('_') {
            Some(l) if !l.contains('#') => {
                return if urn && !l.starts_with('_') {
                    format!("urn:uuid:{l}")
                } else {
                    format!("#{iri}")
                };
            }
            _ => {}
        }
        let local = format!("#{iri}");
        let same = |s: &str| match self.ds.object(s) {
            Some(x) => x.id() == o,
            // gone, as it can be in a difference
            None => self.ds.object(iri).is_none_or(|x| x.id() != o),
        };
        // `#http://…` would be read as the same object, but is no valid IRI
        if !iri.contains([':', '#']) && same(&local) {
            local
        } else {
            iri.to_owned()
        }
    }
    fn identifier(&mut self, f: Fragment<'_>, iri: &str) -> Done {
        let o = f.object().id();
        let local = || match iri.strip_prefix("urn:uuid:") {
            Some(uuid) => format!("_{uuid}"),
            None => iri.to_owned(),
        };
        if self.canonical {
            let id = local();
            return if is_name(&id) && f.class().is_some_and(|c| self.defines(c.id())) {
                self.rdf_attribute("ID", &id)
            } else {
                self.rdf_attribute("about", &self.object_iri(o, iri, false))
            };
        }
        match f.spelling() {
            Spelling::Id => self.rdf_attribute("ID", &local()),
            Spelling::AboutUrn => self.rdf_attribute("about", &self.object_iri(o, iri, true)),
            _ => self.rdf_attribute("about", &self.object_iri(o, iri, false)),
        }
    }
    /// Whether a profile of the instance defines objects of the class.
    fn defines(&mut self, class: ClassId) -> bool {
        let instance = self.instance;
        let defines = || instance.profiles().any(|p| p.defines(class));
        *self.defines.entry(class).or_insert_with(defines)
    }

    // --- elements

    fn root(&mut self) -> Done {
        self.out
            .push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        let _ = write!(self.out, "<{}:RDF", self.rdf);
        for (p, ns) in &self.prefixes {
            let colon = if p.is_empty() { "" } else { ":" };
            let _ = write!(self.out, " xmlns{colon}{p}=\"");
            escape(ns, true, &mut self.out)?;
            self.out.push('"');
        }
        if let Some(b) = &self.instance.info().base {
            self.out.push_str(" xml:base=\"");
            escape(b, true, &mut self.out)?;
            self.out.push('"');
        }
        self.out.push_str(">\n");
        Ok(())
    }

    fn header(&mut self) -> Done {
        let statements: Vec<_> = self.instance.header().collect();
        let model = self.instance.info().model.as_deref();
        if model.is_none() && statements.is_empty() {
            return Ok(());
        }
        let vocabulary = Vocabulary::of(statements.iter().map(|s| s.predicate));
        let name = self.element(&vocabulary.class())?;
        self.open(1, &name);
        if let Some(m) = model.filter(|m| !m.is_empty()) {
            self.rdf_attribute("about", m)?;
        }
        self.children(1, &name, statements.into_iter().map(Entry::Undeclared))
    }

    fn object(&mut self, f: Fragment<'d>, iri: &str) -> Done {
        let class = f.class_iri();
        let name = Some(class)
            .filter(|c| !c.is_empty())
            .and_then(|c| self.name(c));
        let Some(name) = name else {
            let name = self.element(&format!("{RDF}Description"))?;
            self.open(1, &name);
            self.identifier(f, iri)?;
            let class = Some(class)
                .filter(|c| !c.is_empty())
                .map(StatementValue::Iri);
            let class = class.map(|value| Statement {
                predicate: TYPE,
                value,
            });
            let entries = class.into_iter().map(Entry::Undeclared).chain(f.entries());
            return self.children(1, &name, entries);
        };
        self.open(1, &name);
        self.identifier(f, iri)?;
        self.children(1, &name, f.entries())
    }
    /// What a difference takes from an object, or gives to it.
    fn part(&mut self, p: &Part<'d>, iri: &str) -> Done {
        const DEPTH: usize = 3;
        let named = p.class.and_then(|c| self.name(c));
        let name = match &named {
            Some(n) => Rc::clone(n),
            None => self.element(&format!("{RDF}Description"))?,
        };
        self.open(DEPTH, &name);
        let id = match iri.strip_prefix("urn:uuid:") {
            Some(uuid) => format!("_{uuid}"),
            None => iri.to_owned(),
        };
        if p.class.is_some() && p.defines && !self.urn && is_name(&id) {
            self.rdf_attribute("ID", &id)?;
        } else {
            let about = self.object_iri(p.object.id(), iri, self.urn);
            self.rdf_attribute("about", &about)?;
        }
        let class = p.class.filter(|_| named.is_none()).map(|c| {
            Entry::Undeclared(Statement {
                predicate: TYPE,
                value: StatementValue::Iri(c),
            })
        });
        let entries = class.into_iter().chain(p.entries.iter().cloned());
        self.children(DEPTH, &name, entries)
    }
    fn element(&mut self, iri: &str) -> Result<Rc<Name>, Bad> {
        self.name(iri).ok_or_else(|| no_name(iri))
    }

    /// Ends the start tag, and writes the properties and the end tag.
    fn children(
        &mut self,
        depth: usize,
        name: &Name,
        entries: impl Iterator<Item = Entry<'d>>,
    ) -> Done {
        let tag = self.out.len();
        self.out.push_str(">\n");
        let start = self.out.len();
        self.properties(depth + 1, entries)?;
        if self.out.len() == start {
            self.out.truncate(tag);
            self.out.push_str("/>\n");
        } else {
            self.indent(depth);
            self.close(name);
        }
        Ok(())
    }

    /// Writes properties, in canonical style by their IRI.
    fn properties(&mut self, depth: usize, entries: impl Iterator<Item = Entry<'d>>) -> Done {
        if !self.canonical {
            for e in entries {
                self.entry(depth, e)?;
            }
            return Ok(());
        }
        let start = self.out.len();
        let mut all = vec![];
        for e in entries {
            let iri = self.entry(depth, e)?;
            all.push((iri, self.out.split_off(start)));
        }
        all.sort_by(|a, b| (&a.0.iri, &a.1).cmp(&(&b.0.iri, &b.1)));
        all.iter().for_each(|a| self.out.push_str(&a.1));
        Ok(())
    }
    fn entry(&mut self, depth: usize, e: Entry<'d>) -> Result<Rc<Name>, Bad> {
        let name = match &e {
            Entry::Attribute { attribute, .. } => {
                self.property_name(PropertyId::Attribute(*attribute))?
            }
            Entry::Reference { end, .. } => self.property_name(PropertyId::End(*end))?,
            Entry::Undeclared(s) => self.element(s.predicate)?,
            _ => return Err(Bad("unknown kind of entry".into())),
        };
        let done = match e {
            Entry::Attribute {
                attribute,
                value,
                source_text,
            } => self.attribute(depth, &name, attribute, value, source_text),
            Entry::Reference { target, .. } => self.reference(depth, &name, target),
            Entry::Undeclared(s) => self.statement(depth, &name, s.value),
            _ => Ok(()),
        };
        done.map_err(|Bad(m)| {
            if m.contains(&name.iri) {
                Bad(m)
            } else {
                Bad(format!("{}: {m}", name.iri))
            }
        })?;
        Ok(name)
    }

    fn reference(&mut self, depth: usize, n: &Name, to: ObjectId) -> Done {
        let iri = self.ds.object_by_id(to).iri();
        let iri = self.object_iri(to, &iri, self.urn);
        self.resource(depth, n, &iri)
    }

    fn attribute(
        &mut self,
        depth: usize,
        n: &Name,
        a: AttrId,
        v: Value<'d>,
        source: Option<&str>,
    ) -> Done {
        let set = self.ds.profile_set();
        let datatype = set.attribute(a).datatype();
        match v {
            Value::Float(x) => {
                let mut t = String::new();
                float(
                    x,
                    datatype == Datatype::Primitive(Primitive::Decimal),
                    &mut t,
                );
                self.text(depth, n, &t, None, None)
            }
            Value::Integer(_) | Value::Boolean(_) if source.is_some() => {
                self.text(depth, n, source.unwrap_or_default(), None, None)
            }
            Value::Integer(i) => self.text(depth, n, &i.to_string(), None, None),
            Value::Boolean(b) => self.text(depth, n, if b { "true" } else { "false" }, None, None),
            Value::LangText { text, language } => self.text(depth, n, text, None, Some(language)),
            Value::Literal(l) => self.resource(depth, n, set.literal(l).iri()),
            Value::Invalid(i) if matches!(datatype, Datatype::Enumeration(_)) => {
                self.resource(depth, n, i)
            }
            Value::Text(t) | Value::Invalid(t) => self.text(depth, n, t, None, None),
            Value::Compound(c) => {
                let declared = c.class().map(|c| set.class(c).iri());
                self.nested(depth, n, declared, c.entries().collect())
            }
            _ => Err(Bad("unknown kind of value".into())),
        }
    }

    fn statement(&mut self, depth: usize, n: &Name, v: StatementValue<'d>) -> Done {
        match v {
            StatementValue::Object(o) => self.reference(depth, n, o),
            StatementValue::Iri(i) => self.resource(depth, n, i),
            StatementValue::Text {
                text,
                datatype,
                language,
            } => self.text(depth, n, text, datatype, language),
            StatementValue::Nested(v) => self.nested(
                depth,
                n,
                None,
                v.into_iter().map(Entry::Undeclared).collect(),
            ),
            _ => Err(Bad("unknown kind of value".into())),
        }
    }

    /// Writes a value in place: in an element of its class, or without one if no class is known.
    fn nested(
        &mut self,
        depth: usize,
        n: &Name,
        class: Option<&str>,
        mut entries: Vec<Entry<'d>>,
    ) -> Done {
        let typed = entries.iter().enumerate().find_map(|(i, e)| match e {
            Entry::Undeclared(Statement {
                predicate: TYPE,
                value: StatementValue::Iri(c),
            }) => Some((i, *c)),
            _ => None,
        });
        let mut name = None;
        if let Some((i, c)) = typed {
            name = self.name(c);
            if name.is_some() {
                entries.remove(i);
            }
        } else if let Some(c) = class {
            name = self.name(c);
        }
        self.open(depth, n);
        let Some(name) = name else {
            self.rdf_attribute("parseType", "Resource")?;
            return self.children(depth, n, entries.into_iter());
        };
        self.out.push_str(">\n");
        self.open(depth + 1, &name);
        self.children(depth + 1, &name, entries.into_iter())?;
        self.indent(depth);
        self.close(n);
        Ok(())
    }
}
