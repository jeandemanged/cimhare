// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Checks shapes on nodes.

use crate::shape::{Compiled, Path, Rule, ShapeId, Target};
use cimhare_query::{Node, NodeKind, Part, Triples};
use hashbrown::{HashMap, HashSet};
use oxrdf::Term;
use std::cell::RefCell;
use std::cmp::Ordering;

/// Something that does not conform.
pub(crate) struct Raw<'d> {
    pub shape: ShapeId,
    /// The place of the constraint in the shape, which can have several of a kind.
    pub rule: usize,
    /// Constraint component.
    pub component: &'static str,
    pub focus: Node<'d>,
    pub value: Option<Node<'d>>,
    /// The property, if it is not in the path of the shape.
    pub property: Option<Node<'d>>,
    /// How many values there are, for the constraints on that.
    pub count: Option<usize>,
}

struct Ready<'d> {
    path: Option<Path<Node<'d>>>,
    rules: Vec<Rule<Node<'d>>>,
}
/// The shapes of a file with the terms of one dataset.
pub(crate) struct Bound<'d> {
    shapes: Vec<Ready<'d>>,
    targets: Vec<(ShapeId, Vec<Target<Node<'d>>>)>,
}
impl<'d> Bound<'d> {
    /// `known` are the classes that have shapes of their own, so that they are not checked as their superclass.
    pub fn new<'c>(
        c: &Compiled,
        known: impl IntoIterator<Item = &'c Term>,
        t: &Triples<'d>,
    ) -> Bound<'d> {
        let listed: HashSet<Node<'d>> = known.into_iter().map(|k| t.node(k.clone())).collect();
        // a class and those below it, as far as no other class with shapes is between
        let selects = |c: &Node<'d>| -> Vec<Node<'d>> {
            let mut all = t.subclasses(c);
            all.retain(|k| {
                let above = listed.iter().filter(|m| *m != c && t.is_subclass(k, m));
                k == c || !above.into_iter().any(|m| t.is_subclass(m, c))
            });
            all
        };
        // few terms for many shapes
        let mut known: HashMap<Term, Node<'d>> = HashMap::new();
        let mut node = |x: &Term| match known.get(x) {
            Some(n) => n.clone(),
            None => {
                let n = t.node(x.clone());
                known.insert(x.clone(), n.clone());
                n
            }
        };
        let shapes = c.shapes.iter().map(|s| Ready {
            path: s.path.as_ref().map(|p| p.map(&mut node)),
            rules: s.rules.iter().map(|r| r.map(&mut node)).collect(),
        });
        let shapes = shapes.collect();
        let targets = c.roots.iter().map(|(id, all)| {
            let all = all.iter().flat_map(|t| match t {
                Target::Node(n) => vec![Target::Node(node(n))],
                Target::Class(n) => {
                    let all = selects(&node(n)).into_iter();
                    all.map(Target::Class).collect()
                }
                Target::SubjectsOf(n) => vec![Target::SubjectsOf(node(n))],
                Target::ObjectsOf(n) => vec![Target::ObjectsOf(node(n))],
            });
            (*id, all.collect())
        });
        let targets = targets.collect();
        Bound { shapes, targets }
    }
    pub fn roots(&self) -> usize {
        self.targets.len()
    }
}

/// Where to look.
pub(crate) struct Check<'c, 'd> {
    pub triples: &'c Triples<'d>,
    pub shapes: &'c Bound<'d>,
    /// What the instances say.
    pub part: &'c Part,
    /// Where the classes at the end of paths are looked up.
    pub types: &'c Part,
    /// Where those of `sh:class` are: everything, as another file often says what a value is.
    pub all: &'c Part,
    pub known: Known<'d>,
}
/// What was found out about nodes, by shape, and whether a path led to them. Without it, shapes that refer to the same
/// one more than once, or paths that lead back, would take twice as long with each level.
#[derive(Default)]
pub(crate) struct Known<'d> {
    /// Whether they conform.
    conform: RefCell<HashMap<(ShapeId, bool), HashMap<Node<'d>, bool>>>,
    /// Those whose results are reported.
    reported: RefCell<HashMap<(ShapeId, bool), HashSet<Node<'d>>>>,
}

/// A node with the shape that it is checked for.
struct At<'a, 'd> {
    shape: ShapeId,
    focus: &'a Node<'d>,
    /// Where the path of the shape leads to.
    values: &'a [Node<'d>],
    is_node_shape: bool,
    /// Whether a path led to the values.
    inner: bool,
    /// How many shapes this one is in.
    depth: usize,
    /// Only whether they conform matters.
    quiet: bool,
}

type Sink<'s, 'd> = dyn FnMut(Raw<'d>) + 's;

impl<'d> Check<'_, 'd> {
    /// Checks one of the shapes with targets on all its nodes.
    pub fn root(&self, n: usize, found: &mut Sink<'_, 'd>) {
        let (id, targets) = &self.shapes.targets[n];
        let t = self.triples;
        let mut seen = HashSet::new();
        for target in targets {
            let nodes = match target {
                Target::Node(n) => vec![n.clone()],
                Target::Class(c) => t.of_class(c, self.part),
                Target::SubjectsOf(p) => t.subjects(p, None, self.part),
                Target::ObjectsOf(p) => {
                    let all = t.subjects(p, None, self.part);
                    all.iter().flat_map(|s| t.values(s, p, self.part)).collect()
                }
            };
            for focus in nodes {
                if targets.len() == 1 && !matches!(target, Target::ObjectsOf(_))
                    || seen.insert(focus.clone())
                {
                    self.shape(*id, &focus, false, 0, false, found);
                }
            }
        }
    }
    /// `inner` if a path led to the node, as in [`Self::walk`].
    fn conforms(&self, id: ShapeId, n: &Node<'d>, inner: bool, depth: usize) -> bool {
        // most shapes are not deeper, and checked once
        let keep = depth > 1;
        if keep {
            let known = self.known.conform.borrow();
            if let Some(ok) = known.get(&(id, inner)).and_then(|k| k.get(n)) {
                return *ok;
            }
        }
        let mut ok = true;
        self.shape(id, n, inner, depth, true, &mut |_| ok = false);
        if keep {
            let mut known = self.known.conform.borrow_mut();
            known.entry((id, inner)).or_default().insert(n.clone(), ok);
        }
        ok
    }
    /// Whether the results for a node are not reported yet.
    fn is_new(&self, id: ShapeId, n: &Node<'d>, inner: bool) -> bool {
        let mut known = self.known.reported.borrow_mut();
        known.entry((id, inner)).or_default().insert(n.clone())
    }

    /// `inner` if `from` is not what was checked, but a path led to it.
    fn walk(&self, path: &Path<Node<'d>>, from: &Node<'d>, inner: bool, out: &mut Vec<Node<'d>>) {
        match path {
            Path::Property(p) => {
                let part = match inner && self.triples.is_type(p) {
                    true => self.types,
                    false => self.part,
                };
                if from.kind() != NodeKind::Literal {
                    out.append(&mut self.triples.values(from, p, part));
                }
            }
            Path::Inverse(p) => match &**p {
                Path::Property(p) => {
                    out.append(&mut self.triples.subjects(p, Some(from), self.part));
                }
                // ^(a/b) is ^b/^a, and ^^a is a
                Path::Inverse(p) => self.walk(p, from, inner, out),
                Path::Sequence(all) => {
                    let all = all.iter().rev().map(|p| Path::Inverse(Box::new(p.clone())));
                    self.walk(&Path::Sequence(all.collect()), from, inner, out);
                }
                Path::Alternative(all) => {
                    for p in all {
                        self.walk(&Path::Inverse(Box::new(p.clone())), from, inner, out);
                    }
                }
            },
            Path::Sequence(all) => {
                let mut at = vec![from.clone()];
                for (n, p) in all.iter().enumerate() {
                    let mut next = vec![];
                    for x in &at {
                        self.walk(p, x, inner || n > 0, &mut next);
                    }
                    once(&mut next);
                    at = next;
                }
                out.append(&mut at);
            }
            Path::Alternative(all) => {
                for p in all {
                    self.walk(p, from, inner, out);
                }
            }
        }
    }
    fn shape(
        &self,
        id: ShapeId,
        focus: &Node<'d>,
        inner: bool,
        depth: usize,
        quiet: bool,
        found: &mut Sink<'_, 'd>,
    ) {
        let s = &self.shapes.shapes[id as usize];
        let mut values = vec![];
        match &s.path {
            Some(p) => {
                self.walk(p, focus, inner, &mut values);
                once(&mut values);
            }
            None => values.push(focus.clone()),
        }
        let at = At {
            shape: id,
            focus,
            values: &values,
            is_node_shape: s.path.is_none(),
            inner: inner || s.path.is_some(),
            depth,
            quiet,
        };
        for (n, r) in s.rules.iter().enumerate() {
            self.rule(n, r, &at, found);
        }
    }

    fn rule(&self, n: usize, rule: &Rule<Node<'d>>, at: &At<'_, 'd>, found: &mut Sink<'_, 'd>) {
        use Rule as R;
        let At {
            shape,
            focus,
            values,
            is_node_shape,
            inner,
            depth,
            quiet,
        } = *at;
        let conforms = |s: &ShapeId, v: &Node<'d>| self.conforms(*s, v, inner, depth + 1);
        let raw = |value: Option<&Node<'d>>| Raw {
            shape,
            rule: n,
            component: rule.component(),
            focus: focus.clone(),
            value: value.cloned(),
            property: None,
            count: None,
        };
        let mut each = |ok: &dyn Fn(&Node<'d>) -> bool| {
            for v in values {
                if !ok(v) {
                    found(raw(Some(v)));
                }
            }
        };
        let t = self.triples;
        let length = |v: &Node<'d>| t.text(v).chars().count() as u64;
        let is = |v: &Node<'d>, to: &Node<'d>, orders: &[Ordering]| {
            v.compare(to).is_some_and(|o| orders.contains(&o))
        };
        use Ordering::{Equal, Greater, Less};
        match rule {
            R::MinCount(n) | R::MaxCount(n) => {
                let has = values.len() as u64;
                let ok = match rule {
                    R::MinCount(_) => has >= *n,
                    _ => has <= *n,
                };
                if !ok {
                    found(Raw {
                        count: Some(values.len()),
                        ..raw(None)
                    });
                }
            }
            R::Datatype(d) => each(&|v| v.has_datatype(d)),
            R::NodeKind(k) => each(&|v| match v.kind() {
                NodeKind::Iri => k.iri,
                NodeKind::Blank => k.blank,
                // written as text or as a reference, which the dataset does not tell apart
                NodeKind::Literal => k.literal || k.iri && v.is_iri_text(),
            }),
            R::Class(c) => each(&|v| t.is_a(v, c, self.all)),
            R::In(all) => each(&|v| all.contains(v)),
            R::HasValue(x) => {
                if !values.contains(x) {
                    found(raw(is_node_shape.then_some(focus)));
                }
            }
            R::MinInclusive(x) => each(&|v| is(v, x, &[Greater, Equal])),
            R::MinExclusive(x) => each(&|v| is(v, x, &[Greater])),
            R::MaxInclusive(x) => each(&|v| is(v, x, &[Less, Equal])),
            R::MaxExclusive(x) => each(&|v| is(v, x, &[Less])),
            R::MinLength(n) => each(&|v| v.kind() != NodeKind::Blank && length(v) >= *n),
            R::MaxLength(n) => each(&|v| v.kind() != NodeKind::Blank && length(v) <= *n),
            R::LessThan(p) | R::LessThanOrEquals(p) => {
                let others = t.values(focus, p, self.part);
                let orders: &[_] = match rule {
                    R::LessThan(_) => &[Less],
                    _ => &[Less, Equal],
                };
                each(&|v| others.iter().all(|x| is(v, x, orders)));
            }
            R::And(all) => each(&|v| all.iter().all(|s| conforms(s, v))),
            R::Or(all) => each(&|v| all.iter().any(|s| conforms(s, v))),
            R::Xone(all) => each(&|v| all.iter().filter(|s| conforms(s, v)).count() == 1),
            R::Not(s) => each(&|v| !conforms(s, v)),
            R::Node(s) => each(&|v| conforms(s, v)),
            R::Property(s) if quiet => {
                if !values.iter().all(|v| conforms(s, v)) {
                    found(raw(None));
                }
            }
            R::Property(s) => {
                for v in values {
                    if depth == 0 || self.is_new(*s, v, inner) {
                        self.shape(*s, v, inner, depth + 1, false, found);
                    }
                }
            }
            R::Closed(allowed) => {
                for v in values.iter().filter(|v| v.kind() != NodeKind::Literal) {
                    for (p, o) in t.statements(v, self.part) {
                        if !allowed.contains(&p) {
                            found(Raw {
                                property: Some(p),
                                ..raw(Some(&o))
                            });
                        }
                    }
                }
            }
            R::Qualified { shape: s, min, max } => {
                let n = values.iter().filter(|v| conforms(s, v)).count();
                let of = |component| Raw {
                    component,
                    count: Some(n),
                    ..raw(None)
                };
                if min.is_some_and(|m| (n as u64) < m) {
                    found(of("QualifiedMinCount"));
                }
                if max.is_some_and(|m| n as u64 > m) {
                    found(of("QualifiedMaxCount"));
                }
            }
        }
    }
}
fn once(all: &mut Vec<Node<'_>>) {
    if all.len() > 1 {
        let mut seen = HashSet::with_capacity(all.len());
        all.retain(|n| seen.insert(n.clone()));
    }
}
