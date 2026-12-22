// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Turtle and TriG reader. Statements come from `oxttl` one by one; those of one subject in a row
//! make one object, which goes to [`Fill`] as CIM/XML objects do. Nothing else is kept in memory but
//! blank nodes until a statement refers to them, which `oxttl` gives after their own statements.
//!
//! The header can be anywhere in a graph, so a file is read twice: [`head`] finds the graphs, their
//! headers and the prefixes; [`objects`] reads the objects of one graph.

use crate::ReadError;
use crate::fill::{Fill, Head, Id, Names, Node, NodeValue, Property, TYPE};
use crate::header::{DCAT, DCATCIM, DM, MD};
use cimhare_meta::SourceLocation;
use cimhare_store::Spelling;
use hashbrown::{HashMap, HashSet};
use oxrdf::{GraphName, NamedOrBlankNode, Quad, Term};
use oxttl::{TriGParser, TurtleParseError};
use std::io::BufRead;

/// Base of relative IRIs in a file without one; they are given back as written, `#_x`.
const NO_BASE: &str = "urn:cimhare:no-base";
const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
const LANG_STRING: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#langString";

fn parse(input: &mut dyn BufRead) -> oxttl::trig::ReaderTriGParser<&mut dyn BufRead> {
    // NO_BASE is a valid IRI, so this cannot fail
    let p = TriGParser::new().with_base_iri(NO_BASE).unwrap_or_default();
    p.for_reader(input)
}

fn error(file: &str, e: TurtleParseError) -> ReadError {
    match e {
        TurtleParseError::Io(source) => ReadError::Io {
            path: file.into(),
            source,
        },
        TurtleParseError::Syntax(e) => ReadError::Syntax {
            location: SourceLocation {
                source: file.into(),
                line: e.location().start.line as u32 + 1,
            },
            message: e.message().into(),
        },
    }
}

/// A graph: `None` for the default graph.
fn graph(g: &GraphName) -> Option<String> {
    match g {
        GraphName::NamedNode(n) => Some(n.as_str().to_owned()),
        GraphName::BlankNode(b) => Some(format!("_:{}", b.as_str())),
        GraphName::DefaultGraph => None,
    }
}

#[derive(PartialEq, Eq, Clone)]
enum Subject {
    Iri(String),
    Blank(String),
}

/// What turns statements into properties: names, base and namespace aliases.
struct Terms<'a> {
    names: Names,
    /// Base of relative IRIs, which are given back without it.
    base: String,
    aliases: &'a [(String, String)],
    /// Which aliases were used.
    used: Vec<bool>,
}

impl Terms<'_> {
    /// An IRI as the reader of CIM/XML would give it: `#x` if relative.
    fn iri(&self, iri: &str) -> String {
        match iri.strip_prefix(self.base.as_str()) {
            Some(rest) if rest.starts_with('#') => rest.to_owned(),
            _ => iri.to_owned(),
        }
    }
    /// An IRI of the profiles: a namespace alias replaced.
    fn named(&mut self, iri: &str) -> String {
        for (i, (alias, target)) in self.aliases.iter().enumerate() {
            if let Some(rest) = iri.strip_prefix(alias.as_str()) {
                self.used[i] = true;
                return format!("{target}{rest}");
            }
        }
        iri.to_owned()
    }
    fn subject(&self, s: &NamedOrBlankNode) -> Subject {
        match s {
            NamedOrBlankNode::NamedNode(n) => Subject::Iri(self.iri(n.as_str())),
            NamedOrBlankNode::BlankNode(b) => Subject::Blank(b.as_str().to_owned()),
        }
    }
    /// The property of a statement.
    fn property(&mut self, q: Quad) -> Property {
        let predicate = self.named(q.predicate.as_str());
        let name = self.names.add(&predicate);
        let value = match q.object {
            Term::NamedNode(n) if predicate == TYPE => NodeValue::Reference(self.named(n.as_str())),
            Term::NamedNode(n) => NodeValue::Reference(self.iri(n.as_str())),
            // a class with no name: unknown, as any other
            Term::BlankNode(b) if predicate == TYPE => {
                NodeValue::Reference(format!("_:{}", b.as_str()))
            }
            // nested later by `nest`, once its statements are read: oxttl gives the first
            // statement of `[ … ]` before the one naming it, the others after
            Term::BlankNode(b) => NodeValue::Local(format!("_:{}", b.as_str())),
            Term::Literal(l) => {
                let datatype = l.datatype().as_str();
                let plain = datatype == XSD_STRING || datatype == LANG_STRING;
                NodeValue::Text {
                    datatype: (!plain).then(|| datatype.to_owned()),
                    language: l.language().map(str::to_owned),
                    text: l.value().to_owned(),
                }
            }
            #[allow(unreachable_patterns)]
            _ => NodeValue::Reference(String::new()),
        };
        Property {
            name,
            line: 0,
            value,
        }
    }
}

/// Nests the blank nodes that `properties` name and whose statements were read.
fn nest(properties: &mut [Property], blanks: &mut HashMap<String, Node>, names: &mut Names) {
    for p in properties {
        let NodeValue::Local(label) = &p.value else {
            continue;
        };
        let Some(b) = blanks.remove(label.trim_start_matches("_:")) else {
            continue;
        };
        let mut inner = b.properties;
        nest(&mut inner, blanks, names);
        let mut n = node(&Subject::Blank(String::new()), inner, None, names);
        n.id = Id::None;
        p.value = NodeValue::Node(n);
    }
}

fn id(s: &Subject) -> Id {
    match s {
        Subject::Iri(i) if i.starts_with('#') => Id::Iri(i.clone(), Spelling::AboutFragment),
        Subject::Iri(i) if i.starts_with("urn:uuid:") => Id::Iri(i.clone(), Spelling::AboutUrn),
        Subject::Iri(i) => Id::Iri(i.clone(), Spelling::AboutIri),
        Subject::Blank(b) => Id::Local(b.clone()),
    }
}

/// Makes a node: its class is the first `rdf:type`, or `class` if given and among them.
fn node(
    subject: &Subject,
    mut properties: Vec<Property>,
    class: Option<&str>,
    names: &mut Names,
) -> Node {
    let is_type = |p: &Property, names: &Names| names.iri(p.name) == TYPE;
    let at = properties.iter().position(|p| {
        is_type(p, names)
            && match (&p.value, class) {
                (NodeValue::Reference(r), Some(c)) => r == c,
                (NodeValue::Reference(_), None) => true,
                _ => false,
            }
    });
    let class = at.and_then(|i| match properties.remove(i).value {
        NodeValue::Reference(r) => Some(names.add(&r)),
        _ => None,
    });
    Node {
        class,
        id: id(subject),
        properties,
        line: 0,
    }
}

/// One graph while reading heads.
#[derive(Default)]
struct GraphHead {
    graph: Option<String>,
    header: Option<(Subject, Node)>,
    is_difference: bool,
    /// Properties of the subject being read, until it turns out to be the header.
    run: Option<(Subject, Vec<Property>)>,
    blanks: HashMap<String, Node>,
}

/// Reads the graphs of a file, with their headers. A file with no named graph has one, the default
/// graph; the default graph of a file with named graphs is an instance only if it has statements.
pub(crate) fn head(file: &str, input: &mut dyn BufRead) -> Result<Vec<Head>, ReadError> {
    let mut parser = parse(input);
    let mut terms = Terms {
        names: Names::default(),
        base: NO_BASE.into(),
        aliases: &[],
        used: vec![],
    };
    let classes = [
        format!("{MD}FullModel"),
        format!("{DCAT}Dataset"),
        format!("{DM}DifferenceModel"),
        format!("{DCATCIM}DifferenceSet"),
    ];
    let mut graphs: Vec<GraphHead> = vec![];
    for q in parser.by_ref() {
        let q = q.map_err(|e| error(file, e))?;
        let name = graph(&q.graph_name);
        let g = match graphs.iter().position(|g| g.graph == name) {
            Some(i) => &mut graphs[i],
            None => {
                graphs.push(GraphHead {
                    graph: name,
                    ..GraphHead::default()
                });
                let last = graphs.len() - 1;
                &mut graphs[last]
            }
        };
        let subject = terms.subject(&q.subject);
        let header_class = match &q.object {
            Term::NamedNode(n) if q.predicate.as_str() == TYPE => {
                classes.iter().position(|c| c == n.as_str())
            }
            _ => None,
        };
        let property = terms.property(q);
        if let Subject::Blank(b) = &subject {
            let n = g.blanks.entry(b.clone()).or_insert_with(|| Node {
                id: Id::Local(b.clone()),
                ..Node::default()
            });
            n.properties.push(property);
            continue;
        }
        if let Some((s, h)) = &mut g.header
            && *s == subject
        {
            h.properties.push(property);
            continue;
        }
        if g.run.as_ref().is_none_or(|r| r.0 != subject) {
            g.run = Some((subject.clone(), vec![]));
        }
        let Some(run) = g.run.as_mut() else {
            continue;
        };
        run.1.push(property);
        if let (Some(c), None) = (header_class, &g.header) {
            let properties = std::mem::take(&mut run.1);
            g.is_difference = c >= 2;
            let n = node(&subject, properties, Some(&classes[c]), &mut terms.names);
            g.header = Some((subject, n));
            g.run = None;
        }
    }
    let base = parser
        .base_iri()
        .filter(|b| *b != NO_BASE)
        .map(str::to_owned);
    // oxttl does not keep their order
    let mut prefixes: Vec<(String, String)> = parser
        .prefixes()
        .map(|(p, n)| (p.to_owned(), n.to_owned()))
        .collect();
    prefixes.sort();
    if graphs.is_empty() {
        graphs.push(GraphHead::default());
    }
    let several = graphs.len() > 1;
    let (stem, extension) = file.rsplit_once('.').unwrap_or((file, ""));
    let mut out = vec![];
    for (i, mut g) in graphs.into_iter().enumerate() {
        if let Some((_, h)) = &mut g.header {
            nest(&mut h.properties, &mut g.blanks, &mut terms.names);
        }
        out.push(Head {
            names: terms.names.clone(),
            prefixes: prefixes.clone(),
            base: base.clone(),
            header: g.header.map(|h| h.1),
            is_difference: g.is_difference,
            graph: g.graph,
            name: several.then(|| format!("{stem}-{}.{extension}", i + 1)),
        });
    }
    Ok(out)
}

/// Reads the objects of the graph of `fill`'s head, leaving out its header.
pub(crate) fn objects(
    file: &str,
    input: &mut dyn BufRead,
    graph_name: Option<&str>,
    header: Option<&str>,
    base: Option<&str>,
    aliases: &[(String, String)],
    fill: &mut Fill<'_>,
) -> Result<(), ReadError> {
    let mut terms = Terms {
        names: std::mem::take(&mut fill.names),
        base: base.unwrap_or(NO_BASE).to_owned(),
        aliases,
        used: vec![false; aliases.len()],
    };
    let header = header.map(|h| Subject::Iri(h.to_owned()));
    let mut blanks: HashMap<String, Node> = HashMap::new();
    // blank nodes inside the header, which are not objects
    let mut skipped: HashSet<String> = HashSet::new();
    let mut run: Option<(Subject, Vec<Property>)> = None;
    // `fill` needs the names too: they are lent to it for each object
    let flush = |run: Option<(Subject, Vec<Property>)>,
                 terms: &mut Terms<'_>,
                 blanks: &mut HashMap<String, Node>,
                 fill: &mut Fill<'_>| {
        let Some((s, mut properties)) = run else {
            return Ok(());
        };
        // a blank node whose statements came after the one that names it
        nest(&mut properties, blanks, &mut terms.names);
        let n = node(&s, properties, None, &mut terms.names);
        std::mem::swap(&mut terms.names, &mut fill.names);
        let done = fill.node(&n);
        std::mem::swap(&mut terms.names, &mut fill.names);
        done
    };
    for q in parse(input) {
        let q = q.map_err(|e| error(file, e))?;
        if graph(&q.graph_name).as_deref() != graph_name {
            continue;
        }
        let subject = terms.subject(&q.subject);
        let in_header = match &subject {
            Subject::Blank(b) => skipped.contains(b),
            s => header.as_ref() == Some(s),
        };
        if in_header {
            // nested values of the header are not objects
            if let Term::BlankNode(b) = &q.object {
                skipped.insert(b.as_str().to_owned());
            }
            continue;
        }
        let property = terms.property(q);
        if let Subject::Blank(b) = &subject {
            let n = blanks.entry(b.clone()).or_insert_with(|| Node {
                id: Id::Local(b.clone()),
                ..Node::default()
            });
            n.properties.push(property);
            continue;
        }
        if run.as_ref().is_none_or(|r| r.0 != subject) {
            flush(run.take(), &mut terms, &mut blanks, fill)?;
            run = Some((subject, vec![]));
        }
        if let Some(r) = run.as_mut() {
            r.1.push(property);
        }
    }
    flush(run.take(), &mut terms, &mut blanks, fill)?;
    // those of the header, and those they name, read before the header named them
    let mut drop: Vec<String> = skipped.into_iter().collect();
    while let Some(label) = drop.pop() {
        if let Some(n) = blanks.remove(&label) {
            for p in n.properties {
                if let NodeValue::Local(l) = p.value {
                    drop.push(l.trim_start_matches("_:").to_owned());
                }
            }
        }
    }
    // blank nodes that nothing nests are objects of their own
    let mut labels: Vec<_> = blanks.keys().cloned().collect();
    labels.sort();
    for label in labels {
        // nested meanwhile in another one
        let Some(n) = blanks.remove(&label) else {
            continue;
        };
        let run = Some((Subject::Blank(label), n.properties));
        flush(run, &mut terms, &mut blanks, fill)?;
    }
    for (i, used) in terms.used.iter().enumerate() {
        if *used {
            fill.alias(i, 0)?;
        }
    }
    fill.names = terms.names;
    Ok(())
}
