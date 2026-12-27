// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What the query of a shape sees of other files.
//!
//! A shape runs on some files, which refer to objects and models of others. Of these the classes and the headers are
//! there too, in a graph of their own: [`WIDE`]. The patterns about a node that the query comes to are looked up in it.
//! Those that only list nodes are not: `?x a cim:Line` finds the lines of the files, and not also those to which
//! something in them refers.

use crate::focus::FOCUS;
use crate::term::TYPE;
use crate::view::is_header;
use crate::walk::{inside, inside_mut, mentions, within_mut};
use hashbrown::HashSet;
use oxrdf::{NamedNode, Variable};
use spargebra::algebra::{AggregateExpression, Expression, GraphPattern, PropertyPathExpression};
use spargebra::term::{NamedNodePattern, TermPattern, TriplePattern};

/// The name of the graph.
pub(crate) const WIDE: &str = "http://cimhare.invalid/wide";

/// Variables and blank nodes, as text.
type Names = HashSet<String>;

/// Looks up in [`WIDE`] what a query comes to.
pub(crate) fn widen(g: &mut GraphPattern) {
    change(g, &Names::from_iter(["?this".to_owned()]));
}

fn is_known(t: &TermPattern, known: &Names) -> bool {
    match t {
        TermPattern::Variable(_) | TermPattern::BlankNode(_) => known.contains(&t.to_string()),
        // it says which one
        _ => true,
    }
}
/// Adds what a pattern comes to: all that something refers to, and what gets its value from that. Without `EXISTS`,
/// which only checks.
fn collect(g: &GraphPattern, out: &mut Names) {
    use GraphPattern as G;
    let mut add = |t: &TermPattern| {
        if matches!(t, TermPattern::Variable(_) | TermPattern::BlankNode(_)) {
            out.insert(t.to_string());
        }
    };
    match g {
        G::Bgp { patterns } => {
            let is_type =
                |p: &NamedNodePattern| matches!(p, NamedNodePattern::NamedNode(p) if *p == TYPE);
            let all = patterns.iter().filter(|t| !is_type(&t.predicate));
            all.for_each(|t| add(&t.object));
        }
        G::Path {
            subject,
            path,
            object,
        } => {
            add(object);
            if goes_back(path) {
                add(subject);
            }
        }
        G::Values { variables, .. } => {
            out.extend(variables.iter().map(ToString::to_string));
        }
        _ => {}
    }
    inside(g).0.into_iter().for_each(|g| collect(g, out));
    let mut from = |v: &Variable, e: &Expression| {
        let names = |n: &String| n.strip_prefix('?').map(Variable::new_unchecked);
        if out.iter().filter_map(names).any(|n| mentions(e, &n)) {
            out.insert(v.to_string());
        }
    };
    match g {
        G::Extend {
            variable,
            expression,
            ..
        } => from(variable, expression),
        G::Group { aggregates, .. } => {
            for (v, a) in aggregates {
                if let AggregateExpression::FunctionCall { expr, .. } = a {
                    from(v, expr);
                }
            }
        }
        _ => {}
    }
}
fn goes_back(p: &PropertyPathExpression) -> bool {
    use PropertyPathExpression as P;
    match p {
        P::Reverse(_) => true,
        P::NamedNode(_) | P::NegatedPropertySet(_) => false,
        P::ZeroOrMore(p) | P::OneOrMore(p) | P::ZeroOrOne(p) => goes_back(p),
        P::Sequence(a, b) | P::Alternative(a, b) => goes_back(a) || goes_back(b),
    }
}
/// Whether a path from any node lists nodes by what the other files say about them. Adds whether it can have no steps.
fn lists(p: &PropertyPathExpression) -> (bool, bool) {
    use PropertyPathExpression as P;
    match p {
        P::NamedNode(p) => (p.as_str() == TYPE || is_header(p.as_str()), false),
        P::NegatedPropertySet(_) => (true, false),
        // its last step comes first
        P::Reverse(p) => (any_lists(p), lists(p).1),
        P::ZeroOrMore(p) | P::ZeroOrOne(p) => (lists(p).0, true),
        P::OneOrMore(p) => lists(p),
        P::Sequence(a, b) => {
            let (a, b) = (lists(a), lists(b));
            (a.0 || a.1 && b.0, a.1 && b.1)
        }
        P::Alternative(a, b) => {
            let (a, b) = (lists(a), lists(b));
            (a.0 || b.0, a.1 || b.1)
        }
    }
}
fn any_lists(p: &PropertyPathExpression) -> bool {
    use PropertyPathExpression as P;
    match p {
        P::Sequence(a, b) | P::Alternative(a, b) => any_lists(a) || any_lists(b),
        P::Reverse(p) | P::ZeroOrMore(p) | P::OneOrMore(p) | P::ZeroOrOne(p) => any_lists(p),
        p => lists(p).0,
    }
}

fn change(g: &mut GraphPattern, known: &Names) {
    let mut known = known.clone();
    // the value of one can be that of one that comes later
    loop {
        let before = known.len();
        collect(g, &mut known);
        if known.len() == before {
            break;
        }
    }
    replace(g, &known);
}
fn replace(g: &mut GraphPattern, known: &Names) {
    use GraphPattern as G;
    let wide = |inner: GraphPattern| G::Graph {
        name: NamedNode::new_unchecked(WIDE).into(),
        inner: Box::new(inner),
    };
    match g {
        G::Bgp { patterns } => {
            let is_wide = |t: &TriplePattern| {
                let focus = matches!(&t.predicate, NamedNodePattern::NamedNode(p) if *p == FOCUS);
                !focus && is_known(&t.subject, known)
            };
            let (about, others): (Vec<_>, Vec<_>) =
                std::mem::take(patterns).into_iter().partition(is_wide);
            let about_is_empty = about.is_empty();
            let about = wide(G::Bgp { patterns: about });
            *g = match (about_is_empty, others.is_empty()) {
                (true, _) => G::Bgp { patterns: others },
                (_, true) => about,
                _ => G::Join {
                    left: Box::new(G::Bgp { patterns: others }),
                    right: Box::new(about),
                },
            };
        }
        G::Path {
            subject,
            path,
            object,
        } => {
            let is_from_known = is_known(subject, known) && !goes_back(path);
            let is_between = is_known(subject, known) && is_known(object, known);
            if is_from_known || is_between || !lists(path).0 {
                *g = wide(std::mem::take(g));
            }
        }
        // these say themselves where to look
        G::Graph { .. } | G::Service { .. } => {}
        g => {
            let mut open: Vec<&mut Expression> = match g {
                G::Filter { expr, .. } => vec![expr],
                G::LeftJoin { expression, .. } => expression.iter_mut().collect(),
                G::Extend { expression, .. } => vec![expression],
                _ => vec![],
            };
            while let Some(e) = open.pop() {
                let (patterns, expressions) = within_mut(e);
                patterns.into_iter().for_each(|g| change(g, known));
                open.extend(expressions);
            }
            inside_mut(g).into_iter().for_each(|g| replace(g, known));
        }
    }
}
