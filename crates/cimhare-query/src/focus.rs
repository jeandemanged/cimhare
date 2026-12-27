// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The queries in SHACL shapes: a `SELECT` about given nodes, its `$this`.
//!
//! SHACL runs such a query once for each node, with `$this` replaced by it. Here it runs once for many: `$this` stays a
//! variable, and wherever its value matters before a pattern gives it one, a triple that only the nodes have is
//! added. What SHACL forbids in these queries is also what could make a difference: `MINUS`, and subqueries that
//! use `$this` without selecting it. For what a query sees of other files, see [`crate::wide`].

use crate::check::Check;
use crate::term::{SUB_CLASS_OF, TYPE, Term};
use crate::triples::{Node, NodeKind, Sees, Triples};
use crate::view::{About, BASE, Wanted, is_header};
use crate::walk::{
    inside, inside_mut, is, is_name, mentions, names_of_groups, uses, within, within_mut,
};
use crate::wide::widen;
use crate::{QueryError, failed, limit, stack, unsupported};
use hashbrown::{HashMap, HashSet};
use oxrdf::{NamedNode, Variable};
use spareval::{CancellationToken, QueryEvaluationError, QueryEvaluator, QueryResults};
use spargebra::algebra::{
    AggregateExpression, Expression, GraphPattern, OrderExpression, PropertyPathExpression,
};
use spargebra::term::{NamedNodePattern, TermPattern, TriplePattern};
use spargebra::{Query, SparqlParser};
use std::rc::Rc;
use std::time::Duration;

/// The subject, and the predicate, of the triple that only the nodes have.
pub(crate) const FOCUS: &str = "http://cimhare.invalid/focus";
/// Parts of a query inside one another: much more than anyone writes, and little enough for [`STACK`].
const PARTS: usize = 1_000;
/// Stack that a thread needs for [`Triples::select`].
pub const STACK: usize = 64 << 20;

/// The nodes that a query is about.
pub(crate) struct Focus<'d> {
    order: Vec<Term<'d>>,
    set: HashSet<Term<'d>>,
}
impl<'d> Focus<'d> {
    fn of(nodes: &[Node<'d>]) -> Focus<'d> {
        let mut set = HashSet::with_capacity(nodes.len());
        let order = nodes.iter().map(|n| n.0.clone());
        let order = order.filter(|n| set.insert(n.clone())).collect();
        Focus { order, set }
    }
    /// Those that a pattern can mean.
    pub fn find(&self, o: Option<&Term<'d>>) -> Vec<Term<'d>> {
        match o {
            Some(o) if self.set.contains(o) => vec![o.clone()],
            Some(_) => vec![],
            None => self.order.clone(),
        }
    }
}

/// A `SELECT` about nodes, or for them.
#[derive(Clone, PartialEq, Debug)]
pub struct Select {
    query: Query,
    /// Whether a path from the node can have no steps, so that it leads to the node itself even if the data does not
    /// have it.
    stays: bool,
    /// Of the rows of each node, those to leave out and to take.
    slice: (usize, Option<usize>),
    /// It has to run for each node by itself.
    single: bool,
    /// Whether it gives nodes, instead of being about them.
    is_target: bool,
}

/// One solution.
pub struct Solution<'d> {
    /// The node that it is about.
    pub this: Node<'d>,
    values: Vec<Option<Node<'d>>>,
    names: Rc<HashMap<String, usize>>,
}
impl<'d> Solution<'d> {
    /// The value of a variable, by its name without `?`.
    pub fn get(&self, name: &str) -> Option<&Node<'d>> {
        self.values[*self.names.get(name)?].as_ref()
    }
}

fn this() -> Variable {
    Variable::new_unchecked("this")
}

impl Select {
    /// Reads the query of a constraint, with the prefixes that it can use. `$this` is each node to check.
    ///
    /// # Errors
    /// If it is not valid, or cannot be used for this.
    pub fn constraint(text: &str, prefixes: &[(String, String)]) -> Result<Select, QueryError> {
        Select::read(text, prefixes, false)
    }
    /// The same for a query that finds the nodes to check: `?this`.
    ///
    /// # Errors
    /// See [`Select::constraint`].
    pub fn target(text: &str, prefixes: &[(String, String)]) -> Result<Select, QueryError> {
        Select::read(text, prefixes, true)
    }
    fn read(
        text: &str,
        prefixes: &[(String, String)],
        is_target: bool,
    ) -> Result<Select, QueryError> {
        stack::check(text)?;
        stack::with(|| {
            let mut parser = SparqlParser::new().with_base_iri(BASE).map_err(failed)?;
            for (name, iri) in prefixes {
                parser = parser.with_prefix(name, iri).map_err(|e| {
                    QueryError::Syntax(format!("the namespace of the prefix {name}: {e}"))
                })?;
            }
            let query = parser.parse_query(text);
            let query = query.map_err(|e| {
                let e = e.to_string();
                let missing = e
                    .contains("Prefix not found")
                    .then(|| undeclared(text, prefixes));
                QueryError::Syntax(match missing.flatten() {
                    Some(p) => format!("the prefix {p}: is not declared"),
                    None => e,
                })
            })?;
            Select::of(query, is_target)
        })?
    }
    fn of(mut query: Query, is_target: bool) -> Result<Select, QueryError> {
        let Query::Select {
            pattern, dataset, ..
        } = &mut query
        else {
            return unsupported("a query that is not a SELECT");
        };
        if dataset.is_some() {
            return unsupported("FROM in the query of a shape");
        }
        for name in ["currentShape", "shapesGraph"] {
            if anywhere(pattern, &Variable::new_unchecked(name)) {
                return unsupported(&format!("${name}"));
            }
        }
        names_of_groups(pattern);
        let mut stays = false;
        paths(pattern, &mut |_| stays = true);
        let mut parts = 0;
        count(pattern, &mut parts)?;
        if !selects_this(pattern) {
            return Err(QueryError::Syntax("it does not select $this".into()));
        }
        let (mut slice, mut single) = ((0, None), false);
        if !is_target {
            // for each node, not for all of them
            if let GraphPattern::Slice {
                inner,
                start,
                length,
            } = pattern
            {
                slice = (*start, *length);
                *pattern = std::mem::take(inner);
            }
            Prepare {
                this: this(),
                single: &mut single,
            }
            .pattern(pattern, true)?;
        }
        Ok(Select {
            query,
            stays,
            slice,
            single,
            is_target,
        })
    }
    /// The query for one node, with the node itself in the paths of [`Select::stays`].
    fn with(&self, node: &oxrdf::Term) -> Select {
        let mut out = self.clone();
        let node: TermPattern = node.clone().into();
        if let Query::Select { pattern, .. } = &mut out.query {
            paths(pattern, &mut |g| stay(g, &node));
        }
        out
    }
    /// The classes and properties that it looks for, but for those that every dataset has.
    pub fn names(&self) -> Vec<&str> {
        let mut out = vec![];
        if let Query::Select { pattern, .. } = &self.query {
            names(pattern, &mut out);
        }
        // everything has these
        let general = |n: &str| [TYPE, SUB_CLASS_OF].contains(&n) || is_header(n);
        out.retain(|n| !general(n) && *n != FOCUS);
        out
    }
}

/// The first prefix of a text that is not among these, for a message.
fn undeclared<'t>(text: &'t str, prefixes: &[(String, String)]) -> Option<&'t str> {
    let parts = text.split(|c: char| !(c.is_alphanumeric() || ":-_.".contains(c)));
    let mut names = parts.filter_map(|p| Some(p.split_once(':')?.0));
    names.find(|n| *n != "_" && !prefixes.iter().any(|p| p.0 == *n))
}

/// Whether the solutions have `$this`.
fn selects_this(g: &GraphPattern) -> bool {
    match g {
        GraphPattern::Project { variables, .. } => variables.contains(&this()),
        GraphPattern::Distinct { inner }
        | GraphPattern::Reduced { inner }
        | GraphPattern::Slice { inner, .. } => selects_this(inner),
        _ => false,
    }
}

/// Refuses what is too large for the stack of [`STACK`].
fn count(g: &GraphPattern, parts: &mut usize) -> Result<(), QueryError> {
    let more = match g {
        GraphPattern::Bgp { patterns } => patterns.len(),
        GraphPattern::Path { path, .. } => steps(path),
        GraphPattern::Values { bindings, .. } => bindings.len() / 100,
        _ => 1,
    };
    *parts += more;
    if *parts > PARTS {
        return Err(stack::too_large());
    }
    let (patterns, expressions) = inside(g);
    patterns.into_iter().try_for_each(|g| count(g, parts))?;
    expressions.into_iter().try_for_each(|e| count_in(e, parts))
}
fn count_in(e: &Expression, parts: &mut usize) -> Result<(), QueryError> {
    let (patterns, expressions) = within(e);
    if patterns.is_empty() && expressions.is_empty() {
        return Ok(());
    }
    *parts += 1;
    if *parts > PARTS {
        return Err(stack::too_large());
    }
    patterns.into_iter().try_for_each(|g| count(g, parts))?;
    expressions.into_iter().try_for_each(|e| count_in(e, parts))
}
fn steps(p: &PropertyPathExpression) -> usize {
    use PropertyPathExpression as P;
    match p {
        P::NamedNode(_) => 1,
        P::NegatedPropertySet(all) => 1 + all.len(),
        P::Reverse(p) | P::ZeroOrMore(p) | P::OneOrMore(p) | P::ZeroOrOne(p) => 1 + steps(p),
        P::Sequence(a, b) | P::Alternative(a, b) => 1 + steps(a) + steps(b),
    }
}

fn names<'q>(g: &'q GraphPattern, out: &mut Vec<&'q str>) {
    match g {
        GraphPattern::Bgp { patterns } => {
            for t in patterns {
                let NamedNodePattern::NamedNode(p) = &t.predicate else {
                    continue;
                };
                out.push(p.as_str());
                if let (TYPE | SUB_CLASS_OF, TermPattern::NamedNode(c)) = (p.as_str(), &t.object) {
                    out.push(c.as_str());
                }
            }
        }
        GraphPattern::Path {
            subject,
            path,
            object,
        } => {
            let before = out.len();
            names_in(path, out);
            let is_class = |n: &&str| [TYPE, SUB_CLASS_OF].contains(n);
            if out[before..].iter().any(is_class) {
                for end in [subject, object] {
                    if let TermPattern::NamedNode(c) = end {
                        out.push(c.as_str());
                    }
                }
            }
        }
        _ => {}
    }
    let (patterns, expressions) = inside(g);
    patterns.into_iter().for_each(|g| names(g, out));
    let mut open = expressions;
    while let Some(e) = open.pop() {
        let (patterns, expressions) = within(e);
        patterns.into_iter().for_each(|g| names(g, out));
        open.extend(expressions);
    }
}
fn names_in<'q>(p: &'q PropertyPathExpression, out: &mut Vec<&'q str>) {
    use PropertyPathExpression as P;
    match p {
        P::NamedNode(n) => out.push(n.as_str()),
        P::NegatedPropertySet(_) => {}
        P::Reverse(p) | P::ZeroOrMore(p) | P::OneOrMore(p) | P::ZeroOrOne(p) => names_in(p, out),
        P::Sequence(a, b) | P::Alternative(a, b) => {
            names_in(a, out);
            names_in(b, out);
        }
    }
}

/// Whether a variable of this name is used at all.
fn anywhere(g: &GraphPattern, v: &Variable) -> bool {
    fn within_any(e: &Expression, v: &Variable) -> bool {
        let (patterns, expressions) = within(e);
        matches!(e, Expression::Variable(x) | Expression::Bound(x) if x == v)
            || patterns.into_iter().any(|g| anywhere(g, v))
            || expressions.into_iter().any(|e| within_any(e, v))
    }
    let (patterns, expressions) = inside(g);
    let own = match g {
        GraphPattern::Bgp { .. }
        | GraphPattern::Path { .. }
        | GraphPattern::Values { .. }
        | GraphPattern::Project { .. } => uses(g, v),
        GraphPattern::Graph { name, .. } => is_name(name, v),
        _ => false,
    };
    own || patterns.into_iter().any(|g| anywhere(g, v))
        || expressions.into_iter().any(|e| within_any(e, v))
}
/// Calls `f` for the paths from or to `$this` that can have no steps.
fn paths(g: &mut GraphPattern, f: &mut dyn FnMut(&mut GraphPattern)) {
    fn stays(p: &PropertyPathExpression) -> bool {
        use PropertyPathExpression as P;
        match p {
            P::ZeroOrMore(_) | P::ZeroOrOne(_) => true,
            P::Reverse(p) | P::OneOrMore(p) => stays(p),
            P::Sequence(a, b) => stays(a) && stays(b),
            P::Alternative(a, b) => stays(a) || stays(b),
            P::NamedNode(_) | P::NegatedPropertySet(_) => false,
        }
    }
    if let GraphPattern::Path {
        subject,
        path,
        object,
    } = g
    {
        if stays(path) && [&*subject, &*object].iter().any(|t| is(t, &this())) {
            f(g);
        }
        return;
    }
    let mut open: Vec<&mut Expression> = match g {
        GraphPattern::Filter { expr, .. } => vec![expr],
        GraphPattern::LeftJoin { expression, .. } => expression.iter_mut().collect(),
        GraphPattern::Extend { expression, .. } => vec![expression],
        _ => vec![],
    };
    while let Some(e) = open.pop() {
        let (patterns, expressions) = within_mut(e);
        patterns.into_iter().for_each(|g| paths(g, f));
        open.extend(expressions);
    }
    inside_mut(g).into_iter().for_each(|g| paths(g, f));
}
/// Whether all solutions of a pattern have a value for a variable.
fn binds(g: &GraphPattern, v: &Variable) -> bool {
    use GraphPattern as G;
    match g {
        G::Bgp { .. } | G::Path { .. } => uses(g, v),
        G::Join { left, right } => binds(left, v) || binds(right, v),
        G::Union { left, right } => binds(left, v) && binds(right, v),
        G::LeftJoin { left, .. } | G::Minus { left, .. } => binds(left, v),
        G::Graph { name, inner } => is_name(name, v) || binds(inner, v),
        G::Filter { inner, .. }
        | G::Extend { inner, .. }
        | G::OrderBy { inner, .. }
        | G::Distinct { inner }
        | G::Reduced { inner }
        | G::Slice { inner, .. } => binds(inner, v),
        G::Project { inner, variables }
        | G::Group {
            inner, variables, ..
        } => variables.contains(v) && binds(inner, v),
        G::Values { .. } | G::Service { .. } => false,
    }
}

/// The triple that only the nodes have.
fn focus() -> TriplePattern {
    let node = NamedNode::new_unchecked(FOCUS);
    TriplePattern {
        // as an object it can be a literal, which the optimizer has to know
        subject: node.clone().into(),
        predicate: node.into(),
        object: this().into(),
    }
}
fn add_focus(g: &mut GraphPattern) {
    let nodes = GraphPattern::Bgp {
        patterns: vec![focus()],
    };
    *g = GraphPattern::Join {
        left: Box::new(nodes),
        right: Box::new(std::mem::take(g)),
    };
}
/// Adds to a path from or to `$this`, which is one node, that it leads to the node itself: the evaluator only finds that
/// for nodes that the data has.
fn stay(g: &mut GraphPattern, node: &TermPattern) {
    let GraphPattern::Path {
        subject, object, ..
    } = g
    else {
        return;
    };
    let other = match is(subject, &this()) {
        true => object.clone(),
        false => subject.clone(),
    };
    for end in [subject, object] {
        if is(end, &this()) {
            *end = node.clone();
        }
    }
    add_focus(g);
    let nodes = GraphPattern::Bgp {
        patterns: vec![focus()],
    };
    let same = |e: Expression| Expression::SameTerm(Box::new(this().into()), Box::new(e));
    let itself = match other {
        TermPattern::Variable(v) if v == this() => nodes,
        TermPattern::Variable(variable) => GraphPattern::Extend {
            inner: Box::new(nodes),
            variable,
            expression: this().into(),
        },
        TermPattern::NamedNode(n) => GraphPattern::Filter {
            expr: same(n.into()),
            inner: Box::new(nodes),
        },
        TermPattern::Literal(l) => GraphPattern::Filter {
            expr: same(l.into()),
            inner: Box::new(nodes),
        },
        // the middle of a longer path, which goes on only from a node that the data has
        TermPattern::BlankNode(_) => return,
    };
    *g = GraphPattern::Distinct {
        inner: Box::new(GraphPattern::Union {
            left: Box::new(std::mem::take(g)),
            right: Box::new(itself),
        }),
    };
}
/// Changes a query so that its solutions for all nodes are those that it has for each of them.
struct Prepare<'a> {
    this: Variable,
    single: &'a mut bool,
}
impl Prepare<'_> {
    /// Adds the triple of the nodes where it is read first.
    fn add(&self, g: &mut GraphPattern) {
        use GraphPattern as G;
        match g {
            G::Bgp { patterns } => patterns.insert(0, focus()),
            G::Filter { inner, .. } | G::Extend { inner, .. } | G::OrderBy { inner, .. } => {
                self.add(inner);
            }
            G::LeftJoin { left, .. } | G::Join { left, .. } => self.add(left),
            _ => add_focus(g),
        }
    }
    /// With `need`, all solutions have to say which node they are about.
    fn pattern(&mut self, g: &mut GraphPattern, need: bool) -> Result<(), QueryError> {
        use GraphPattern as G;
        let v = self.this.clone();
        match g {
            G::Bgp { .. } | G::Path { .. } => {}
            G::Values { variables, .. } => {
                if variables.contains(&v) {
                    return unsupported("VALUES for $this, which SHACL does not allow");
                }
            }
            G::Minus { .. } => return unsupported("MINUS, which SHACL does not allow in shapes"),
            G::Service { .. } => return unsupported("SERVICE: queries see only the dataset"),
            G::Join { left, right } => {
                self.pattern(left, false)?;
                self.pattern(right, false)?;
            }
            G::Union { left, right } => {
                self.pattern(left, need)?;
                self.pattern(right, need)?;
            }
            G::LeftJoin {
                left,
                right,
                expression,
            } => {
                let need =
                    need || uses(right, &v) || expression.as_ref().is_some_and(|e| mentions(e, &v));
                self.pattern(left, need)?;
                self.pattern(right, false)?;
                if let Some(e) = expression {
                    self.expression(e)?;
                }
            }
            G::Filter { expr, inner } => {
                self.pattern(inner, need || mentions(expr, &v))?;
                self.expression(expr)?;
            }
            G::Extend {
                inner,
                variable,
                expression,
            } => {
                if *variable == v {
                    return unsupported("BIND or AS for $this, which SHACL does not allow");
                }
                self.pattern(inner, need || mentions(expression, &v))?;
                self.expression(expression)?;
            }
            G::OrderBy { inner, expression } => {
                let mut need = need;
                for e in expression {
                    let (OrderExpression::Asc(e) | OrderExpression::Desc(e)) = e;
                    need |= mentions(e, &v);
                    self.expression(e)?;
                }
                self.pattern(inner, need)?;
            }
            G::Graph { inner, .. } | G::Distinct { inner } | G::Reduced { inner } => {
                self.pattern(inner, need)?;
            }
            G::Slice { inner, .. } => {
                // so many for each node
                let own = uses(inner, &v);
                *self.single |= own;
                self.pattern(inner, need && own)?;
            }
            G::Group {
                inner,
                variables,
                aggregates,
            } => {
                for (_, a) in aggregates {
                    if let AggregateExpression::FunctionCall { expr, .. } = a {
                        self.expression(expr)?;
                    }
                }
                self.pattern(inner, variables.contains(&v))?;
            }
            G::Project { inner, variables } => {
                if variables.contains(&v) {
                    self.pattern(inner, true)?;
                    // the query need not look at anything else
                    self.within_groups(inner);
                } else if uses(inner, &v) {
                    return unsupported("a subquery that uses $this without selecting it");
                } else {
                    self.pattern(inner, false)?;
                }
            }
        }
        if need && !binds(g, &v) {
            self.add(g);
        }
        Ok(())
    }
    /// Adds the triple inside `GROUP BY`, `HAVING` and the like.
    fn within_groups(&self, g: &mut GraphPattern) {
        use GraphPattern as G;
        match g {
            G::Filter { inner, .. }
            | G::Extend { inner, .. }
            | G::OrderBy { inner, .. }
            | G::Group { inner, .. } => self.within_groups(inner),
            g => self.add(g),
        }
    }
    /// The nodes are known where an expression is evaluated.
    fn expression(&mut self, e: &mut Expression) -> Result<(), QueryError> {
        let (patterns, expressions) = within_mut(e);
        for g in patterns {
            self.pattern(g, false)?;
        }
        expressions.into_iter().try_for_each(|e| self.expression(e))
    }
}

impl<'d> Triples<'d> {
    /// Makes a query ready for this dataset.
    ///
    /// # Errors
    /// If it uses something that is not supported.
    pub fn prepare(&self, select: &Select) -> Result<Select, QueryError> {
        let mut out = select.clone();
        if let Query::Select { pattern, .. } = &mut out.query {
            Check::run(
                &self.view,
                self.view.set(),
                crate::Values::Typed,
                &[],
                pattern,
            )?;
            // a target finds its nodes in the files that the shape is for
            if !out.is_target {
                widen(pattern);
            }
        }
        Ok(out)
    }
    /// Runs a query that is [ready](Triples::prepare), for all nodes at once. The solutions are in their order. Needs
    /// a thread with a stack of [`STACK`].
    ///
    /// # Errors
    /// If it takes too long or cannot be evaluated.
    pub fn select<'p>(
        &self,
        select: &Select,
        nodes: &[Node<'d>],
        sees: impl Into<Sees<'p>>,
        timeout: Option<Duration>,
    ) -> Result<Vec<Solution<'d>>, QueryError> {
        let sees = sees.into();
        limit::within(timeout, |token| {
            if select.is_target {
                return self.run(select, None, sees, &token);
            }
            if select.stays {
                let (alone, others): (Vec<_>, _) =
                    nodes.iter().cloned().partition(|n| self.is_absent(n, sees));
                if !alone.is_empty() {
                    let mut plain = select.clone();
                    plain.stays = false;
                    let mut out = self.each(&plain, &others, sees, &token)?;
                    for n in alone {
                        let one = plain.with(&self.term(&n));
                        out.append(&mut self.each(&one, &[n], sees, &token)?);
                    }
                    return Ok(out);
                }
            }
            self.each(select, nodes, sees, &token)
        })
    }
    /// Whether a node may not be in the data. Of a literal that would take long to find out.
    fn is_absent(&self, n: &Node<'d>, sees: Sees<'_>) -> bool {
        let around = sees.around();
        let none = |s, o| {
            let mut all = self.view.find_around(Wanted { s, p: None, o }, &around);
            all.next().is_none()
        };
        match n.kind() {
            NodeKind::Literal => true,
            NodeKind::Iri => none(Some(&n.0), None) && none(None, Some(&n.0)),
            NodeKind::Blank => false,
        }
    }
    fn each(
        &self,
        select: &Select,
        nodes: &[Node<'d>],
        sees: Sees<'_>,
        token: &CancellationToken,
    ) -> Result<Vec<Solution<'d>>, QueryEvaluationError> {
        if !select.single {
            return self.run(select, Some(Focus::of(nodes)), sees, token);
        }
        let mut out = vec![];
        for n in nodes {
            let one = Focus::of(std::slice::from_ref(n));
            out.append(&mut self.run(select, Some(one), sees, token)?);
        }
        Ok(out)
    }
    fn run(
        &self,
        select: &Select,
        focus: Option<Focus<'d>>,
        sees: Sees<'_>,
        token: &CancellationToken,
    ) -> Result<Vec<Solution<'d>>, QueryEvaluationError> {
        let focus = focus.map(Rc::new);
        let view = self.view.about(About {
            around: sees.around(),
            nodes: focus.clone(),
        });
        let evaluator = QueryEvaluator::new().with_cancellation_token(token.clone());
        let QueryResults::Solutions(solutions) = evaluator.prepare(&select.query).execute(view)?
        else {
            return Ok(vec![]);
        };
        let variables = solutions.variables().to_vec();
        let names = variables.iter().enumerate();
        let names: HashMap<_, _> = names.map(|(n, v)| (v.as_str().to_owned(), n)).collect();
        let names = Rc::new(names);
        let mut out = vec![];
        for s in solutions {
            let s = s?;
            let mut values = (0..variables.len()).map(|n| s.get(n).map(|t| self.node(t.clone())));
            let values: Vec<_> = values.by_ref().collect();
            // of a target it can be missing
            let Some(this) = names.get("this").and_then(|n| values[*n].clone()) else {
                continue;
            };
            out.push(Solution {
                this,
                values,
                names: names.clone(),
            });
        }
        let Some(focus) = focus else { return Ok(out) };
        let place: HashMap<_, _> = focus.order.iter().zip(0_usize..).collect();
        // keeps the order of ORDER BY for each
        out.sort_by_cached_key(|s| place.get(&s.this.0).copied());
        let (skip, take) = select.slice;
        if (skip, take) != (0, None) {
            let (mut last, mut n) = (None, 0);
            out.retain(|s| {
                n = if last.as_ref() == Some(&s.this) {
                    n + 1
                } else {
                    0
                };
                last = Some(s.this.clone());
                n >= skip && take.is_none_or(|t| n - skip < t)
            });
        }
        Ok(out)
    }
}
