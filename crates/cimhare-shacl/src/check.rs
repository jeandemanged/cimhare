// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Checks shapes on nodes.

use crate::shape::{Compiled, Path, Rule, Severity, ShapeId, Sparql, Target};
use cimhare_query::{Node, NodeKind, Part, QueryError, Sees, Select, Solution, Triples};
use hashbrown::{HashMap, HashSet};
use oxrdf::{Literal, Term};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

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
    /// The language with several texts, for the constraint on that.
    pub language: Option<String>,
    /// Those that the shape does not have, in all languages.
    pub messages: Vec<Literal>,
}

struct Ready<'d> {
    severity: Severity,
    path: Option<Path<Node<'d>>>,
    rules: Vec<Rule<Node<'d>>>,
}
/// The shapes of a file with the terms of one dataset.
pub(crate) struct Bound<'d> {
    shapes: Vec<Ready<'d>>,
    targets: Vec<(ShapeId, Vec<Target<Node<'d>>>)>,
    /// The queries of shapes, by their place, ready for the dataset.
    queries: HashMap<(ShapeId, usize), Result<Select, String>>,
    queried: Vec<Queried>,
}
/// Whether a shape has queries.
#[derive(Clone, Copy, Default)]
struct Queried {
    /// Itself, or one that it refers to.
    any: bool,
    /// Where only matters whether something conforms.
    nested: bool,
}
fn queried(c: &Compiled, id: ShapeId, known: &mut Vec<Option<Queried>>) -> Queried {
    if let Some(q) = known[id as usize] {
        return q;
    }
    let mut out = Queried::default();
    for r in &c.shapes[id as usize].rules {
        out.any |= matches!(r, Rule::Sparql(_));
        for s in r.shapes() {
            let q = queried(c, s, known);
            out.any |= q.any;
            out.nested |= match r {
                Rule::Property(_) => q.nested,
                _ => q.any,
            };
        }
    }
    known[id as usize] = Some(out);
    out
}
impl<'d> Bound<'d> {
    /// A shape for a class is also for its subclasses. But a file that has shapes for a subclass repeats there what holds
    /// for it, so those for the superclass are not, unless `implicit`.
    pub fn new(c: &Compiled, implicit: bool, t: &Triples<'d>) -> Bound<'d> {
        let of_file = |all: &HashSet<Term>| all.iter().map(|k| t.node(k.clone())).collect();
        let listed: Vec<HashSet<Node<'d>>> = match implicit {
            true => vec![HashSet::new(); c.classes.len()],
            false => c.classes.iter().map(of_file).collect(),
        };
        // a class and those below it, as far as the file has no shapes for another class between
        let selects = |file: usize, c: &Node<'d>| -> Vec<Node<'d>> {
            let mut all = t.subclasses(c);
            all.retain(|k| {
                let above = listed[file]
                    .iter()
                    .filter(|m| *m != c && t.is_subclass(k, m));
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
        let mut queries = HashMap::new();
        for (id, s) in (0..).zip(&c.shapes) {
            for (n, r) in s.rules.iter().enumerate() {
                if let Rule::Sparql(q) = r {
                    let ready = t.prepare(&q.select).map_err(|e| e.to_string());
                    queries.insert((id, n), ready);
                }
            }
        }
        let mut has = vec![None; c.shapes.len()];
        let all = 0..c.shapes.len() as ShapeId;
        let queried = all.map(|id| queried(c, id, &mut has)).collect();
        let shapes = c.shapes.iter().map(|s| Ready {
            severity: s.severity.clone(),
            path: s.path.as_ref().map(|p| p.map(&mut node)),
            rules: s.rules.iter().map(|r| r.map(&mut node)).collect(),
        });
        let shapes = shapes.collect();
        let targets = c.roots.iter().zip(&c.sources).map(|((id, all), file)| {
            let all = all.iter().flat_map(|t| match t {
                Target::Node(n) => vec![Target::Node(node(n))],
                Target::Class(n) => {
                    let all = selects(*file, &node(n)).into_iter();
                    all.map(Target::Class).collect()
                }
                Target::SubjectsOf(n) => vec![Target::SubjectsOf(node(n))],
                Target::ObjectsOf(n) => vec![Target::ObjectsOf(node(n))],
                Target::Select(q) => vec![Target::Select(q.clone())],
            });
            (*id, all.collect())
        });
        let targets = targets.collect();
        Bound {
            shapes,
            targets,
            queries,
            queried,
        }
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
    /// The same with the classes and headers of what these refer to in others, for paths and queries.
    pub sees: Sees<'c>,
    /// Where those of `sh:class` are: everything, as another file often says what a value is.
    pub all: &'c Part,
    pub known: Known<'d>,
    /// Shapes that are less serious report nothing.
    pub severity: Option<&'c Severity>,
    /// Shapes with more results report no others.
    pub limit: Option<usize>,
    /// Longest time for a query.
    pub timeout: Option<Duration>,
    /// Which run this is, for the budgets.
    pub run: usize,
    pub budgets: &'c Budgets,
}
/// The time that queries took, for all shapes with targets that use them, in all threads.
#[derive(Default)]
pub(crate) struct Budgets(Mutex<HashMap<(usize, Place), Budget>>);
#[derive(Clone, Copy, Default)]
struct Budget {
    spent: Duration,
    /// It could not run, and does not run again.
    is_broken: bool,
}
impl Budgets {
    fn all(&self) -> MutexGuard<'_, HashMap<(usize, Place), Budget>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn of(&self, at: (usize, Place)) -> Budget {
        self.all().get(&at).copied().unwrap_or_default()
    }
    fn add(&self, at: (usize, Place), time: Duration, is_broken: bool) {
        let mut all = self.all();
        let b = all.entry(at).or_default();
        b.spent += time;
        b.is_broken |= is_broken;
    }
}
/// A query by its shape and place there.
type Place = (ShapeId, usize);
/// Whether nodes conform to a shape. `None` if a query failed.
type Conform<'d> = HashMap<Node<'d>, Option<bool>>;

/// What was found out about nodes, by shape. Without it, shapes that refer to the same
/// one more than once, or paths that lead back, would take twice as long with each level.
#[derive(Default)]
pub(crate) struct Known<'d> {
    /// Whether they conform.
    conform: RefCell<HashMap<ShapeId, Conform<'d>>>,
    /// Those whose results are reported.
    reported: RefCell<HashMap<ShapeId, HashSet<Node<'d>>>>,
    /// The nodes for the queries, which run once for all of them.
    waiting: RefCell<HashMap<Place, Vec<Node<'d>>>>,
    /// Whether nodes conform to the queries inside other shapes. `None` if a query says that it failed.
    answers: RefCell<HashMap<Place, HashMap<Node<'d>, Option<bool>>>>,
    /// The nodes that [`Check::ahead`] has seen.
    ahead: RefCell<HashMap<(ShapeId, bool), HashSet<Node<'d>>>>,
    /// Whether what [`Check::conforms`] said depends on a query that failed.
    unsure: Cell<bool>,
    /// How many different results shapes have, if there is a limit.
    counts: RefCell<HashMap<ShapeId, usize>>,
    /// Shapes that could not be checked, and why.
    failed: RefCell<Vec<(ShapeId, String)>>,
}
impl Known<'_> {
    pub fn failed(self) -> Vec<(ShapeId, String)> {
        self.failed.into_inner()
    }
    pub fn count(&self, shape: ShapeId) {
        *self.counts.borrow_mut().entry(shape).or_default() += 1;
    }
    fn fail(&self, shape: ShapeId, why: String) {
        let mut all = self.failed.borrow_mut();
        if !all.contains(&(shape, why.clone())) {
            all.push((shape, why));
        }
    }
}

/// A node with the shape that it is checked for.
struct At<'a, 'd> {
    shape: ShapeId,
    focus: &'a Node<'d>,
    /// Where the path of the shape leads to.
    values: &'a [Node<'d>],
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
        if !self.reports(*id, &mut HashSet::new()) {
            return;
        }
        let t = self.triples;
        let mut seen = HashSet::new();
        for target in targets {
            if !self.reports(*id, &mut HashSet::new()) {
                break;
            }
            let nodes = match target {
                Target::Node(n) => vec![n.clone()],
                Target::Class(c) => t.of_class(c, self.part),
                Target::SubjectsOf(p) => t.subjects(p, None, self.part),
                Target::ObjectsOf(p) => {
                    let all = t.subjects(p, None, self.part);
                    all.iter().flat_map(|s| t.values(s, p, self.part)).collect()
                }
                Target::Select(q) => {
                    let ready = t.prepare(q);
                    let all = ready.and_then(|q| t.select(&q, &[], self.part, self.timeout));
                    match all {
                        Ok(all) => all.into_iter().map(|s| s.this).collect(),
                        Err(e) => {
                            self.known.fail(*id, format!("sh:target: {e}"));
                            vec![]
                        }
                    }
                }
            };
            self.ahead(*id, &nodes, false);
            for focus in nodes {
                if targets.len() == 1 && !matches!(target, Target::ObjectsOf(_) | Target::Select(_))
                    || seen.insert(focus.clone())
                {
                    self.shape(*id, &focus, 0, false, found);
                }
            }
        }
        let waiting = std::mem::take(&mut *self.known.waiting.borrow_mut());
        let mut waiting: Vec<_> = waiting.into_iter().collect();
        waiting.sort_unstable_by_key(|w| w.0);
        for ((shape, n), nodes) in waiting {
            if !self.is_open(shape) {
                continue;
            }
            if let Rule::Sparql(q) = &self.shapes.shapes[shape as usize].rules[n] {
                self.query((shape, n), q, &nodes, found);
            }
        }
    }
    fn is_serious(&self, id: ShapeId) -> bool {
        let of = &self.shapes.shapes[id as usize].severity;
        self.severity.is_none_or(|s| of.is_at_least(s))
    }
    /// Whether a shape can still have more results than there are.
    pub fn is_open(&self, id: ShapeId) -> bool {
        // one more than the limit, to know that there are more
        let is_full = |limit| {
            self.known
                .counts
                .borrow()
                .get(&id)
                .is_some_and(|n| *n > limit)
        };
        !self.limit.is_some_and(is_full)
    }
    /// Whether a shape, or one for its properties, is serious enough and can have more results.
    fn reports(&self, id: ShapeId, seen: &mut HashSet<ShapeId>) -> bool {
        self.is_serious(id) && self.is_open(id)
            || seen.insert(id)
                && self.shapes.shapes[id as usize]
                    .rules
                    .iter()
                    .any(|r| matches!(r, Rule::Property(s) if self.reports(*s, seen)))
    }
    /// Runs the queries inside other shapes for all nodes that these are checked for: one by one takes much longer.
    /// With `quiet`, the shape itself is inside another one.
    fn ahead(&self, id: ShapeId, nodes: &[Node<'d>], quiet: bool) {
        let has = &self.shapes.queried[id as usize];
        if !(if quiet { has.any } else { has.nested }) {
            return;
        }
        let nodes: Vec<_> = {
            let mut done = self.known.ahead.borrow_mut();
            let done = done.entry((id, quiet)).or_default();
            let new = nodes.iter().filter(|n| done.insert((*n).clone()));
            new.cloned().collect()
        };
        if nodes.is_empty() {
            return;
        }
        let s = &self.shapes.shapes[id as usize];
        let mut values = vec![];
        if let Some(p) = &s.path {
            nodes.iter().for_each(|n| self.walk(p, n, &mut values));
            once(&mut values);
        }
        let values = if s.path.is_some() { &values } else { &nodes };
        for (n, r) in s.rules.iter().enumerate() {
            match r {
                Rule::Sparql(_) if quiet => self.answer((id, n), &nodes),
                Rule::Property(s) => self.ahead(*s, values, quiet),
                _ if !quiet && !self.is_serious(id) => {}
                r => r.shapes().iter().for_each(|s| self.ahead(*s, values, true)),
            }
        }
    }
    /// The solutions of the query of a constraint. `None` if it cannot run.
    fn solutions(&self, at: Place, nodes: &[Node<'d>]) -> Option<Vec<Solution<'d>>> {
        let (shape, _) = at;
        let budget = self.budgets.of((self.run, at));
        if budget.is_broken {
            return None;
        }
        let start = Instant::now();
        let all = match &self.shapes.queries[&at] {
            Ok(q) => {
                // all together
                let left = self.timeout.map(|t| t.saturating_sub(budget.spent));
                let all = match left {
                    Some(t) if t.is_zero() => Err(QueryError::Timeout(t)),
                    _ => self.triples.select(q, nodes, self.sees, left),
                };
                all.map_err(|e| match (e, self.timeout) {
                    (QueryError::Timeout(_), Some(t)) => QueryError::Timeout(t).to_string(),
                    (e, _) => e.to_string(),
                })
            }
            Err(e) => Err(e.clone()),
        };
        self.budgets
            .add((self.run, at), start.elapsed(), all.is_err());
        match all {
            Ok(all) => return Some(all),
            Err(e) => self.known.fail(shape, format!("sh:sparql: {e}")),
        }
        None
    }
    fn says_failed(&self, shape: ShapeId, s: &Solution<'d>) -> bool {
        let failed = s
            .get("failure")
            .is_some_and(|f| self.triples.text(f) == "true");
        if failed {
            let why = "sh:sparql: the query says that it failed";
            self.known.fail(shape, why.into());
        }
        failed
    }
    /// Finds out whether nodes conform to a query.
    fn answer(&self, at: Place, nodes: &[Node<'d>]) {
        let Some(all) = self.solutions(at, nodes) else {
            return;
        };
        let mut known = self.known.answers.borrow_mut();
        let known = known.entry(at).or_default();
        known.extend(nodes.iter().map(|n| (n.clone(), Some(true))));
        for s in all {
            let failed = self.says_failed(at.0, &s);
            let ok = known.entry(s.this).or_insert(None);
            if !failed {
                *ok = Some(false);
            } else if *ok == Some(true) {
                *ok = None;
            }
        }
    }
    /// Reports the solutions of the query of a constraint.
    fn query(&self, at: Place, q: &Sparql, nodes: &[Node<'d>], found: &mut Sink<'_, 'd>) {
        let (shape, rule) = at;
        let t = self.triples;
        let all = self.solutions(at, nodes).unwrap_or_default();
        let is_node_shape = self.shapes.shapes[shape as usize].path.is_none();
        for s in all {
            if self.says_failed(shape, &s) {
                continue;
            }
            let messages = match s.get("message") {
                Some(m) => vec![match t.term(m) {
                    Term::Literal(l) => l,
                    _ => Literal::new_simple_literal(t.text(m)),
                }],
                None => q.messages.iter().map(|m| self.filled(m, &s)).collect(),
            };
            let property = s.get("path").filter(|p| p.kind() == NodeKind::Iri);
            found(Raw {
                shape,
                rule,
                component: "SPARQL",
                value: match s.get("value") {
                    None if is_node_shape => Some(s.this.clone()),
                    v => v.cloned(),
                },
                property: property.cloned(),
                count: None,
                language: None,
                messages,
                focus: s.this,
            });
        }
    }
    /// A message with the values of a solution in place of `{?name}` and `{$name}`.
    fn filled(&self, message: &Literal, s: &Solution<'d>) -> Literal {
        let mut out = String::new();
        let mut rest = message.value();
        while let Some(at) = rest.find('{') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let name = rest[1..].strip_prefix(['?', '$']);
            let name = name.and_then(|n| n.split_once('}')).map(|n| n.0);
            let value = name.and_then(|n| Some((n, s.get(n)?)));
            match value {
                Some((name, v)) => {
                    out.push_str(&self.triples.label(v));
                    rest = &rest[name.len() + 3..];
                }
                None => {
                    out.push('{');
                    rest = &rest[1..];
                }
            }
        }
        out += rest;
        match message.language() {
            Some(l) => Literal::new_language_tagged_literal_unchecked(out, l),
            None => Literal::new_typed_literal(out, message.datatype()),
        }
    }
    fn conforms(&self, id: ShapeId, n: &Node<'d>, depth: usize) -> bool {
        // most shapes are not deeper, and checked once
        let keep = depth > 1;
        if keep {
            let known = self.known.conform.borrow();
            if let Some(ok) = known.get(&id).and_then(|k| k.get(n)) {
                self.known
                    .unsure
                    .set(self.known.unsure.get() || ok.is_none());
                return ok.unwrap_or(true);
            }
        }
        let before = self.known.unsure.replace(false);
        let mut ok = true;
        self.shape(id, n, depth, true, &mut |_| ok = false);
        // one certain result is enough
        let unsure = ok && self.known.unsure.get();
        self.known.unsure.set(before || unsure);
        if keep {
            let mut known = self.known.conform.borrow_mut();
            known
                .entry(id)
                .or_default()
                .insert(n.clone(), (!unsure).then_some(ok));
        }
        ok
    }
    /// Whether the results for a node are not reported yet.
    fn is_new(&self, id: ShapeId, n: &Node<'d>) -> bool {
        let mut known = self.known.reported.borrow_mut();
        known.entry(id).or_default().insert(n.clone())
    }

    fn walk(&self, path: &Path<Node<'d>>, from: &Node<'d>, out: &mut Vec<Node<'d>>) {
        let t = self.triples;
        match path {
            Path::Property(p) => {
                if from.kind() != NodeKind::Literal {
                    out.append(&mut t.values_seen(from, p, self.sees));
                }
            }
            Path::Inverse(p) => match &**p {
                Path::Property(p) => out.append(&mut t.subjects_seen(p, from, self.sees)),
                // ^(a/b) is ^b/^a, and ^^a is a
                Path::Inverse(p) => self.walk(p, from, out),
                Path::Sequence(all) => {
                    let all = all.iter().rev().map(|p| Path::Inverse(Box::new(p.clone())));
                    self.walk(&Path::Sequence(all.collect()), from, out);
                }
                Path::Alternative(all) => {
                    for p in all {
                        self.walk(&Path::Inverse(Box::new(p.clone())), from, out);
                    }
                }
                // ^(a*) is (^a)*
                Path::ZeroOrMore(p) => self.closure(&Path::Inverse(p.clone()), from, true, out),
                Path::OneOrMore(p) => self.closure(&Path::Inverse(p.clone()), from, false, out),
                Path::ZeroOrOne(p) => {
                    out.push(from.clone());
                    self.walk(&Path::Inverse(p.clone()), from, out);
                }
            },
            Path::Sequence(all) => {
                let mut at = vec![from.clone()];
                for p in all {
                    let mut next = vec![];
                    at.iter().for_each(|x| self.walk(p, x, &mut next));
                    once(&mut next);
                    at = next;
                }
                out.append(&mut at);
            }
            Path::Alternative(all) => all.iter().for_each(|p| self.walk(p, from, out)),
            Path::ZeroOrMore(p) => self.closure(p, from, true, out),
            Path::OneOrMore(p) => self.closure(p, from, false, out),
            Path::ZeroOrOne(p) => {
                out.push(from.clone());
                self.walk(p, from, out);
            }
        }
    }
    /// All that a path leads to when it is repeated, and where it starts if `itself`.
    fn closure(&self, p: &Path<Node<'d>>, from: &Node<'d>, itself: bool, out: &mut Vec<Node<'d>>) {
        let (mut seen, mut open) = (HashSet::new(), vec![from.clone()]);
        if itself {
            seen.insert(from.clone());
            out.push(from.clone());
        }
        while let Some(n) = open.pop() {
            let mut next = vec![];
            self.walk(p, &n, &mut next);
            next.retain(|n| seen.insert(n.clone()));
            out.extend(next.iter().cloned());
            open.append(&mut next);
        }
    }
    fn shape(
        &self,
        id: ShapeId,
        focus: &Node<'d>,
        depth: usize,
        quiet: bool,
        found: &mut Sink<'_, 'd>,
    ) {
        let s = &self.shapes.shapes[id as usize];
        // those for its properties have a severity and a number of results of their own
        let runs = quiet || self.is_serious(id) && self.is_open(id);
        let wanted = |r: &Rule<Node<'d>>| runs || matches!(r, Rule::Property(_));
        if !s.rules.iter().any(wanted) {
            return;
        }
        let mut values = vec![];
        match &s.path {
            Some(p) => {
                self.walk(p, focus, &mut values);
                once(&mut values);
            }
            None => values.push(focus.clone()),
        }
        let at = At {
            shape: id,
            focus,
            values: &values,
            depth,
            quiet,
        };
        let unsure = &self.known.unsure;
        let mut any = unsure.get();
        for (n, r) in s.rules.iter().enumerate().filter(|r| wanted(r.1)) {
            unsure.set(false);
            // says nothing if it cannot know
            self.rule(n, r, &at, &mut |x| {
                if !unsure.get() {
                    found(x);
                }
            });
            any |= quiet && unsure.get();
        }
        unsure.set(any);
    }

    fn rule(&self, n: usize, rule: &Rule<Node<'d>>, at: &At<'_, 'd>, found: &mut Sink<'_, 'd>) {
        use Rule as R;
        let At {
            shape,
            focus,
            values,
            depth,
            quiet,
        } = *at;
        let conforms = |s: &ShapeId, v: &Node<'d>| self.conforms(*s, v, depth + 1);
        let raw = |value: Option<&Node<'d>>| Raw {
            shape,
            rule: n,
            component: rule.component(),
            focus: focus.clone(),
            value: value.cloned(),
            property: None,
            count: None,
            language: None,
            messages: vec![],
        };
        // what is not known of one value says nothing about the others
        let unsure = &self.known.unsure;
        let mut each = |ok: &dyn Fn(&Node<'d>) -> bool| {
            let mut any = false;
            for v in values {
                unsure.set(false);
                if !ok(v) {
                    found(raw(Some(v)));
                }
                any |= unsure.get();
            }
            unsure.set(any);
        };
        // to how many of these shapes a value conforms, or may; stops when these are enough
        let count = |all: &[ShapeId], v: &Node<'d>, enough: usize| {
            let (mut yes, mut maybe) = (0, 0);
            for s in all {
                if yes == enough {
                    break;
                }
                unsure.set(false);
                match conforms(s, v) {
                    _ if unsure.replace(false) => maybe += 1,
                    true => yes += 1,
                    false => {}
                }
            }
            (yes, maybe)
        };
        // one shape that a value does not conform to is enough, whatever else is not known
        let all_of = |all: &[ShapeId], v: &Node<'d>| {
            let ok = all.iter().all(|s| conforms(s, v));
            if !ok {
                unsure.set(false);
            }
            ok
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
                    found(raw(None));
                }
            }
            R::MinInclusive(x) => each(&|v| is(v, x, &[Greater, Equal])),
            R::MinExclusive(x) => each(&|v| is(v, x, &[Greater])),
            R::MaxInclusive(x) => each(&|v| is(v, x, &[Less, Equal])),
            R::MaxExclusive(x) => each(&|v| is(v, x, &[Less])),
            R::MinLength(n) => each(&|v| v.kind() != NodeKind::Blank && length(v) >= *n),
            R::MaxLength(n) => each(&|v| v.kind() != NodeKind::Blank && length(v) <= *n),
            R::LessThan(p) | R::LessThanOrEquals(p) => {
                let others = t.values_seen(focus, p, self.sees);
                let orders: &[_] = match rule {
                    R::LessThan(_) => &[Less],
                    _ => &[Less, Equal],
                };
                each(&|v| others.iter().all(|x| is(v, x, orders)));
            }
            R::Equals(p) | R::Disjoint(p) => {
                let others = t.values_seen(focus, p, self.sees);
                let others: HashSet<_> = others.into_iter().collect();
                if matches!(rule, R::Disjoint(_)) {
                    each(&|v| !others.contains(v));
                    return;
                }
                each(&|v| others.contains(v));
                let mut missing: Vec<_> = others.iter().filter(|v| !values.contains(v)).collect();
                // the same order each time
                missing.sort_by_cached_key(|v| t.term(v).to_string());
                missing.into_iter().for_each(|v| found(raw(Some(v))));
            }
            R::Pattern(p) => {
                each(&|v| v.kind() != NodeKind::Blank && p.regex.is_match(&t.text(v)));
            }
            R::LanguageIn(all) => each(&|v| {
                let ok = |l| all.iter().any(|range| is_in(l, range));
                v.language().is_some_and(ok)
            }),
            R::UniqueLang => {
                let mut counts = BTreeMap::new();
                for l in values.iter().filter_map(Node::language) {
                    *counts.entry(l.to_ascii_lowercase()).or_insert(0) += 1;
                }
                for (language, _) in counts.into_iter().filter(|c| c.1 > 1) {
                    found(Raw {
                        language: Some(language),
                        ..raw(None)
                    });
                }
            }
            R::And(all) => each(&|v| all_of(all, v)),
            R::Or(all) => each(&|v| {
                let (yes, maybe) = count(all, v, 1);
                unsure.set(yes == 0 && maybe > 0);
                yes > 0
            }),
            R::Xone(all) => each(&|v| {
                let (yes, maybe) = count(all, v, 2);
                unsure.set(yes < 2 && maybe > 0);
                yes == 1
            }),
            R::Not(s) => each(&|v| !conforms(s, v)),
            R::Node(s) => each(&|v| all_of(&[*s], v)),
            R::Property(s) if quiet => {
                if !values.iter().all(|v| all_of(&[*s], v)) {
                    found(raw(None));
                }
            }
            R::Property(s) => {
                for v in values {
                    if depth == 0 || self.is_new(*s, v) {
                        self.shape(*s, v, depth + 1, false, found);
                    }
                }
            }
            R::Sparql(_) if quiet => {
                let at = (shape, n);
                let known = || {
                    let all = self.known.answers.borrow();
                    all.get(&at).and_then(|k| k.get(focus).copied())
                };
                let ok = known().unwrap_or_else(|| {
                    self.answer(at, std::slice::from_ref(focus));
                    known().flatten()
                });
                match ok {
                    Some(true) => {}
                    Some(false) => found(raw(None)),
                    None => unsure.set(true),
                }
            }
            R::Sparql(_) => {
                let mut waiting = self.known.waiting.borrow_mut();
                let nodes = waiting.entry((shape, n)).or_default();
                nodes.push(focus.clone());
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
            R::Qualified {
                shape: s,
                others,
                min,
                max,
            } => {
                let each = values.iter().map(|v| match count(&[*s], v, 1) {
                    (0, 0) => (0, 0),
                    is => match count(others, v, 1) {
                        (0, 0) => is,
                        (0, _) => (0, 1),
                        _ => (0, 0),
                    },
                });
                let (n, maybe) = each.fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
                let of = |component| Raw {
                    component,
                    count: Some(n),
                    ..raw(None)
                };
                if min.is_some_and(|m| ((n + maybe) as u64) < m) {
                    found(of("QualifiedMinCount"));
                }
                if max.is_some_and(|m| n as u64 > m) {
                    found(of("QualifiedMaxCount"));
                }
                let known =
                    |m: &Option<u64>| m.is_none_or(|m| m <= n as u64 || m > (n + maybe) as u64);
                let below =
                    |m: &Option<u64>| m.is_none_or(|m| n as u64 > m || (n + maybe) as u64 <= m);
                unsure.set(!known(min) || !below(max));
            }
        }
    }
}
/// Whether a language is in a range, as `langMatches` has it: `en-GB` is in `en`.
fn is_in(language: &str, range: &str) -> bool {
    let start = language.get(..range.len());
    range == "*"
        || start.is_some_and(|s| s.eq_ignore_ascii_case(range))
            && matches!(language.as_bytes().get(range.len()), None | Some(b'-'))
}
fn once(all: &mut Vec<Node<'_>>) {
    if all.len() > 1 {
        let mut seen = HashSet::with_capacity(all.len());
        all.retain(|n| seen.insert(n.clone()));
    }
}
