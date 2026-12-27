// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What the query of a shape sees of files that the shape does not run on.
//!
//! What something is that a file refers to is often only in another file: its class, or the header of a model. The
//! paths of shapes look there, so queries do too, but only at the end of a reference in the same query: `?x a c:Line`
//! by itself finds the lines of the files that the shape runs on. In `$this c:Pin.Line ?x . ?x a c:Line` the second
//! pattern is changed to a predicate that has more triples, of which only those of `?x` are left.
//!
//! This is decided from the query alone, never from the order in which it is evaluated.

use crate::focus::WIDE;
use crate::term::TYPE;
use crate::view::{DCAT, DCT, MD};
use crate::walk::{inside_mut, within_mut};
use hashbrown::HashSet;
use oxrdf::NamedNode;
use spargebra::algebra::{Expression, GraphPattern, PropertyPathExpression};
use spargebra::term::{NamedNodePattern, TermPattern, TriplePattern};

/// Variables and blank nodes, as text.
type Ends = HashSet<String>;

/// With `reached`, `$this` is at the end of a reference itself.
pub(crate) fn widen(g: &mut GraphPattern, reached: bool) {
    let this = reached.then(|| "?this".to_owned());
    pattern(g, &this.into_iter().collect());
}

fn name(t: &TermPattern) -> Option<String> {
    matches!(t, TermPattern::Variable(_) | TermPattern::BlankNode(_)).then(|| t.to_string())
}
/// What is at the end of a reference in all solutions of a pattern.
fn ends(g: &GraphPattern) -> Ends {
    use GraphPattern as G;
    match g {
        G::Bgp { patterns } => {
            let refers = |t: &&TriplePattern| {
                !matches!(&t.predicate, NamedNodePattern::NamedNode(p) if p.as_str() == TYPE)
                    && !matches!(&t.subject, TermPattern::NamedNode(s) if s.as_str() == crate::focus::FOCUS)
            };
            let all = patterns.iter().filter(refers);
            all.filter_map(|t| name(&t.object)).collect()
        }
        G::Path { path, object, .. } if is_forward(path) => name(object).into_iter().collect(),
        G::Join { left, right } => {
            let mut out = ends(left);
            out.extend(ends(right));
            out
        }
        G::Union { left, right } => {
            let right = ends(right);
            let mut out = ends(left);
            out.retain(|v| right.contains(v));
            out
        }
        G::LeftJoin { left, .. } | G::Minus { left, .. } => ends(left),
        G::Filter { inner, .. }
        | G::Extend { inner, .. }
        | G::OrderBy { inner, .. }
        | G::Distinct { inner }
        | G::Reduced { inner }
        | G::Slice { inner, .. } => ends(inner),
        G::Project { inner, variables }
        | G::Group {
            inner, variables, ..
        } => only(&ends(inner), variables),
        _ => Ends::new(),
    }
}
fn only(of: &Ends, variables: &[oxrdf::Variable]) -> Ends {
    let all = variables.iter().map(ToString::to_string);
    all.filter(|v| of.contains(v)).collect()
}
/// Whether a path has a step, and all go from the subject to the object.
fn is_forward(p: &PropertyPathExpression) -> bool {
    use PropertyPathExpression as P;
    match p {
        P::NamedNode(p) => p.as_str() != TYPE,
        P::Sequence(a, b) | P::Alternative(a, b) => is_forward(a) && is_forward(b),
        P::OneOrMore(p) => is_forward(p),
        _ => false,
    }
}

/// `known` are the ends in the patterns that this one is joined with.
fn pattern(g: &mut GraphPattern, known: &Ends) {
    use GraphPattern as G;
    let mut all = ends(g);
    match g {
        G::Bgp { patterns } => {
            all.extend(known.iter().cloned());
            for t in patterns {
                if let NamedNodePattern::NamedNode(p) = &mut t.predicate
                    && name(&t.subject).is_some_and(|s| all.contains(&s))
                    && (p.as_str() == TYPE || is_header(p.as_str()))
                {
                    *p = NamedNode::new_unchecked(format!("{WIDE}{}", p.as_str()));
                }
            }
        }
        // `known` is joined with the groups or the rows, not with what they are made of
        G::Project { inner, variables }
        | G::Group {
            inner, variables, ..
        } => pattern(inner, &only(known, variables)),
        G::Slice { inner, .. } => pattern(inner, &Ends::new()),
        // these have only what is in the files
        G::Path { .. } | G::Values { .. } | G::Graph { .. } | G::Service { .. } => {}
        G::Filter { expr, inner } => {
            all.extend(known.iter().cloned());
            pattern(inner, &all);
            expression(expr, &all);
        }
        G::Extend {
            inner,
            expression: e,
            ..
        } => {
            all.extend(known.iter().cloned());
            pattern(inner, &all);
            expression(e, &all);
        }
        G::LeftJoin {
            left,
            right,
            expression: e,
        } => {
            all.extend(known.iter().cloned());
            pattern(left, &all);
            pattern(right, &all);
            if let Some(e) = e {
                all.extend(ends(right));
                expression(e, &all);
            }
        }
        g => {
            all.extend(known.iter().cloned());
            for g in inside_mut(g) {
                pattern(g, &all);
            }
        }
    }
}
fn expression(e: &mut Expression, known: &Ends) {
    let (patterns, expressions) = within_mut(e);
    patterns.into_iter().for_each(|g| pattern(g, known));
    expressions.into_iter().for_each(|e| expression(e, known));
}
/// Whether a property is one of headers.
pub(crate) fn is_header(iri: &str) -> bool {
    [MD, DCAT, DCT].iter().any(|n| iri.starts_with(n))
}
