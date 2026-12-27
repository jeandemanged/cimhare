// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The triples of a shape file.

use hashbrown::{HashMap, HashSet};
use oxrdf::{BlankNode, Literal, NamedNode, NamedOrBlankNode, Term, Triple};
use oxttl::TurtleParser;

pub(crate) const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub(crate) const SH: &str = "http://www.w3.org/ns/shacl#";
pub(crate) const OWL: &str = "http://www.w3.org/2002/07/owl#";
pub(crate) const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

/// Triples by subject, in the order of the file.
#[derive(Default, Clone, Debug)]
pub(crate) struct Graph {
    nodes: HashMap<Term, Vec<(NamedNode, Term)>>,
    order: Vec<Term>,
}

impl Graph {
    /// Reads Turtle. `n` keeps the blank nodes of files apart.
    pub fn read(data: &[u8], n: usize) -> Result<Graph, String> {
        // so that a file can use relative IRIs without saying what they are relative to
        let parser = TurtleParser::new().with_base_iri("http://cimhare.invalid/");
        let parser = parser.map_err(|e| e.to_string())?;
        let mut names: HashMap<BlankNode, BlankNode> = HashMap::new();
        let mut name = |b: BlankNode| {
            let next = names.len();
            let new = names.entry(b);
            new.or_insert_with(|| BlankNode::new_unchecked(format!("s{n}x{next}")))
                .clone()
        };
        let mut g = Graph::default();
        for t in parser.for_slice(data) {
            let Triple {
                subject,
                predicate,
                object,
            } = t.map_err(|e| e.to_string())?;
            let s = match subject {
                NamedOrBlankNode::NamedNode(n) => n.into(),
                NamedOrBlankNode::BlankNode(b) => name(b).into(),
            };
            let o = match object {
                Term::BlankNode(b) => name(b).into(),
                o => o,
            };
            g.add(s, predicate, o);
        }
        Ok(g)
    }
    fn add(&mut self, s: Term, p: NamedNode, o: Term) {
        let of = self.nodes.entry_ref(&s).or_insert_with(|| {
            self.order.push(s.clone());
            vec![]
        });
        // few enough for each node, except in a file that is not meant to be read
        if of.len() > 1000 || !of.iter().any(|x| x.0 == p && x.1 == o) {
            of.push((p, o));
        }
    }
    /// Adds what another one says.
    pub fn merge(&mut self, other: &Graph) {
        for s in &other.order {
            for (p, o) in other.of(s) {
                self.add(s.clone(), p.clone(), o.clone());
            }
        }
    }

    pub fn subjects(&self) -> impl Iterator<Item = &Term> {
        self.order.iter()
    }
    /// All properties and values of a node.
    pub fn of(&self, s: &Term) -> &[(NamedNode, Term)] {
        self.nodes.get(s).map_or(&[], Vec::as_slice)
    }
    /// The values of a property, by namespace and name.
    pub fn values<'g>(
        &'g self,
        s: &Term,
        namespace: &'g str,
        name: &'g str,
    ) -> impl Iterator<Item = &'g Term> {
        self.of(s)
            .iter()
            .filter(move |(p, _)| p.as_str().strip_prefix(namespace) == Some(name))
            .map(|(_, o)| o)
    }
    pub fn sh<'g>(&'g self, s: &Term, name: &'g str) -> impl Iterator<Item = &'g Term> {
        self.values(s, SH, name)
    }
    pub fn has_type(&self, s: &Term, namespace: &str, name: &str) -> bool {
        self.values(s, RDF, "type").any(
            |t| matches!(t, Term::NamedNode(n) if n.as_str().strip_prefix(namespace) == Some(name)),
        )
    }
    /// The elements of a list. `None` if it is not one.
    pub fn list(&self, head: &Term) -> Option<Vec<Term>> {
        let (mut out, mut seen) = (vec![], HashSet::new());
        let mut at = head;
        loop {
            if matches!(at, Term::NamedNode(n) if n.as_str().strip_prefix(RDF) == Some("nil")) {
                return Some(out);
            }
            if !seen.insert(at) {
                return None;
            }
            out.push(self.values(at, RDF, "first").next()?.clone());
            at = self.values(at, RDF, "rest").next()?;
        }
    }
}

pub(crate) fn literal(t: &Term) -> Option<&Literal> {
    match t {
        Term::Literal(l) => Some(l),
        _ => None,
    }
}
pub(crate) fn iri(t: &Term) -> Option<&NamedNode> {
    match t {
        Term::NamedNode(n) => Some(n),
        _ => None,
    }
}
