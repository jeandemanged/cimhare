// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The dataset as RDF, for code that looks at single triples instead of running queries.

use crate::term::*;
use crate::view::{Around, Scope, View, Wanted};
use crate::{Cell, Values};
use cimhare_meta::{Primitive, PropertyId};
use cimhare_store::{Dataset, InstanceId};
use hashbrown::{HashMap, HashSet};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

/// The triples of a dataset, as a query sees them: see the [crate documentation](crate). For one thread; it takes
/// a moment to make, and nothing to clone.
#[derive(Clone)]
pub struct Triples<'d> {
    pub(crate) view: View<'d>,
    kind: Node<'d>,
    parts: Parts,
}
/// One for the same instances: the view finds its indexes by the address of the scope, so that must not be used again
/// for another one.
type Parts = Rc<RefCell<HashMap<Vec<InstanceId>, Part>>>;

/// Some instances of a dataset: the methods of [`Triples`] give only what these say.
#[derive(Clone, Debug)]
pub struct Part(pub(crate) Scope);

/// What a shape sees, with its paths and its queries: some instances, and what they refer to in others, of which only
/// the classes are there, or the header of a model.
#[derive(Clone, Copy, Debug)]
pub struct Sees<'p> {
    /// The instances that it is for.
    pub part: &'p Part,
    /// Where the classes are looked up, with the same instances.
    pub types: &'p Part,
    /// Where the headers are looked up, with the same instances.
    pub all: &'p Part,
}
impl<'p> From<&'p Part> for Sees<'p> {
    /// Nothing else.
    fn from(part: &'p Part) -> Self {
        let (types, all) = (part, part);
        Sees { part, types, all }
    }
}
impl Sees<'_> {
    pub(crate) fn around(&self) -> Around {
        Around {
            scope: self.part.0.clone(),
            types: self.types.0.clone(),
            all: self.all.0.clone(),
        }
    }
}

/// A node of the graph, equal exactly if it is the same RDF term.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Node<'d>(pub(crate) Term<'d>);

/// The three kinds of RDF terms.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeKind {
    /// Objects, classes, values of enumerations and everything else with a name.
    Iri,
    /// Compounds and nested elements.
    Blank,
    /// Text, numbers, dates.
    Literal,
}

impl<'d> Triples<'d> {
    /// All of a dataset, with the types of the profiles.
    pub fn new(ds: &'d Dataset) -> Triples<'d> {
        Triples {
            view: View::new(ds, None, Values::Typed, crate::Graphs::Models),
            kind: Node(Term::Type),
            parts: Parts::default(),
        }
        .with_type()
    }
    fn with_type(mut self) -> Self {
        self.kind = self.iri(TYPE);
        self
    }
    /// The same with more triples, as if an instance said them: a dataset cannot hold all of RDF, which the tests of
    /// the standards need.
    #[doc(hidden)]
    pub fn with_more(self, instance: InstanceId, more: &[oxrdf::Triple]) -> Triples<'d> {
        let view = self.view.with_more(instance, more);
        Triples { view, ..self }.with_type()
    }
    /// Some of its instances.
    pub fn part(&self, instances: &[InstanceId]) -> Part {
        let mut ids = instances.to_vec();
        ids.sort_unstable();
        ids.dedup();
        let mut parts = self.parts.borrow_mut();
        let part = parts.entry_ref(&ids[..]);
        let new = || Part(Scope::of(instances.iter().copied()));
        part.or_insert_with(new).clone()
    }
    /// The node for a term, which need not be in the dataset.
    pub fn node(&self, t: oxrdf::Term) -> Node<'d> {
        Node(self.view.intern(t))
    }
    /// The node for an IRI.
    pub fn iri(&self, iri: &str) -> Node<'d> {
        Node(
            self.view
                .intern(oxrdf::NamedNode::new_unchecked(iri).into()),
        )
    }
    /// The term.
    pub fn term(&self, n: &Node<'d>) -> oxrdf::Term {
        self.view.term(&n.0)
    }
    /// The value for a result.
    pub fn cell(&self, n: &Node<'d>) -> Cell {
        self.view.cell(self.view.term(&n.0))
    }
    /// The same as text for people: the local name of a value of an enumeration, not its IRI.
    pub fn label(&self, n: &Node<'d>) -> String {
        self.cell(n).text(self.view.dataset())
    }
    /// The text of a literal or an IRI, as `STR` gives it. Empty for blank nodes.
    pub fn text(&self, n: &Node<'d>) -> String {
        match self.term(n) {
            oxrdf::Term::NamedNode(n) => n.into_string(),
            oxrdf::Term::Literal(l) => l.value().to_owned(),
            oxrdf::Term::BlankNode(_) => String::new(),
        }
    }
    /// Whether the profile set, or a header, or anything in the dataset has this property.
    pub fn knows_property(&self, iri: &str) -> bool {
        self.view.knows_property(iri)
    }
    /// The same for a class.
    pub fn knows_class(&self, iri: &str) -> bool {
        self.view.knows_class(iri)
    }

    fn find(
        &self,
        s: Option<&Node<'d>>,
        p: Option<&Node<'d>>,
        o: Option<&Node<'d>>,
        part: &Part,
    ) -> impl Iterator<Item = (Term<'d>, Term<'d>, Term<'d>)> + use<'d> {
        let term = |n: Option<&Node<'d>>| n.map(|n| n.0.clone());
        let (s, p, o) = (term(s), term(p), term(o));
        let w = Wanted {
            s: s.as_ref(),
            p: p.as_ref(),
            o: o.as_ref(),
        };
        self.view.find(w, &part.0, true)
    }
    /// The values of a property of a node, each once.
    pub fn values(&self, s: &Node<'d>, p: &Node<'d>, part: &Part) -> Vec<Node<'d>> {
        if let Some(found) = self.view.declared_values(&s.0, &p.0, &part.0) {
            return found.into_iter().map(Node).collect();
        }
        self.find(Some(s), Some(p), None, part)
            .map(|t| Node(t.2))
            .collect()
    }
    /// The same with what the instances refer to in others.
    pub fn values_seen(&self, s: &Node<'d>, p: &Node<'d>, sees: Sees<'_>) -> Vec<Node<'d>> {
        let all = self.view.values_around(&s.0, &p.0, &sees.around());
        all.into_iter().map(Node).collect()
    }
    /// The nodes with a value of a property, each once, with what the instances refer to in others.
    pub fn subjects_seen(&self, p: &Node<'d>, o: &Node<'d>, sees: Sees<'_>) -> Vec<Node<'d>> {
        let w = Wanted {
            s: None,
            p: Some(&p.0),
            o: Some(&o.0),
        };
        let all = self.view.find_around(w, &sees.around(), true);
        let mut all: Vec<_> = all.map(|t| Node(t.0)).collect();
        once(&mut all);
        all
    }
    /// The nodes that have a value of a property, or any value, each once.
    pub fn subjects(&self, p: &Node<'d>, o: Option<&Node<'d>>, part: &Part) -> Vec<Node<'d>> {
        let mut all: Vec<_> = self
            .find(None, Some(p), o, part)
            .map(|t| Node(t.0))
            .collect();
        once(&mut all);
        all
    }
    /// The property and value of all triples of a node.
    pub fn statements(&self, s: &Node<'d>, part: &Part) -> Vec<(Node<'d>, Node<'d>)> {
        self.find(Some(s), None, None, part)
            .map(|t| (Node(t.1), Node(t.2)))
            .collect()
    }
    /// The nodes of exactly this class, each once.
    pub fn of_class(&self, class: &Node<'d>, part: &Part) -> Vec<Node<'d>> {
        self.subjects(&self.kind, Some(class), part)
    }
    /// Whether a node is the model of an instance.
    pub fn is_model(&self, n: &Node<'d>) -> bool {
        self.view.is_model(&n.0)
    }
    /// Whether a node is `rdf:type`.
    pub fn is_type(&self, n: &Node<'d>) -> bool {
        *n == self.kind
    }
    /// A class and all its subclasses in the profile set.
    pub fn subclasses(&self, class: &Node<'d>) -> Vec<Node<'d>> {
        let all = self.view.with_subclasses(&class.0);
        all.into_iter().map(Node).collect()
    }
    /// Whether a class is another one or below it.
    pub fn is_subclass(&self, class: &Node<'d>, of: &Node<'d>) -> bool {
        self.view.is_subclass(&class.0, &of.0)
    }
    /// Whether a node has a class or one of its subclasses.
    pub fn is_a(&self, n: &Node<'d>, class: &Node<'d>, part: &Part) -> bool {
        if matches!(n.kind(), NodeKind::Literal) {
            return false;
        }
        let of = self.values(n, &self.kind, part);
        of.iter().any(|c| self.view.is_subclass(&c.0, &class.0))
    }
}
/// Drops repeated nodes.
fn once(all: &mut Vec<Node<'_>>) {
    if all.len() > 1 {
        let mut seen = HashSet::with_capacity(all.len());
        all.retain(|n| seen.insert(n.clone()));
    }
}

/// The primitive with a parser that accepts exactly its valid text.
fn valid(text: &str, p: Primitive) -> bool {
    let t = text.trim();
    match p {
        Primitive::Date => t.parse::<oxsdatatypes::Date>().is_ok(),
        Primitive::Time => t.parse::<oxsdatatypes::Time>().is_ok(),
        Primitive::Duration => t.parse::<oxsdatatypes::Duration>().is_ok(),
        Primitive::MonthDay => t.parse::<oxsdatatypes::GMonthDay>().is_ok(),
        // too large to calculate with
        Primitive::Integer => {
            let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
        }
        // these would not be text if they were valid
        Primitive::Float | Primitive::Decimal | Primitive::Boolean | Primitive::DateTime => false,
        _ => true,
    }
}

/// Whether a number is in the range of a type derived from `xsd:integer`. `None` if that is no such type. Numbers too
/// large for `n` are its limit.
fn fits(n: i128, name: &str) -> Option<bool> {
    let bits = |b: u32| Some((-(1i128 << (b - 1))..1i128 << (b - 1)).contains(&n));
    let unsigned = |b: u32| Some((0..1i128 << b).contains(&n));
    match name {
        "nonNegativeInteger" => Some(n >= 0),
        "positiveInteger" => Some(n > 0),
        "nonPositiveInteger" => Some(n <= 0),
        "negativeInteger" => Some(n < 0),
        "long" => bits(64),
        "int" => bits(32),
        "short" => bits(16),
        "byte" => bits(8),
        "unsignedLong" => unsigned(64),
        "unsignedInt" => unsigned(32),
        "unsignedShort" => unsigned(16),
        "unsignedByte" => unsigned(8),
        _ => None,
    }
}
/// The same for text, which must be an integer.
fn integer_fits(text: &str, name: &str) -> bool {
    let text = text.trim();
    let limit = match text.starts_with('-') {
        true => i128::MIN,
        false => i128::MAX,
    };
    valid(text, Primitive::Integer) && fits(text.parse().unwrap_or(limit), name) == Some(true)
}
/// The number of a literal of such a type.
fn derived(t: &oxrdf::Term) -> Option<f64> {
    let oxrdf::Term::Literal(l) = t else {
        return None;
    };
    let n: i128 = l.value().trim().parse().ok()?;
    let name = l.datatype().as_str().strip_prefix(XSD)?;
    fits(n, name)?.then_some(n as f64)
}

impl Node<'_> {
    /// What kind of term it is.
    pub fn kind(&self) -> NodeKind {
        match &self.0 {
            Term::Object(_)
            | Term::Model(_)
            | Term::Type
            | Term::SubClassOf
            | Term::Class(_)
            | Term::Property(_)
            | Term::Literal(_)
            | Term::Iri(_) => NodeKind::Iri,
            Term::Blank(_) => NodeKind::Blank,
            Term::Other(t) if !matches!(**t, oxrdf::Term::Literal(_)) => NodeKind::Blank,
            _ => NodeKind::Literal,
        }
    }
    /// Whether it is a literal of this datatype and its text is valid for it. `xsd:double` is the same as
    /// `xsd:float`.
    pub fn has_datatype(&self, iri: &str) -> bool {
        let named = |p: Primitive| {
            iri.strip_prefix(XSD)
                .is_some_and(|n| n == xsd(p) || n == "double" && p == Primitive::Float)
        };
        match &self.0 {
            Term::Float(_) => named(Primitive::Float),
            Term::Decimal(_) => named(Primitive::Decimal),
            Term::Integer(i) => {
                let derived = |n| fits(i128::from(*i), n) == Some(true);
                named(Primitive::Integer) || iri.strip_prefix(XSD).is_some_and(derived)
            }
            Term::Boolean(_) => named(Primitive::Boolean),
            Term::DateTime(t) => {
                named(Primitive::DateTime)
                    || iri.strip_prefix(XSD) == Some("dateTimeStamp")
                        && t.value.timezone_offset().is_some()
            }
            Term::Text(t, Primitive::Integer) if valid(t, Primitive::Integer) => {
                let derived = |name| integer_fits(t, name);
                named(Primitive::Integer) || iri.strip_prefix(XSD).is_some_and(derived)
            }
            Term::Text(t, p) => named(*p) && valid(t, *p),
            Term::Lang(..) => iri.strip_prefix(RDF) == Some("langString"),
            Term::Other(t) => {
                let oxrdf::Term::Literal(l) = &**t else {
                    return false;
                };
                let name = iri.strip_prefix(XSD).unwrap_or_default();
                l.datatype().as_str() == iri
                    && (fits(0, name).is_none() || integer_fits(l.value(), name))
            }
            _ => false,
        }
    }
    /// The language of a text, as it is written.
    pub fn language(&self) -> Option<&str> {
        match &self.0 {
            Term::Lang(_, l) => Some(&l.0),
            _ => None,
        }
    }
    /// Whether it is text that is an IRI: of a type that says so, or a full IRI.
    pub fn is_iri_text(&self) -> bool {
        match &self.0 {
            Term::Text(_, Primitive::Iri) => true,
            Term::Text(t, Primitive::String) => oxrdf::NamedNode::new(&**t).is_ok(),
            _ => false,
        }
    }
    /// The order of two values, as `<` in a query: numbers, texts, Booleans, and dates and times. `None` for others,
    /// if the types do not go together, and if it cannot be said, as for times with and without a time zone.
    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        let number = |t: &Term<'_>| match t {
            Term::Float(x) => Some(x.0),
            Term::Decimal(x) => Some(x.value()),
            Term::Integer(i) => Some(*i as f64),
            Term::Other(t) => derived(t),
            _ => None,
        };
        match (&self.0, &other.0) {
            (Term::Integer(a), Term::Integer(b)) => Some(a.cmp(b)),
            (Term::Boolean(a), Term::Boolean(b)) => Some(a.cmp(b)),
            (Term::DateTime(a), Term::DateTime(b)) => a.value.partial_cmp(&b.value),
            (Term::Text(a, p), Term::Text(b, q)) if p == q => {
                fn parsed<T: std::str::FromStr + PartialOrd>(a: &str, b: &str) -> Option<Ordering> {
                    let (a, b) = (a.trim().parse::<T>().ok()?, b.trim().parse::<T>().ok()?);
                    a.partial_cmp(&b)
                }
                match p {
                    Primitive::String => Some((**a).cmp(&**b)),
                    Primitive::Date => parsed::<oxsdatatypes::Date>(a, b),
                    Primitive::Time => parsed::<oxsdatatypes::Time>(a, b),
                    Primitive::Duration => parsed::<oxsdatatypes::Duration>(a, b),
                    _ => None,
                }
            }
            (a, b) => number(a)?.partial_cmp(&number(b)?),
        }
    }
    /// The property of the profile set, if it is one that nothing else in the dataset describes.
    pub fn property(&self) -> Option<PropertyId> {
        match self.0 {
            Term::Property(p) => Some(p),
            _ => None,
        }
    }
}
