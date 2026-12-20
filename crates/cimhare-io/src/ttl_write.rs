// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Turtle and TriG writer: one block per object, its type first, then its values in order. TriG
//! puts the instance in a graph named by its model id.

use crate::fill::{RDF, TYPE};
use crate::header::Vocabulary;
use crate::write::{Style, WriteError};
use crate::xml_write::float;
use cimhare_meta::{AttrId, Datatype, Primitive};
use cimhare_store::{Dataset, Entry, InstanceId, ObjectId, Statement, StatementValue, Value};
use std::fmt::Write as _;
use std::io::Write;

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
/// Bytes written at once.
const PIECE: usize = 1 << 16;

struct Ttl<'d> {
    ds: &'d Dataset,
    canonical: bool,
    out: String,
    /// Prefix, namespace.
    prefixes: Vec<(String, String)>,
    /// Namespace of the profile set, namespace the file used instead; none in canonical style.
    aliases: Vec<(String, String)>,
    /// The first IRI that Turtle cannot write, as no escape helps there.
    bad: std::cell::RefCell<Option<String>>,
}

/// Writes one instance in Turtle, or in TriG if `trig`.
pub(crate) fn write(
    ds: &Dataset,
    instance: InstanceId,
    out: &mut dyn Write,
    style: Style,
    trig: bool,
) -> Result<(), WriteError> {
    let instance = ds.instance(instance);
    let info = instance.info();
    let canonical = style == Style::Canonical;
    let mut t = Ttl {
        ds,
        canonical,
        out: String::with_capacity(PIECE * 2),
        prefixes: prefixes(ds, if canonical { &[] } else { &info.prefixes }),
        aliases: if canonical {
            vec![]
        } else {
            let pairs = info.aliases.iter();
            pairs.map(|(a, b)| (b.clone(), a.clone())).collect()
        },
        bad: std::cell::RefCell::new(None),
    };
    let mut flush = |text: &mut String, limit: usize| {
        if text.len() < limit {
            return Ok(());
        }
        let r = out.write_all(text.as_bytes());
        text.clear();
        r.map_err(|source| WriteError::Io {
            path: info.name.clone(),
            source,
        })
    };
    for (p, ns) in &t.prefixes {
        let _ = writeln!(t.out, "PREFIX {p}: <{}>", iri_text(ns));
    }
    if !canonical {
        if let Some(b) = &info.base {
            let _ = writeln!(t.out, "BASE <{}>", iri_text(b));
        }
    }
    t.out.push('\n');
    let graph = info.model.as_deref().filter(|_| trig);
    let indent = if let Some(g) = graph {
        let g = t.subject(g);
        let _ = writeln!(t.out, "{g} {{");
        "    "
    } else {
        ""
    };
    let header: Vec<_> = instance.header().collect();
    if let Some(m) = &info.model {
        let class = Vocabulary::of(header.iter().map(|s| s.predicate)).class();
        let mut values = vec![(t.name(TYPE), t.iri(&class))];
        for s in &header {
            values.push((t.name(s.predicate), t.statement(&s.value)));
        }
        let subject = t.subject(m);
        t.block(indent, &subject, values);
    }
    let mut fragments: Vec<_> = instance
        .fragments()
        .map(|f| (f.class_iri(), f.object().iri(), f))
        .collect();
    if canonical {
        fragments.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    }
    for (class, iri, f) in fragments {
        let mut values = vec![];
        if !class.is_empty() {
            values.push((t.name(TYPE), t.iri(class)));
        }
        for e in f.entries() {
            if let Some(v) = t.entry(e) {
                values.push(v);
            }
        }
        let subject = t.subject(&iri);
        t.block(indent, &subject, values);
        flush(&mut t.out, PIECE)?;
    }
    if graph.is_some() {
        t.out.push_str("}\n");
    }
    if let Some(object) = t.bad.take() {
        let message = "has characters that IRIs in Turtle do not allow".into();
        return Err(WriteError::NotRepresentable { object, message });
    }
    flush(&mut t.out, 0)
}

/// The prefixes of the file, or of the profile set in canonical style; `rdf` and `xsd` always.
fn prefixes(ds: &Dataset, source: &[(String, String)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for (p, ns) in source {
        if is_prefix(p) && out.iter().all(|x| x.0 != *p) {
            out.push((p.clone(), ns.clone()));
        }
    }
    let mut add = |p: &str, ns: &str| {
        if out.iter().any(|x| x.1 == ns) {
            return;
        }
        let mut name = if is_prefix(p) {
            p.to_owned()
        } else {
            "ns".into()
        };
        let mut n = 1;
        while out.iter().any(|x| x.0 == name) {
            name = format!("{}{n}", if is_prefix(p) { p } else { "ns" });
            n += 1;
        }
        out.push((name, ns.to_owned()));
    };
    add("rdf", RDF);
    add("xsd", XSD);
    if source.is_empty() {
        let mut all: Vec<_> = ds.profile_set().namespaces().collect();
        all.sort_by_key(|(_, ns)| *ns);
        for (p, ns) in all {
            if !ns.is_empty() {
                add(p, ns);
            }
        }
    }
    // the reader gives them sorted, so written again they stay the same
    out.sort();
    out
}

fn is_prefix(p: &str) -> bool {
    let mut c = p.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic())
        && p.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        && !p.ends_with('.')
}
/// Whether a local name can follow a prefix without escapes.
fn is_local(l: &str) -> bool {
    let mut c = l.chars();
    c.next()
        .is_some_and(|f| f.is_ascii_alphanumeric() || f == '_')
        && l.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        && !l.ends_with('.')
}
/// An IRI between `<` and `>`, with the characters Turtle does not allow there escaped.
fn iri_text(iri: &str) -> String {
    let mut out = String::with_capacity(iri.len());
    for c in iri.chars() {
        if c <= ' ' || matches!(c, '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\') {
            let _ = write!(out, "\\u{:04X}", c as u32);
        } else {
            out.push(c);
        }
    }
    out
}
fn string(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.chars().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}
/// XML Schema datatype of a primitive, or `None` for plain text.
fn datatype(p: Primitive) -> Option<&'static str> {
    Some(match p {
        Primitive::Float => "float",
        Primitive::Decimal => "decimal",
        Primitive::Integer => "integer",
        Primitive::Boolean => "boolean",
        Primitive::DateTime => "dateTime",
        Primitive::Date => "date",
        Primitive::Time => "time",
        Primitive::Duration => "duration",
        Primitive::MonthDay => "gMonthDay",
        Primitive::Iri => "anyURI",
        _ => return None,
    })
}

impl Ttl<'_> {
    /// The IRI in the namespace that the file used.
    fn outward(&self, iri: &str) -> String {
        for (ns, written) in &self.aliases {
            if let Some(local) = iri.strip_prefix(ns.as_str()) {
                return format!("{written}{local}");
            }
        }
        iri.to_owned()
    }
    /// An IRI as written between `<` and `>`; one that cannot be written is noted in `bad`.
    fn checked(&self, iri: &str, fragment: bool) -> String {
        let text = iri_text(iri);
        let absolute = !fragment && iri.contains(':');
        if text.len() != iri.len()
            || (fragment && iri.contains('#'))
            || (absolute && oxrdf::NamedNode::new(iri).is_err())
        {
            self.bad.borrow_mut().get_or_insert_with(|| iri.to_owned());
        }
        text
    }
    /// A name with a prefix if one fits, else the IRI.
    fn iri(&self, iri: &str) -> String {
        let iri = self.outward(iri);
        let mut best: Option<(&str, &str)> = None;
        for (p, ns) in &self.prefixes {
            let local = iri.strip_prefix(ns.as_str()).filter(|l| is_local(l));
            if let Some(l) = local.filter(|l| best.is_none_or(|b| l.len() < b.1.len())) {
                best = Some((p, l));
            }
        }
        match best {
            Some((p, l)) => format!("{p}:{l}"),
            None => format!("<{}>", self.checked(&iri, false)),
        }
    }
    fn name(&self, iri: &str) -> String {
        self.iri(iri)
    }
    /// An object or model: `urn:uuid:` for a UUID, `#x` for a local name.
    fn subject(&self, iri: &str) -> String {
        // a local name: `#x`, or `_x` as the store gives it
        let local = iri
            .strip_prefix('#')
            .or_else(|| iri.starts_with('_').then_some(iri))
            .or_else(|| (!iri.contains(':')).then_some(iri));
        let Some(local) = local else {
            return format!("<{}>", self.checked(iri, false));
        };
        let bare = local.strip_prefix('_').unwrap_or(local);
        if is_uuid(bare) {
            return format!("<urn:uuid:{bare}>");
        }
        format!("<#{}>", self.checked(local, true))
    }
    fn object(&self, o: ObjectId) -> String {
        self.subject(&self.ds.object_by_id(o).iri())
    }
    fn typed(&self, text: &str, datatype: Option<&str>, language: Option<&str>) -> String {
        let mut out = String::new();
        string(text, &mut out);
        if let Some(l) = language {
            let _ = write!(out, "@{l}");
        } else if let Some(d) = datatype {
            let _ = write!(out, "^^{}", self.iri(d));
        }
        out
    }
    /// Subject and values, one per line.
    fn block(&mut self, indent: &str, subject: &str, mut values: Vec<(String, String)>) {
        if self.canonical {
            // the type first, then by predicate and value
            let typed = values.first().is_some_and(|v| v.0 == self.name(TYPE));
            values[usize::from(typed)..].sort();
        }
        // a subject without statements cannot be written, and says nothing
        if values.is_empty() {
            return;
        }
        let _ = write!(self.out, "{indent}{subject}");
        for (i, (p, v)) in values.iter().enumerate() {
            let sep = if i == 0 { "\n" } else { " ;\n" };
            let _ = write!(self.out, "{sep}{indent}        {p} {v}");
        }
        self.out.push_str(" .\n\n");
    }
    fn entry(&self, e: Entry<'_>) -> Option<(String, String)> {
        let set = self.ds.profile_set();
        Some(match e {
            Entry::Attribute {
                attribute,
                value,
                source_text,
            } => (
                self.name(set.attribute(attribute).iri()),
                self.attribute(attribute, value, source_text),
            ),
            Entry::Reference { end, target } => {
                (self.name(set.end(end).iri()), self.object(target))
            }
            Entry::Undeclared(s) => (self.name(s.predicate), self.statement(&s.value)),
            _ => return None,
        })
    }
    fn attribute(&self, a: AttrId, v: Value<'_>, source: Option<&str>) -> String {
        let set = self.ds.profile_set();
        let primitive = match set.attribute(a).datatype() {
            Datatype::Primitive(p) => Some(p),
            _ => None,
        };
        let xsd = |p: Primitive| datatype(p).map(|d| format!("{XSD}{d}"));
        let given = |p: Primitive, text: &str| self.typed(text, xsd(p).as_deref(), None);
        match v {
            Value::Float(x) => {
                let decimal = primitive == Some(Primitive::Decimal);
                let mut t = String::new();
                float(x, decimal, &mut t);
                given(primitive.unwrap_or(Primitive::Float), &t)
            }
            Value::Integer(i) => match source {
                Some(s) if s != i.to_string() => given(Primitive::Integer, s),
                _ => i.to_string(),
            },
            Value::Boolean(b) => match source {
                Some(s) if s != b.to_string() => given(Primitive::Boolean, s),
                _ => b.to_string(),
            },
            Value::LangText { text, language } => self.typed(text, None, Some(language)),
            Value::Literal(l) => self.iri(set.literal(l).iri()),
            Value::Invalid(i)
                if matches!(set.attribute(a).datatype(), Datatype::Enumeration(_)) =>
            {
                self.iri(i)
            }
            Value::Text(t) => match primitive {
                Some(p) => given(p, t),
                None => self.typed(t, None, None),
            },
            Value::Invalid(t) => self.typed(t, None, None),
            Value::Compound(c) => {
                let mut values = vec![];
                if let Some(class) = c.class() {
                    values.push((self.name(TYPE), self.iri(set.class(class).iri())));
                }
                for e in c.entries() {
                    values.extend(self.entry(e));
                }
                self.nested(values)
            }
            _ => String::new(),
        }
    }
    fn statement(&self, v: &StatementValue<'_>) -> String {
        match v {
            StatementValue::Object(o) => self.object(*o),
            StatementValue::Iri(i) => match i.strip_prefix('#') {
                Some(_) => self.subject(i),
                None => self.iri(i),
            },
            StatementValue::Text {
                text,
                datatype,
                language,
            } => self.typed(text, *datatype, *language),
            StatementValue::Nested(inner) => {
                let values = inner
                    .iter()
                    .map(|Statement { predicate, value }| {
                        (self.name(predicate), self.statement(value))
                    })
                    .collect();
                self.nested(values)
            }
            _ => String::new(),
        }
    }
    /// A blank node in place: `[ p o ; … ]`.
    fn nested(&self, mut values: Vec<(String, String)>) -> String {
        if self.canonical {
            values.sort();
        }
        let inner: Vec<_> = values.iter().map(|(p, v)| format!("{p} {v}")).collect();
        format!("[ {} ]", inner.join(" ; "))
    }
}
