// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Shapes, compiled from the triples of a file.

use crate::graph::{Graph, OWL, RDF, SH, TYPE, iri, literal};
use cimhare_query::Select;
use hashbrown::{HashMap, HashSet};
use oxrdf::{Literal, NamedNode, Term};
use regex::Regex;
use std::cell::Cell;
use std::hash::Hash;
use std::sync::Arc;

/// How serious a result is.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Severity {
    /// `sh:Info`.
    Info,
    /// `sh:Warning`.
    Warning,
    /// `sh:Violation`, also for shapes that give none.
    Violation,
    /// Another one, by its IRI.
    Other(String),
}
impl Severity {
    /// `Info`, `Warning`, `Violation`, or the IRI of another one.
    pub fn name(&self) -> &str {
        match self {
            Severity::Info => "Info",
            Severity::Warning => "Warning",
            Severity::Violation => "Violation",
            Severity::Other(iri) => iri,
        }
    }
    /// Whether it is as serious as another one, or more. SHACL does not rank severities that are not its own: they count
    /// as a violation, so that they are not missed.
    pub fn is_at_least(&self, other: &Severity) -> bool {
        rank(self) >= rank(other)
    }
}

/// Ways from a node to others. `T` is how terms are kept.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Path<T> {
    Property(T),
    Inverse(Box<Path<T>>),
    Sequence(Vec<Path<T>>),
    Alternative(Vec<Path<T>>),
    /// The same path as often as wanted, or not at all.
    ZeroOrMore(Box<Path<T>>),
    OneOrMore(Box<Path<T>>),
    ZeroOrOne(Box<Path<T>>),
}

/// What a node can be, for `sh:nodeKind`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Kinds {
    pub iri: bool,
    pub blank: bool,
    pub literal: bool,
}

/// The place of a shape in its file.
pub(crate) type ShapeId = u32;

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Rule<T: Eq + Hash> {
    MinCount(u64),
    MaxCount(u64),
    /// By IRI.
    Datatype(String),
    NodeKind(Kinds),
    Class(T),
    In(HashSet<T>),
    HasValue(T),
    MinInclusive(T),
    MinExclusive(T),
    MaxInclusive(T),
    MaxExclusive(T),
    MinLength(u64),
    MaxLength(u64),
    LessThan(T),
    LessThanOrEquals(T),
    Equals(T),
    Disjoint(T),
    Pattern(Arc<Pattern>),
    /// Language ranges.
    LanguageIn(Vec<String>),
    UniqueLang,
    And(Vec<ShapeId>),
    Or(Vec<ShapeId>),
    Xone(Vec<ShapeId>),
    Not(ShapeId),
    Node(ShapeId),
    Property(ShapeId),
    Closed(HashSet<T>),
    Qualified {
        shape: ShapeId,
        /// Values that conform to one of these do not count.
        others: Vec<ShapeId>,
        min: Option<u64>,
        max: Option<u64>,
    },
    Sparql(Arc<Sparql>),
}

/// A regular expression.
#[derive(Debug)]
pub(crate) struct Pattern {
    pub text: String,
    pub flags: String,
    pub regex: Regex,
}
impl PartialEq for Pattern {
    fn eq(&self, other: &Self) -> bool {
        (&self.text, &self.flags) == (&other.text, &other.flags)
    }
}

/// A constraint in SPARQL.
#[derive(PartialEq, Debug)]
pub(crate) struct Sparql {
    /// The node of the constraint.
    pub node: Term,
    pub select: Select,
    /// Of the constraint itself, in all languages.
    pub messages: Vec<Literal>,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Target<T> {
    Node(T),
    Class(T),
    SubjectsOf(T),
    ObjectsOf(T),
    Select(Arc<Select>),
}

impl<T> Path<T> {
    pub fn map<U>(&self, f: &mut impl FnMut(&T) -> U) -> Path<U> {
        match self {
            Path::Property(p) => Path::Property(f(p)),
            Path::Inverse(p) => Path::Inverse(Box::new(p.map(f))),
            Path::Sequence(all) => Path::Sequence(all.iter().map(|p| p.map(f)).collect()),
            Path::Alternative(all) => Path::Alternative(all.iter().map(|p| p.map(f)).collect()),
            Path::ZeroOrMore(p) => Path::ZeroOrMore(Box::new(p.map(f))),
            Path::OneOrMore(p) => Path::OneOrMore(Box::new(p.map(f))),
            Path::ZeroOrOne(p) => Path::ZeroOrOne(Box::new(p.map(f))),
        }
    }
}
impl<T: Eq + Hash> Rule<T> {
    pub fn map<U: Eq + Hash>(&self, f: &mut impl FnMut(&T) -> U) -> Rule<U> {
        use Rule as R;
        match self {
            R::MinCount(n) => R::MinCount(*n),
            R::MaxCount(n) => R::MaxCount(*n),
            R::Datatype(d) => R::Datatype(d.clone()),
            R::NodeKind(k) => R::NodeKind(*k),
            R::Class(c) => R::Class(f(c)),
            R::In(all) => R::In(all.iter().map(f).collect()),
            R::HasValue(v) => R::HasValue(f(v)),
            R::MinInclusive(v) => R::MinInclusive(f(v)),
            R::MinExclusive(v) => R::MinExclusive(f(v)),
            R::MaxInclusive(v) => R::MaxInclusive(f(v)),
            R::MaxExclusive(v) => R::MaxExclusive(f(v)),
            R::MinLength(n) => R::MinLength(*n),
            R::MaxLength(n) => R::MaxLength(*n),
            R::LessThan(p) => R::LessThan(f(p)),
            R::LessThanOrEquals(p) => R::LessThanOrEquals(f(p)),
            R::Equals(p) => R::Equals(f(p)),
            R::Disjoint(p) => R::Disjoint(f(p)),
            R::Pattern(p) => R::Pattern(p.clone()),
            R::LanguageIn(all) => R::LanguageIn(all.clone()),
            R::UniqueLang => R::UniqueLang,
            R::And(all) => R::And(all.clone()),
            R::Or(all) => R::Or(all.clone()),
            R::Xone(all) => R::Xone(all.clone()),
            R::Not(s) => R::Not(*s),
            R::Node(s) => R::Node(*s),
            R::Property(s) => R::Property(*s),
            R::Closed(all) => R::Closed(all.iter().map(f).collect()),
            R::Qualified {
                shape,
                others,
                min,
                max,
            } => R::Qualified {
                shape: *shape,
                others: others.clone(),
                min: *min,
                max: *max,
            },
            R::Sparql(q) => R::Sparql(q.clone()),
        }
    }
    /// The shapes that it refers to.
    pub fn shapes(&self) -> Vec<ShapeId> {
        use Rule as R;
        match self {
            R::And(all) | R::Or(all) | R::Xone(all) => all.clone(),
            R::Not(s) | R::Node(s) | R::Property(s) => vec![*s],
            R::Qualified { shape, others, .. } => [&[*shape], &others[..]].concat(),
            _ => vec![],
        }
    }
    /// The name of its constraint component in SHACL, without `ConstraintComponent`.
    pub fn component(&self) -> &'static str {
        use Rule as R;
        match self {
            R::MinCount(_) => "MinCount",
            R::MaxCount(_) => "MaxCount",
            R::Datatype(_) => "Datatype",
            R::NodeKind(_) => "NodeKind",
            R::Class(_) => "Class",
            R::In(_) => "In",
            R::HasValue(_) => "HasValue",
            R::MinInclusive(_) => "MinInclusive",
            R::MinExclusive(_) => "MinExclusive",
            R::MaxInclusive(_) => "MaxInclusive",
            R::MaxExclusive(_) => "MaxExclusive",
            R::MinLength(_) => "MinLength",
            R::MaxLength(_) => "MaxLength",
            R::LessThan(_) => "LessThan",
            R::LessThanOrEquals(_) => "LessThanOrEquals",
            R::Equals(_) => "Equals",
            R::Disjoint(_) => "Disjoint",
            R::Pattern(_) => "Pattern",
            R::LanguageIn(_) => "LanguageIn",
            R::UniqueLang => "UniqueLang",
            R::And(_) => "And",
            R::Or(_) => "Or",
            R::Xone(_) => "Xone",
            R::Not(_) => "Not",
            R::Node(_) => "Node",
            R::Property(_) => "Property",
            R::Closed(_) => "Closed",
            R::Qualified { .. } => "QualifiedValueShape",
            R::Sparql(_) => "SPARQL",
        }
    }
}

/// One shape.
#[derive(Clone, Debug)]
pub(crate) struct Shape {
    pub label: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub severity: Severity,
    pub message: Option<String>,
    /// The same in all languages.
    pub messages: Vec<Literal>,
    pub path: Option<Path<Term>>,
    pub rules: Vec<Rule<Term>>,
}

/// Something of a shape that is not checked, and why.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Skipped {
    pub shape: String,
    /// The highest one of what is missing.
    pub severity: Severity,
    pub reason: String,
}

/// The shapes of a file with those it imports.
#[derive(Clone, Default, Debug)]
pub(crate) struct Compiled {
    pub shapes: Vec<Shape>,
    /// Shapes with targets.
    pub roots: Vec<(ShapeId, Vec<Target<Term>>)>,
    /// For each root, the file that gives it its targets, by its place in `classes`.
    pub sources: Vec<usize>,
    /// The target classes of each file: its own, and those it imports.
    pub classes: Vec<HashSet<Term>>,
    pub skipped: Vec<Skipped>,
    /// Of the most serious shape. `None` without shapes that have targets.
    pub severity: Option<Severity>,
}
impl Compiled {
    pub fn has_queries(&self) -> bool {
        let mut rules = self.shapes.iter().flat_map(|s| &s.rules);
        let mut targets = self.roots.iter().flat_map(|r| &r.1);
        rules.any(|r| matches!(r, Rule::Sparql(_)))
            || targets.any(|t| matches!(t, Target::Select(_)))
    }
}

/// Everything of SHACL Core that needs no check of its own.
const DESCRIBING: [&str; 16] = [
    "path",
    "name",
    "description",
    "group",
    "order",
    "message",
    "severity",
    "deactivated",
    "defaultValue",
    "ignoredProperties",
    "targetNode",
    "targetClass",
    "targetSubjectsOf",
    "targetObjectsOf",
    "target",
    // read with sh:pattern
    "flags",
];
/// What a shape can have several of, which all hold.
const SEVERAL: [&str; 14] = [
    "class",
    "hasValue",
    "lessThan",
    "lessThanOrEquals",
    "equals",
    "disjoint",
    "and",
    "or",
    "xone",
    "not",
    "node",
    "property",
    "qualifiedValueShape",
    "sparql",
];
/// Of SHACL Advanced Features and SHACL-JS, which are not standards.
const OTHERS: [&str; 3] = ["js", "expression", "rule"];

/// What nodes say about the prefixes of queries.
pub(crate) type Declared = HashMap<Term, Declaration>;
#[derive(Default)]
pub(crate) struct Declaration {
    /// With an empty namespace if files contradict each other.
    prefixes: Vec<(String, String)>,
    imports: Vec<Term>,
}

/// Adds those of a file.
pub(crate) fn declare(g: &Graph, all: &mut Declared) {
    for s in g.subjects().filter(|s| iri(s).is_some()) {
        let (prefixes, imports) = (declared(g, s), g.values(s, OWL, "imports"));
        let imports: Vec<_> = imports.cloned().collect();
        if prefixes.is_empty() && imports.is_empty() {
            continue;
        }
        let known = all.entry_ref(s).or_default();
        for (p, n) in prefixes {
            match known.prefixes.iter_mut().find(|k| k.0 == p) {
                Some(k) if k.1 != n => k.1.clear(),
                Some(_) => {}
                None => known.prefixes.push((p, n)),
            }
        }
        known.imports.extend(imports);
    }
}
fn declared(g: &Graph, s: &Term) -> Vec<(String, String)> {
    let mut out = vec![];
    for d in g.sh(s, "declare") {
        let one = |name| g.sh(d, name).next().and_then(literal);
        if let (Some(p), Some(n)) = (one("prefix"), one("namespace")) {
            out.push((p.value().to_owned(), n.value().to_owned()));
        }
    }
    out
}

/// The text in English, or in any other language.
pub(crate) fn shown<'l>(all: impl IntoIterator<Item = &'l Literal> + Clone) -> Option<String> {
    let english = |l: &&Literal| l.language().is_none_or(|l| l.starts_with("en"));
    let one = all.clone().into_iter().find(english);
    let one = one.or_else(|| all.into_iter().next());
    one.map(|l| l.value().trim().to_owned())
}

struct Compiler<'g> {
    graph: &'g Graph,
    /// The files that it was put together from, the main one first.
    files: &'g [&'g Graph],
    /// By all files: some of ENTSO-E use what only others declare.
    declared: &'g Declared,
    out: Compiled,
    /// `None` while it is being compiled.
    known: HashMap<Term, Option<Result<ShapeId, String>>>,
    /// How many shapes are being compiled, one inside the other.
    depth: usize,
    /// For each shape, how many are inside each other in it, with itself.
    heights: Vec<usize>,
    /// Steps of the paths of the shape that is being compiled.
    steps: Cell<usize>,
    /// Shapes with targets that cannot be used. They are complete for what refers to them.
    untargeted: Vec<(Term, String)>,
    /// The names of constraint components that the files define, by the properties that shapes use them with.
    components: HashMap<&'g NamedNode, &'g str>,
    /// The shapes that have a shape for a property.
    parents: HashMap<&'g Term, Vec<&'g Term>>,
    /// How serious what each shape finds can be: see [`ranks`](Compiler::ranks).
    ranks: HashMap<Term, Rank>,
}
/// Severities in order. Those that are not of SHACL itself count as a violation.
type Rank = u8;
fn rank(s: &Severity) -> Rank {
    match s {
        Severity::Info => 0,
        Severity::Warning => 1,
        Severity::Violation | Severity::Other(_) => 2,
    }
}
fn of_rank(r: Rank) -> Severity {
    match r {
        0 => Severity::Info,
        1 => Severity::Warning,
        _ => Severity::Violation,
    }
}
/// Parts of a path that refer to the same one more than once can make a short file very long.
const LONGEST_PATH: usize = 1_000;
/// Deeper than any real file; checking takes as many nested calls.
const DEEPEST: usize = 100;

/// Compiles the shapes with targets, but those of `elsewhere`, and all that they refer to.
/// `files` are those that the graph was put together from.
pub(crate) fn compile(
    graph: &Graph,
    files: &[&Graph],
    elsewhere: &HashSet<Term>,
    declared: &Declared,
) -> Compiled {
    let mut parents: HashMap<_, Vec<_>> = HashMap::new();
    for s in graph.subjects() {
        for p in graph.sh(s, "property") {
            parents.entry(p).or_default().push(s);
        }
    }
    let mut components = HashMap::new();
    for s in graph.subjects() {
        for p in graph.sh(s, "parameter").flat_map(|p| graph.sh(p, "path")) {
            if let (Some(p), Some(s)) = (iri(p), iri(s)) {
                components.insert(p, local(s.as_str()));
            }
        }
    }
    let mut c = Compiler {
        graph,
        components,
        parents,
        files,
        declared,
        out: Compiled::default(),
        known: HashMap::new(),
        depth: 0,
        heights: vec![],
        steps: Cell::new(0),
        untargeted: vec![],
        ranks: HashMap::new(),
    };
    c.ranks = c.ranks(elsewhere);
    c.out.severity = c.ranks.values().max().map(|r| of_rank(*r));
    for s in graph.subjects().filter(|s| !elsewhere.contains(*s)) {
        c.root(s);
    }
    c.out.classes = files.iter().map(|g| c.target_classes(g)).collect();
    for (shape, reason) in std::mem::take(&mut c.untargeted) {
        c.skip(&shape, c.with_properties(&shape), reason);
    }
    c.out
}

fn too_deep() -> String {
    format!("more than {DEEPEST} shapes inside each other")
}
/// The IRI, or the label of a blank node.
fn label(t: &Term) -> String {
    match t {
        Term::NamedNode(n) => n.as_str().to_owned(),
        t => t.to_string(),
    }
}
/// Shorter, for messages.
pub(crate) fn local(iri: &str) -> &str {
    iri.rsplit(['#', '/']).next().unwrap_or(iri)
}
fn number(t: &Term) -> Result<u64, String> {
    let n = literal(t).and_then(|l| l.value().trim().parse().ok());
    n.ok_or_else(|| format!("{t} is not a number of values or characters"))
}
fn boolean(t: &Term) -> bool {
    literal(t).is_some_and(|l| matches!(l.value().trim(), "true" | "1"))
}
fn property(t: &Term) -> Result<Term, String> {
    iri(t).ok_or_else(|| format!("{t} is not a property"))?;
    Ok(t.clone())
}

fn severity(g: &Graph, s: &Term) -> Severity {
    match g.sh(s, "severity").next() {
        Some(Term::NamedNode(n)) => match n.as_str().strip_prefix(SH) {
            Some("Info") => Severity::Info,
            Some("Warning") => Severity::Warning,
            Some("Violation") => Severity::Violation,
            _ => Severity::Other(n.as_str().to_owned()),
        },
        _ => Severity::Violation,
    }
}

fn targets(g: &Graph, s: &Term) -> Vec<Target<Term>> {
    let mut targets = vec![];
    let node = |t: &Term| t.clone();
    targets.extend(g.sh(s, "targetNode").map(node).map(Target::Node));
    targets.extend(g.sh(s, "targetClass").map(node).map(Target::Class));
    let subjects = g.sh(s, "targetSubjectsOf").map(node);
    targets.extend(subjects.map(Target::SubjectsOf));
    targets.extend(g.sh(s, "targetObjectsOf").map(node).map(Target::ObjectsOf));
    let is_shape = g.has_type(s, SH, "NodeShape") || g.has_type(s, SH, "PropertyShape");
    if is_shape && g.has_type(s, "http://www.w3.org/2000/01/rdf-schema#", "Class") {
        targets.push(Target::Class(s.clone()));
    }
    targets
}
/// The shapes to which a graph gives targets.
pub(crate) fn targeted(g: &Graph) -> impl Iterator<Item = &Term> {
    g.subjects().filter(|s| has_targets(g, s))
}
fn has_targets(g: &Graph, s: &Term) -> bool {
    !targets(g, s).is_empty() || g.sh(s, "target").next().is_some()
}

impl Compiler<'_> {
    /// Of the shapes in a file that are not switched off.
    fn target_classes(&self, g: &Graph) -> HashSet<Term> {
        let on = g.subjects().filter(|s| !self.is_off(s));
        let classes = on.flat_map(|s| targets(g, s)).filter_map(|t| match t {
            Target::Class(c) => Some(c),
            _ => None,
        });
        classes.collect()
    }
    /// For each shape that is used, the highest severity of what it can find. Shapes with targets and those for their
    /// properties have their own; what is inside sh:not, sh:node and the like counts for the shape around it.
    fn ranks(&self, elsewhere: &HashSet<Term>) -> HashMap<Term, Rank> {
        let g = self.graph;
        let roots = targeted(g).filter(|s| !elsewhere.contains(*s) && !self.is_off(s));
        // with the severity of the shape around it
        let mut open: Vec<(Term, Option<Rank>)> = roots.map(|s| (s.clone(), None)).collect();
        let (mut seen, mut out) = (HashSet::new(), HashMap::new());
        while let Some((s, around)) = open.pop() {
            if !seen.insert((s.clone(), around)) {
                continue;
            }
            let own = around.unwrap_or_else(|| rank(&severity(g, &s)));
            let known = out.entry(s.clone()).or_insert(own);
            *known = own.max(*known);
            for (p, o) in g.of(&s) {
                let (inside, around) = match p.as_str().strip_prefix(SH) {
                    Some("property") => (vec![o.clone()], around),
                    Some("not" | "node" | "qualifiedValueShape") => (vec![o.clone()], Some(own)),
                    Some("and" | "or" | "xone") => (g.list(o).unwrap_or_default(), Some(own)),
                    _ => continue,
                };
                let on = inside.into_iter().filter(|s| !self.is_off(s));
                open.extend(on.map(|s| (s, around)));
            }
        }
        out
    }
    fn rank(&self, s: &Term) -> Rank {
        let known = self.ranks.get(s).copied();
        known.unwrap_or_else(|| rank(&severity(self.graph, s)))
    }
    /// The highest of a shape and those for its properties, which are all missing without it.
    fn with_properties(&self, s: &Term) -> Rank {
        let (mut seen, mut open, mut highest) = (HashSet::new(), vec![s], 0);
        while let Some(s) = open.pop() {
            if seen.insert(s) && !self.is_off(s) {
                highest = highest.max(self.rank(s));
                open.extend(self.graph.sh(s, "property"));
            }
        }
        highest
    }
    /// `rank` is the highest one of what is missing.
    fn skip(&mut self, s: &Term, rank: Rank, reason: impl Into<String>) {
        let skipped = Skipped {
            shape: label(s),
            severity: of_rank(rank),
            reason: reason.into(),
        };
        if !self.out.skipped.contains(&skipped) {
            self.out.skipped.push(skipped);
        }
    }

    fn root(&mut self, s: &Term) {
        let g = self.graph;
        let mut targets = targets(g, s);
        if self.is_off(s) {
            return;
        }
        for t in g.sh(s, "target") {
            match self.queried(t) {
                Ok(q) => targets.push(Target::Select(Arc::new(q))),
                Err(e) => self.untargeted.push((s.clone(), format!("sh:target: {e}"))),
            }
        }
        if targets.is_empty() {
            return;
        }
        match self.shape(s) {
            Ok(id) => {
                let source = self.files.iter().position(|f| has_targets(f, s));
                self.out.roots.push((id, targets));
                self.out.sources.push(source.unwrap_or(0));
            }
            Err(e) => self.skip(s, self.with_properties(s), e),
        }
    }
    /// A target in SPARQL.
    fn queried(&self, t: &Term) -> Result<Select, String> {
        let g = self.graph;
        let is_query =
            g.has_type(t, SH, "SPARQLTarget") || g.of(t).iter().all(|p| p.0.as_str() != TYPE);
        let text = self.text(t, "select").filter(|_| is_query);
        let text =
            text.ok_or("only targets with a query, sh:SPARQLTarget with sh:select, are supported")?;
        Select::target(&text, &self.prefixes(t)).map_err(|e| e.to_string())
    }
    /// A constraint in SPARQL. `None` if it is deactivated.
    fn sparql(&self, c: &Term, path: Option<&Path<Term>>) -> Result<Option<Sparql>, String> {
        if self.is_off(c) {
            return Ok(None);
        }
        let mut text = self
            .text(c, "select")
            .ok_or("sh:sparql without sh:select")?;
        if let Some(p) = path {
            text = with_path(&text, &sparql_path(p));
        } else if with_path(&text, "") != text {
            return Err("sh:sparql with $PATH in a shape without sh:path".into());
        }
        let select = Select::constraint(&text, &self.prefixes(c));
        Ok(Some(Sparql {
            select: select.map_err(|e| format!("sh:sparql: {e}"))?,
            node: c.clone(),
            messages: self
                .graph
                .sh(c, "message")
                .filter_map(literal)
                .cloned()
                .collect(),
        }))
    }
    /// The prefixes for a query: those that its ontologies declare, and what these import.
    fn prefixes(&self, of: &Term) -> Vec<(String, String)> {
        let g = self.graph;
        let mut open: Vec<&Term> = g.sh(of, "prefixes").collect();
        let (mut seen, mut out) = (HashSet::new(), vec![]);
        while let Some(o) = open.pop() {
            if !seen.insert(o) {
                continue;
            }
            let own = declared(g, o);
            if let Some(all) = self.declared.get(o) {
                // of several, the one of the file with the query
                let others = all.prefixes.iter().filter(|p| !p.1.is_empty());
                out.extend(others.filter(|p| !own.iter().any(|q| q.0 == p.0)).cloned());
                open.extend(&all.imports);
            }
            out.extend(own);
        }
        // of several, the one that is declared next to the query
        out.reverse();
        out
    }
    /// The text of a property in English, or in any other language.
    fn text(&self, s: &Term, name: &str) -> Option<String> {
        let all: Vec<_> = self.graph.sh(s, name).filter_map(literal).collect();
        shown(all)
    }
    fn is_off(&self, s: &Term) -> bool {
        self.graph.sh(s, "deactivated").any(boolean)
    }

    /// The shape for a node. An error means that nothing of it can be checked.
    fn shape(&mut self, s: &Term) -> Result<ShapeId, String> {
        match self.known.get(s) {
            Some(Some(Ok(id))) if self.depth + self.heights[*id as usize] > DEEPEST => {
                return Err(too_deep());
            }
            Some(Some(known)) => return known.clone(),
            Some(None) => return Err(format!("{} refers to itself", local(&label(s)))),
            None => {}
        }
        if self.depth >= DEEPEST {
            return Err(too_deep());
        }
        self.known.insert(s.clone(), None);
        self.depth += 1;
        let made = self.make(s);
        self.depth -= 1;
        self.known.insert(s.clone(), Some(made.clone()));
        made
    }
    fn make(&mut self, s: &Term) -> Result<ShapeId, String> {
        let g = self.graph;
        let about = g.of(s);
        let is_shape = g.has_type(s, SH, "NodeShape") || g.has_type(s, SH, "PropertyShape");
        if !is_shape && !about.iter().any(|(p, _)| p.as_str().starts_with(SH)) {
            return Err(format!("{} is not a shape", local(&label(s))));
        }
        // ENTSO-E's files for CGMES 2.4.15 define some shapes twice, with the same path
        let mut paths = vec![];
        self.steps.set(0);
        for p in g.sh(s, "path") {
            let p = self.path(p, 0)?;
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
        let path = match (paths.pop(), paths.pop()) {
            (Some(p), None) => Some(p),
            (None, _) if g.has_type(s, SH, "PropertyShape") => {
                return Err("a property shape without sh:path".into());
            }
            (None, _) => None,
            _ => return Err("more than one sh:path, not the same".into()),
        };
        let text = |name| self.text(s, name);
        let mut shape = Shape {
            label: label(s),
            name: text("name"),
            description: text("description"),
            severity: severity(g, s),
            message: text("message"),
            messages: g.sh(s, "message").filter_map(literal).cloned().collect(),
            path,
            rules: vec![],
        };
        let mut single: Vec<(&str, Rule<Term>)> = vec![];
        let mut unclear = vec![];
        // a shape can also be its own constraint in SPARQL
        let is_query = g.sh(s, "sparql").any(|q| q == s);
        for (p, o) in about {
            let Some(name) = p.as_str().strip_prefix(SH) else {
                if let Some(c) = self.components.get(p) {
                    let reason = format!(
                        "{c}, a constraint component that the shapes define, is not supported"
                    );
                    self.skip(s, self.rank(s), reason);
                }
                continue;
            };
            if DESCRIBING.contains(&name) || is_query && ["select", "prefixes"].contains(&name) {
                continue;
            }
            match self.rule(s, name, o, shape.path.as_ref()) {
                Ok(Some(rule)) if SEVERAL.contains(&name) => shape.rules.push(rule),
                Ok(Some(rule)) => match single.iter().find(|r| r.0 == name) {
                    None => single.push((name, rule)),
                    Some((_, same)) if *same == rule => {}
                    Some(_) => unclear.push(name),
                },
                Ok(None) => {}
                Err(e) if name == "property" => self.skip(s, self.with_properties(o), e),
                Err(e) => self.skip(s, self.rank(s), e),
            }
        }
        single.retain(|r| !unclear.contains(&r.0));
        shape.rules.extend(single.into_iter().map(|r| r.1));
        unclear.dedup();
        for name in unclear {
            let reason = format!("more than one sh:{name}, not the same");
            self.skip(s, self.rank(s), reason);
        }
        let inside = shape.rules.iter().flat_map(Rule::shapes);
        let inside = inside.map(|id| self.heights[id as usize]).max();
        self.heights.push(1 + inside.unwrap_or(0));
        self.out.shapes.push(shape);
        Ok(self.out.shapes.len() as ShapeId - 1)
    }

    /// `None` if there is nothing to check.
    fn rule(
        &mut self,
        s: &Term,
        name: &str,
        o: &Term,
        path: Option<&Path<Term>>,
    ) -> Result<Option<Rule<Term>>, String> {
        use Rule as R;
        let counts = matches!(
            name,
            "minCount" | "maxCount" | "lessThan" | "lessThanOrEquals" | "uniqueLang"
        );
        if counts && path.is_none() {
            return Err(format!("sh:{name} without sh:path"));
        }
        let value = || match literal(o) {
            Some(_) => Ok(o.clone()),
            None => Err(format!("sh:{name} is not a value")),
        };
        Ok(Some(match name {
            "minCount" => match number(o)? {
                0 => return Ok(None),
                n => R::MinCount(n),
            },
            "maxCount" => R::MaxCount(number(o)?),
            "datatype" => match iri(o) {
                Some(d) => R::Datatype(d.as_str().to_owned()),
                None => return Err("sh:datatype is not a type".into()),
            },
            "nodeKind" => {
                let kind = iri(o).and_then(|n| n.as_str().strip_prefix(SH));
                let of = |iri, blank, literal| {
                    R::NodeKind(Kinds {
                        iri,
                        blank,
                        literal,
                    })
                };
                match kind {
                    Some("IRI") => of(true, false, false),
                    Some("BlankNode") => of(false, true, false),
                    Some("Literal") => of(false, false, true),
                    Some("BlankNodeOrIRI") => of(true, true, false),
                    Some("BlankNodeOrLiteral") => of(false, true, true),
                    Some("IRIOrLiteral") => of(true, false, true),
                    _ => return Err(format!("{o} is not a kind of node")),
                }
            }
            "class" => R::Class(property(o).map_err(|_| "sh:class is not a class")?),
            "in" => {
                let all = self.graph.list(o).ok_or("sh:in is not a list")?;
                if all.is_empty() && path.is_some_and(ends_in_type) {
                    // it would reject everything: ENTSO-E has one, for want of classes to list
                    return Err("sh:in allows no class at all, so it is left out".into());
                }
                R::In(all.into_iter().collect())
            }
            "hasValue" => R::HasValue(o.clone()),
            "minInclusive" => R::MinInclusive(value()?),
            "minExclusive" => R::MinExclusive(value()?),
            "maxInclusive" => R::MaxInclusive(value()?),
            "maxExclusive" => R::MaxExclusive(value()?),
            "minLength" => R::MinLength(number(o)?),
            "maxLength" => R::MaxLength(number(o)?),
            "lessThan" => R::LessThan(property(o)?),
            "lessThanOrEquals" => R::LessThanOrEquals(property(o)?),
            "equals" => R::Equals(property(o)?),
            "disjoint" => R::Disjoint(property(o)?),
            "pattern" => R::Pattern(Arc::new(self.pattern(s, o)?)),
            "languageIn" => {
                let all = self.graph.list(o).ok_or("sh:languageIn is not a list")?;
                let text = |t: &Term| literal(t).map(|l| l.value().to_owned());
                let all: Option<_> = all.iter().map(text).collect();
                R::LanguageIn(all.ok_or("sh:languageIn has something else than text")?)
            }
            // the standard has only this spelling
            "uniqueLang" => match literal(o).is_some_and(|l| l.value() == "true") {
                true => R::UniqueLang,
                false => return Ok(None),
            },
            "and" => R::And(self.shapes(name, o)?),
            "or" => R::Or(self.shapes(name, o)?),
            "xone" => R::Xone(self.shapes(name, o)?),
            "not" if self.is_off(o) => return Err("sh:not of a deactivated shape".into()),
            "not" => R::Not(self.complete(name, o)?),
            "node" if self.is_off(o) => return Ok(None),
            "node" => R::Node(self.complete(name, o)?),
            "property" if self.is_off(o) => return Ok(None),
            "property" => {
                let id = self.shape(o)?;
                if self.out.shapes[id as usize].path.is_none() {
                    return Err(format!("{} has no sh:path", local(&label(o))));
                }
                R::Property(id)
            }
            "closed" => match boolean(o) {
                true => R::Closed(self.allowed(s)?),
                false => return Ok(None),
            },
            "qualifiedValueShape" => {
                let limit = |name| self.graph.sh(s, name).next().map(number).transpose();
                let (min, max) = (limit("qualifiedMinCount")?, limit("qualifiedMaxCount")?);
                let apart = self
                    .graph
                    .sh(s, "qualifiedValueShapesDisjoint")
                    .any(boolean);
                if path.is_none() {
                    return Err("sh:qualifiedValueShape without sh:path".into());
                }
                if self.is_off(o) {
                    return Err("sh:qualifiedValueShape with a deactivated shape".into());
                }
                let shape = self.complete(name, o)?;
                let others = match apart {
                    true => self.siblings(s, o)?,
                    false => vec![],
                };
                R::Qualified {
                    shape,
                    others,
                    min,
                    max,
                }
            }
            // read with the one above
            "qualifiedMinCount" | "qualifiedMaxCount" | "qualifiedValueShapesDisjoint" => {
                let none = self.graph.sh(s, "qualifiedValueShape").next().is_none();
                match none && path.is_some() {
                    true => return Err(format!("sh:{name} without sh:qualifiedValueShape")),
                    false => return Ok(None),
                }
            }
            "sparql" => match self.sparql(o, path)? {
                Some(q) => R::Sparql(Arc::new(q)),
                None => return Ok(None),
            },
            name if OTHERS.contains(&name) => return Err(format!("sh:{name} is not supported")),
            _ => return Err(format!("sh:{name} is not a constraint of SHACL")),
        }))
    }
    fn pattern(&self, s: &Term, o: &Term) -> Result<Pattern, String> {
        let text = literal(o).ok_or("sh:pattern is not text")?.value();
        let mut all = self.graph.sh(s, "flags").filter_map(literal);
        let flags = all.next().map_or("", |l| l.value());
        if all.any(|l| l.value() != flags) {
            return Err("more than one sh:flags, not the same".into());
        }
        let regex = cimhare_query::regex(text, flags);
        Ok(Pattern {
            text: text.to_owned(),
            flags: flags.to_owned(),
            regex: regex.map_err(|e| format!("sh:pattern \"{text}\": {e}"))?,
        })
    }
    /// The qualified shapes for other properties of the shapes that have the shape `s`, but for its own one.
    fn siblings(&mut self, s: &Term, own: &Term) -> Result<Vec<ShapeId>, String> {
        let g = self.graph;
        let parents = self.parents.get(s).into_iter().flatten();
        let all = parents.flat_map(|p| g.sh(p, "property"));
        let all = all.flat_map(|p| g.sh(p, "qualifiedValueShape"));
        let mut seen = HashSet::new();
        let all: Vec<_> = all.filter(|q| *q != own && seen.insert(*q)).collect();
        let name = "qualifiedValueShapesDisjoint";
        if all.iter().any(|q| self.is_off(q)) {
            return Err(format!("sh:{name} with a deactivated shape"));
        }
        all.into_iter().map(|q| self.complete(name, q)).collect()
    }
    fn shapes(&mut self, name: &str, o: &Term) -> Result<Vec<ShapeId>, String> {
        let list = self.graph.list(o);
        let list = list.ok_or_else(|| format!("sh:{name} is not a list"))?;
        // a deactivated shape accepts everything
        if list.iter().any(|s| self.is_off(s)) {
            if name != "and" {
                return Err(format!("sh:{name} with a deactivated shape"));
            }
            let on: Vec<_> = list.into_iter().filter(|s| !self.is_off(s)).collect();
            return on.iter().map(|s| self.complete(name, s)).collect();
        }
        list.iter().map(|s| self.complete(name, s)).collect()
    }
    /// A shape inside another: if a part of it cannot be checked, it cannot be said whether a node conforms.
    fn complete(&mut self, name: &str, s: &Term) -> Result<ShapeId, String> {
        let id = self.shape(s).map_err(|e| format!("sh:{name}: {e}"))?;
        // also of shapes that were compiled before, for something else
        let inside = self.labels(id);
        let mut all = self.out.skipped.iter();
        match all.find(|x| inside.contains(&x.shape)) {
            None => Ok(id),
            Some(m) => Err(format!("sh:{name}: {}", m.reason)),
        }
    }
    /// Of a shape and those in it.
    fn labels(&self, id: ShapeId) -> HashSet<String> {
        let (mut out, mut open) = (HashSet::new(), vec![id]);
        while let Some(id) = open.pop() {
            let shape = &self.out.shapes[id as usize];
            if !out.insert(shape.label.clone()) {
                continue;
            }
            for r in &shape.rules {
                open.extend(r.shapes());
            }
        }
        out
    }

    /// The properties that a closed shape allows.
    fn allowed(&self, s: &Term) -> Result<HashSet<Term>, String> {
        let g = self.graph;
        let mut all = HashSet::new();
        for list in g.sh(s, "ignoredProperties") {
            let list = g.list(list);
            all.extend(list.ok_or("sh:ignoredProperties is not a list")?);
        }
        for p in g.sh(s, "property") {
            all.extend(g.sh(p, "path").filter(|p| iri(p).is_some()).cloned());
        }
        Ok(all)
    }

    fn path(&self, t: &Term, depth: usize) -> Result<Path<Term>, String> {
        if depth > 20 {
            return Err("sh:path is too deep".into());
        }
        self.steps.set(self.steps.get() + 1);
        if self.steps.get() > LONGEST_PATH {
            return Err("sh:path is too long".into());
        }
        if iri(t).is_some_and(|n| !n.as_str().ends_with("#nil")) {
            return Ok(Path::Property(t.clone()));
        }
        let inner = |x: &Term| self.path(x, depth + 1);
        let of = self.graph.of(t);
        let single = |name: &str| {
            let mut all = of
                .iter()
                .filter(|x| x.0.as_str().strip_prefix(SH) == Some(name));
            all.next().map(|x| &x.1)
        };
        let list = |t: &Term| {
            let all = self.graph.list(t).filter(|l| !l.is_empty());
            let all = all.ok_or("sh:path is not a list of paths")?;
            all.iter().map(inner).collect::<Result<Vec<_>, _>>()
        };
        // whatever else the node says
        if of
            .iter()
            .any(|(p, _)| p.as_str().strip_prefix(RDF) == Some("first"))
        {
            return Ok(Path::Sequence(list(t)?));
        }
        if let Some(p) = single("inversePath") {
            return Ok(Path::Inverse(Box::new(inner(p)?)));
        }
        if let Some(all) = single("alternativePath") {
            return Ok(Path::Alternative(list(all)?));
        }
        type Repeated = fn(Box<Path<Term>>) -> Path<Term>;
        let repeated: [(_, Repeated); 3] = [
            ("zeroOrMorePath", Path::ZeroOrMore),
            ("oneOrMorePath", Path::OneOrMore),
            ("zeroOrOnePath", Path::ZeroOrOne),
        ];
        for (name, of) in repeated {
            if let Some(p) = single(name) {
                return Ok(of(Box::new(inner(p)?)));
            }
        }
        Ok(Path::Sequence(list(t)?))
    }
}
/// A path for the text of a query.
fn sparql_path(p: &Path<Term>) -> String {
    let join = |all: &[Path<Term>], with| {
        let all: Vec<_> = all.iter().map(sparql_path).collect();
        format!("({})", all.join(with))
    };
    match p {
        Path::Property(p) => p.to_string(),
        Path::Inverse(p) => format!("(^{})", sparql_path(p)),
        Path::Sequence(all) => join(all, "/"),
        Path::Alternative(all) => join(all, "|"),
        Path::ZeroOrMore(p) => format!("({}*)", sparql_path(p)),
        Path::OneOrMore(p) => format!("({}+)", sparql_path(p)),
        Path::ZeroOrOne(p) => format!("({}?)", sparql_path(p)),
    }
}
/// Puts a path where the text has `$PATH`, which can also be `?PATH`.
fn with_path(text: &str, path: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("PATH") {
        let (before, after) = (&rest[..at], &rest[at + "PATH".len()..]);
        // not a part of a longer name
        let is_whole = !after.starts_with(|c: char| c.is_alphanumeric() || c == '_');
        match before.strip_suffix(['$', '?']) {
            Some(before) if is_whole => {
                out.push_str(before);
                out.push_str(path);
            }
            _ => out.push_str(&rest[..at + "PATH".len()]),
        }
        rest = after;
    }
    out + rest
}
fn ends_in_type(p: &Path<Term>) -> bool {
    match p {
        Path::Property(p) => iri(p).is_some_and(|n| n.as_str() == TYPE),
        Path::Sequence(all) => all.last().is_some_and(ends_in_type),
        _ => false,
    }
}
