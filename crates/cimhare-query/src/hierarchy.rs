// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! `rdfs:subClassOf` of the profiles, which no file says: only a query that names it finds it, as in
//! `?x a/rdfs:subClassOf* cim:Switch`, and not `?s ?p ?o`.
//!
//! In a query, the name becomes [`HIERARCHY`], so that the view can tell it from a variable that happens to have this
//! value. Then the result does not depend on the order in which the query is evaluated.

use crate::term::SUB_CLASS_OF;
use crate::walk::{expressions_mut, inside_mut, within_mut};
use oxrdf::{NamedNode, Variable};
use spargebra::algebra::{Expression, GraphPattern, PropertyPathExpression};
use spargebra::term::NamedNodePattern;

/// What `rdfs:subClassOf` is called where a query names it.
pub(crate) const HIERARCHY: &str = "http://cimhare.invalid/subClassOf";

/// Changes the name. Returns whether a path uses it: without steps it only finds what the graph has, so that the classes
/// have to be there also when the evaluator asks for anything.
pub(crate) fn name(g: &mut GraphPattern) -> bool {
    let mut found = Found::default();
    change(g, &mut |g| found.rename(g));
    if found.path && found.any {
        change(g, &mut hide);
    }
    found.path
}

#[derive(Default)]
struct Found {
    path: bool,
    /// Whether a part of the query is about any property.
    any: bool,
}
impl Found {
    fn rename(&mut self, g: &mut GraphPattern) {
        match g {
            GraphPattern::Bgp { patterns } => {
                for t in patterns {
                    match &mut t.predicate {
                        NamedNodePattern::NamedNode(p) if *p == SUB_CLASS_OF => *p = hierarchy(),
                        NamedNodePattern::NamedNode(_) => {}
                        NamedNodePattern::Variable(_) => self.any = true,
                    }
                }
            }
            GraphPattern::Path { path, .. } => self.path(path),
            _ => {}
        }
    }
    fn path(&mut self, p: &mut PropertyPathExpression) {
        use PropertyPathExpression as P;
        match p {
            P::NamedNode(n) if *n == SUB_CLASS_OF => {
                *n = hierarchy();
                self.path = true;
            }
            P::NamedNode(_) => {}
            P::NegatedPropertySet(_) => self.any = true,
            P::Reverse(p) | P::ZeroOrMore(p) | P::OneOrMore(p) | P::ZeroOrOne(p) => self.path(p),
            P::Sequence(a, b) | P::Alternative(a, b) => {
                self.path(a);
                self.path(b);
            }
        }
    }
}
fn hierarchy() -> NamedNode {
    NamedNode::new_unchecked(HIERARCHY)
}

/// Leaves the classes out where the query is about any property.
fn hide(g: &mut GraphPattern) {
    match g {
        GraphPattern::Bgp { patterns } => {
            let names = patterns.iter().filter_map(|t| match &t.predicate {
                NamedNodePattern::Variable(v) => Some(v.clone()),
                NamedNodePattern::NamedNode(_) => None,
            });
            let is_other = |v: Variable| {
                let same = Expression::SameTerm(Box::new(v.into()), Box::new(hierarchy().into()));
                Expression::Not(Box::new(same))
            };
            let both = |a, b| Expression::And(Box::new(a), Box::new(b));
            if let Some(expr) = names.map(is_other).reduce(both) {
                *g = GraphPattern::Filter {
                    expr,
                    inner: Box::new(std::mem::take(g)),
                };
            }
        }
        GraphPattern::Path { path, .. } => hide_in(path),
        _ => {}
    }
}
fn hide_in(p: &mut PropertyPathExpression) {
    use PropertyPathExpression as P;
    match p {
        P::NamedNode(_) => {}
        P::NegatedPropertySet(all) => all.push(hierarchy()),
        P::Reverse(p) | P::ZeroOrMore(p) | P::OneOrMore(p) | P::ZeroOrOne(p) => hide_in(p),
        P::Sequence(a, b) | P::Alternative(a, b) => {
            hide_in(a);
            hide_in(b);
        }
    }
}

/// Calls `f` for all patterns, those inside others first.
fn change(g: &mut GraphPattern, f: &mut dyn FnMut(&mut GraphPattern)) {
    let mut open = expressions_mut(g);
    while let Some(e) = open.pop() {
        let (patterns, expressions) = within_mut(e);
        patterns.into_iter().for_each(|g| change(g, f));
        open.extend(expressions);
    }
    inside_mut(g).into_iter().for_each(|g| change(g, f));
    f(g);
}
