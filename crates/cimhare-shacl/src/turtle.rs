// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The report as the standard has it: `sh:ValidationReport`, in Turtle.

use crate::graph::{RDF, SH};
use crate::shape::{Path, ShapeId};
use crate::{Report, Severity, ValidationResult};
use cimhare_query::{Cell, Node, Triples};
use cimhare_store::Dataset;
use hashbrown::HashMap;
use oxrdf::{BlankNode, Literal, NamedNode, NamedNodeRef, NamedOrBlankNode, Term, TripleRef};
use oxttl::TurtleSerializer;
use oxttl::turtle::WriterTurtleSerializer;
use std::io::{self, Write};

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

fn iri(namespace: &str, name: &str) -> NamedNode {
    NamedNode::new_unchecked(format!("{namespace}{name}"))
}
/// The node for an IRI that a file gives. Identifiers such as `_1` are relative ones, and characters that no IRI can have
/// are written as RDF/XML readers do.
fn node(iri: &str) -> Term {
    let has_scheme = iri.split_once(':').is_some_and(|(scheme, _)| {
        let mut all = scheme.chars();
        all.next().is_some_and(|c| c.is_ascii_alphabetic())
            && all.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    let mut out = String::from(if has_scheme || iri.starts_with('#') {
        ""
    } else {
        "#"
    });
    for c in iri.chars() {
        match c {
            '\0'..=' ' | '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\' => {
                out += &format!("%{:02X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    NamedNode::new_unchecked(out).into()
}
fn typed(text: String, datatype: &str) -> Term {
    Literal::new_typed_literal(text, NamedNode::new_unchecked(datatype)).into()
}

struct Writer<W: Write> {
    to: WriterTurtleSerializer<W>,
    /// The nodes of paths, which results of the same shape share.
    paths: HashMap<(usize, ShapeId), Term>,
    nodes: usize,
}
impl<W: Write> Writer<W> {
    fn add(&mut self, s: &NamedOrBlankNode, p: NamedNodeRef<'_>, o: &Term) -> io::Result<()> {
        self.to.serialize_triple(TripleRef::new(s, p, o))
    }
    fn sh(&mut self, s: &NamedOrBlankNode, name: &str, o: &Term) -> io::Result<()> {
        self.add(s, iri(SH, name).as_ref(), o)
    }
    fn kind(&mut self, s: &NamedOrBlankNode, name: &str) -> io::Result<()> {
        self.add(s, iri(RDF, "type").as_ref(), &iri(SH, name).into())
    }
    fn node(&mut self) -> BlankNode {
        self.nodes += 1;
        BlankNode::new_unchecked(format!("path{}", self.nodes))
    }
    fn list(&mut self, all: Vec<Term>) -> io::Result<Term> {
        let mut rest: Term = iri(RDF, "nil").into();
        for x in all.into_iter().rev() {
            let node = self.node();
            let s = node.clone().into();
            self.add(&s, iri(RDF, "first").as_ref(), &x)?;
            self.add(&s, iri(RDF, "rest").as_ref(), &rest)?;
            rest = node.into();
        }
        Ok(rest)
    }
    fn path(&mut self, p: &Path<Term>) -> io::Result<Term> {
        let (name, of) = match p {
            Path::Property(p) => return Ok(p.clone()),
            Path::Sequence(all) => {
                let all = all.iter().map(|p| self.path(p)).collect::<Result<_, _>>()?;
                return self.list(all);
            }
            Path::Alternative(all) => {
                let all = all.iter().map(|p| self.path(p)).collect::<Result<_, _>>()?;
                ("alternativePath", self.list(all)?)
            }
            Path::Inverse(p) => ("inversePath", self.path(p)?),
            Path::ZeroOrMore(p) => ("zeroOrMorePath", self.path(p)?),
            Path::OneOrMore(p) => ("oneOrMorePath", self.path(p)?),
            Path::ZeroOrOne(p) => ("zeroOrOnePath", self.path(p)?),
        };
        let node = self.node();
        self.sh(&node.clone().into(), name, &of)?;
        Ok(node.into())
    }
}

/// The RDF term of a value. `datatype` is there if it is not the one that the value usually has.
fn term(c: &Cell, datatype: Option<&str>, ds: &Dataset) -> Term {
    let typed = |text: String, name: &str| match datatype {
        Some(d) => typed(text, d),
        None => typed(text, &format!("{XSD}{name}")),
    };
    match c {
        Cell::Object(o) => node(&ds.object_by_id(*o).iri()),
        Cell::Literal(l) => NamedNode::new_unchecked(ds.profile_set().literal(*l).iri()).into(),
        Cell::Iri(i) => node(i),
        Cell::Blank(label) => BlankNode::new_unchecked(label).into(),
        Cell::Float(x) if x.is_infinite() => {
            typed(if *x > 0.0 { "INF" } else { "-INF" }.into(), "float")
        }
        Cell::Float(x) => typed(x.to_string(), "float"),
        Cell::Integer(i) => typed(i.to_string(), "integer"),
        Cell::Boolean(b) => typed(b.to_string(), "boolean"),
        Cell::LangText { text, language } => {
            Literal::new_language_tagged_literal_unchecked(text, language.to_ascii_lowercase())
                .into()
        }
        c => typed(c.text(ds), "string"),
    }
}
/// The node of a shape, by its label.
fn shape(label: &str) -> Term {
    match label.strip_prefix("_:") {
        Some(b) => BlankNode::new_unchecked(b).into(),
        None => node(label),
    }
}
/// The datatype of a value, if [`term`] could not tell.
pub(crate) fn datatype<'d>(t: &Triples<'d>, n: &Node<'d>, c: &Cell) -> Option<Box<str>> {
    let usual = match c {
        Cell::Float(_) => "float",
        Cell::Text(_) => "string",
        _ => return None,
    };
    let Term::Literal(l) = t.term(n) else {
        return None;
    };
    let d = l.datatype().as_str();
    (d.strip_prefix(XSD) != Some(usual)).then(|| d.into())
}

/// See [`Report::to_turtle`].
pub(crate) fn write(r: &Report, ds: &Dataset, mut out: &mut dyn Write) -> io::Result<()> {
    for (file, n) in r.not_run() {
        let instance = n.instance().map(|i| &*ds.instance(i).info().name);
        let about = [file, n.shape(), instance].into_iter().flatten();
        let about: Vec<_> = about.chain([n.reason()]).collect();
        // on one line, whatever a file has in its names
        let line = about.join(": ").replace(|c: char| c.is_control(), " ");
        writeln!(out, "# not checked: {line}")?;
    }
    let mut to = TurtleSerializer::new();
    for (name, namespace) in [("sh", SH), ("xsd", XSD), ("rdf", RDF)] {
        to = to.with_prefix(name, namespace).map_err(io::Error::other)?;
    }
    let mut w = Writer {
        to: to.for_writer(&mut out),
        paths: HashMap::new(),
        nodes: 0,
    };
    let result = |n: usize| BlankNode::new_unchecked(format!("result{n}"));
    let report: NamedOrBlankNode = BlankNode::new_unchecked("report").into();
    w.kind(&report, "ValidationReport")?;
    let conforms = typed(r.conforms().to_string(), &format!("{XSD}boolean"));
    w.sh(&report, "conforms", &conforms)?;
    for n in 0..r.len() {
        w.sh(&report, "result", &result(n).into())?;
    }
    for (n, x) in r.results().enumerate() {
        w.result(&result(n).into(), x, ds)?;
    }
    w.to.finish()?;
    Ok(())
}
impl<W: Write> Writer<W> {
    fn result(
        &mut self,
        s: &NamedOrBlankNode,
        x: ValidationResult<'_>,
        ds: &Dataset,
    ) -> io::Result<()> {
        let f = x.found;
        // before the result, as it has nodes of its own
        let at = (f.file, f.shape);
        let path = match (&f.property, &x.data().path) {
            (Some(p), _) => Some(node(p)),
            (None, None) => None,
            (None, Some(p)) => Some(match self.paths.get(&at) {
                Some(known) => known.clone(),
                None => {
                    let new = self.path(p)?;
                    self.paths.insert(at, new.clone());
                    new
                }
            }),
        };
        self.kind(s, "ValidationResult")?;
        self.sh(
            s,
            "focusNode",
            &term(&f.focus, f.focus_datatype.as_deref(), ds),
        )?;
        if let Some(p) = path {
            self.sh(s, "resultPath", &p)?;
        }
        if let Some(v) = &f.value {
            self.sh(s, "value", &term(v, f.datatype.as_deref(), ds))?;
        }
        let severity = match x.severity() {
            Severity::Other(iri) => NamedNode::new_unchecked(iri),
            s => iri(SH, s.name()),
        };
        self.sh(s, "resultSeverity", &severity.into())?;
        let message = Literal::new_simple_literal(x.message()).into();
        self.sh(s, "resultMessage", &message)?;
        let component = format!("{}ConstraintComponent", x.constraint());
        let component = iri(SH, &component).into();
        self.sh(s, "sourceConstraintComponent", &component)?;
        self.sh(s, "sourceShape", &shape(&x.data().label))
    }
}
