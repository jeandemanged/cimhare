// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Writes a query in a way that the evaluator is fast with, and that means the same.
//!
//! The optimizer joins by the variables that all solutions of both sides have. The result of `MIN`, or a variable of
//! `OPTIONAL`, may have no value, so it compares each solution of one side with each of the other. Here such a join
//! becomes a look-up for each solution of one side.

use crate::walk::{binds, inside_mut, is, is_name};
use oxrdf::Variable;
use spargebra::algebra::GraphPattern;
use spargebra::term::{NamedNodePattern, TermPattern, TriplePattern};
use std::collections::BTreeSet;

/// `empty`: whether a named graph can have no triples.
pub(crate) fn improve(g: &mut GraphPattern, empty: bool) {
    if !empty && let Some(names) = names_of_graphs(g) {
        *g = names;
        return;
    }
    if matches!(g, GraphPattern::Join { .. }) {
        let mut parts = vec![];
        flatten(std::mem::take(g), &mut parts);
        // not into the joins again, which are done here
        parts.iter_mut().for_each(|g| improve(g, empty));
        *g = join(parts);
        return;
    }
    inside_mut(g).into_iter().for_each(|g| improve(g, empty));
    if let GraphPattern::LeftJoin { left, right, .. } = g
        && is_look_up(right)
        && are_only_maybe_joined(&Names::of(left), &Names::of(right))
        && let GraphPattern::LeftJoin {
            left,
            right,
            expression,
        } = std::mem::take(g)
    {
        // the evaluator knows this form
        let right = GraphPattern::LeftJoin {
            left: Box::new(GraphPattern::Bgp { patterns: vec![] }),
            right,
            expression,
        };
        *g = GraphPattern::Lateral {
            left,
            right: Box::new(right),
        };
    }
}

/// The variables that a pattern can give a value, and those that all its solutions have one for.
struct Names {
    all: BTreeSet<String>,
    bound: BTreeSet<String>,
}
impl Names {
    fn of(g: &GraphPattern) -> Names {
        let (mut all, mut bound) = (BTreeSet::new(), BTreeSet::new());
        g.on_in_scope_variable(|v| {
            if all.insert(v.as_str().to_owned()) && binds(g, v) {
                bound.insert(v.as_str().to_owned());
            }
        });
        Names { all, bound }
    }
    fn add(&mut self, other: Names) {
        self.all.extend(other.all);
        self.bound.extend(other.bound);
    }
}
/// Whether they share variables, but none that both always have. `b` always has all of its own.
fn are_only_maybe_joined(a: &Names, b: &Names) -> bool {
    a.bound.is_disjoint(&b.bound) && !a.all.is_disjoint(&b.bound)
}
/// Whether this only looks for triples: with some variables known, it gives the solutions that fit these.
fn is_look_up(g: &GraphPattern) -> bool {
    match g {
        GraphPattern::Bgp { .. } | GraphPattern::Path { .. } => true,
        GraphPattern::Graph { inner, .. } => is_look_up(inner),
        _ => false,
    }
}

fn flatten(g: GraphPattern, out: &mut Vec<GraphPattern>) {
    match g {
        GraphPattern::Join { left, right } => {
            flatten(*left, out);
            flatten(*right, out);
        }
        // a blank node means the same one in all of a group
        GraphPattern::Bgp { patterns } if !patterns.iter().any(has_blank) => {
            out.extend(
                patterns
                    .into_iter()
                    .map(|t| GraphPattern::Bgp { patterns: vec![t] }),
            );
        }
        g => out.push(g),
    }
}
fn has_blank(t: &TriplePattern) -> bool {
    [&t.subject, &t.object]
        .iter()
        .any(|t| matches!(t, TermPattern::BlankNode(_)))
}
fn joined(parts: Vec<GraphPattern>) -> GraphPattern {
    let (mut triples, mut others) = (vec![], vec![]);
    for p in parts {
        match p {
            GraphPattern::Bgp { patterns } => triples.extend(patterns),
            p => others.push(p),
        }
    }
    if !triples.is_empty() || others.is_empty() {
        others.push(GraphPattern::Bgp { patterns: triples });
    }
    let mut others = others.into_iter();
    let first = others.next().unwrap_or_default();
    others.fold(first, |a, b| GraphPattern::Join {
        left: Box::new(a),
        right: Box::new(b),
    })
}

/// Parts of a join that variables connect which all of them have.
struct Group {
    parts: Vec<GraphPattern>,
    names: Names,
    is_look_up: bool,
}
fn join(parts: Vec<GraphPattern>) -> GraphPattern {
    let mut groups: Vec<Group> = vec![];
    // in the usual case, all have what they share
    if parts.iter().all(is_look_up) {
        return joined(parts);
    }
    for p in parts {
        let mut group = Group {
            names: Names::of(&p),
            is_look_up: is_look_up(&p),
            parts: vec![p],
        };
        let mut n = 0;
        while n < groups.len() {
            if groups[n].names.bound.is_disjoint(&group.names.bound) {
                n += 1;
                continue;
            }
            let mut other = groups.remove(n);
            other.parts.append(&mut group.parts);
            other.names.add(group.names);
            other.is_look_up &= group.is_look_up;
            group = other;
        }
        groups.push(group);
    }
    'next: loop {
        for a in 0..groups.len() {
            for b in 0..groups.len() {
                if a != b
                    && groups[b].is_look_up
                    && are_only_maybe_joined(&groups[a].names, &groups[b].names)
                {
                    let right = groups.remove(b);
                    let left = &mut groups[a - usize::from(b < a)];
                    left.parts = vec![GraphPattern::Lateral {
                        left: Box::new(joined(std::mem::take(&mut left.parts))),
                        right: Box::new(joined(right.parts)),
                    }];
                    left.names.add(right.names);
                    left.is_look_up = false;
                    continue 'next;
                }
            }
        }
        break;
    }
    joined(groups.into_iter().flat_map(|g| g.parts).collect())
}

/// `SELECT DISTINCT ?g { GRAPH ?g { ?s ?p ?o } }` reads all to give a few names, and `GRAPH ?g {}` gives them at once, if
/// each graph has a triple.
fn names_of_graphs(g: &GraphPattern) -> Option<GraphPattern> {
    let GraphPattern::Distinct { inner } = g else {
        return None;
    };
    let GraphPattern::Project { inner, variables } = &**inner else {
        return None;
    };
    let GraphPattern::Graph { name, inner } = &**inner else {
        return None;
    };
    let (NamedNodePattern::Variable(name), GraphPattern::Bgp { patterns }) = (name, &**inner)
    else {
        return None;
    };
    let ([t], [only]) = (&patterns[..], &variables[..]) else {
        return None;
    };
    let free = |t: &TermPattern, others: &[&TermPattern]| match t {
        TermPattern::Variable(v) => v != name && others.iter().all(|o| !is(o, v)),
        _ => false,
    };
    let any = |p: &Variable| p != name && !is(&t.subject, p) && !is(&t.object, p);
    let NamedNodePattern::Variable(p) = &t.predicate else {
        return None;
    };
    let is_all = only == name
        && !is_name(&t.predicate, name)
        && any(p)
        && free(&t.subject, &[&t.object])
        && free(&t.object, &[]);
    is_all.then(|| GraphPattern::Project {
        inner: Box::new(GraphPattern::Graph {
            name: name.clone().into(),
            inner: Box::new(GraphPattern::Bgp { patterns: vec![] }),
        }),
        variables: variables.clone(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::improve;
    use spargebra::{Query, SparqlParser};

    fn plan(q: &str) -> String {
        let Query::Select { mut pattern, .. } = SparqlParser::new()
            .with_prefix("", "http://x#")
            .unwrap()
            .parse_query(q)
            .unwrap()
        else {
            panic!()
        };
        improve(&mut pattern, false);
        format!("{pattern:?}")
    }

    #[test]
    fn look_ups() {
        let count = |q: &str| plan(q).matches("Lateral {").count();
        let min = "{ SELECT ?s (MIN(?x) AS ?r) { ?s :a ?x } GROUP BY ?s }";
        // the result of an aggregate, alone, with other triples, and in a graph
        assert_eq!(count(&format!("SELECT * {{ {min} ?r :n ?n }}")), 1);
        assert_eq!(
            count(&format!("SELECT * {{ ?r :n ?n . ?s :b ?y {min} }}")),
            1
        );
        assert_eq!(
            count(&format!("SELECT * {{ GRAPH ?g {{ {min} ?r :n ?n }} }}")),
            1
        );
        // the second look-up hangs on the first
        assert_eq!(
            count(&format!("SELECT * {{ {min} ?r :n ?n . ?r :m ?m }}")),
            1
        );
        // after OPTIONAL
        let q = "SELECT * { ?s :a ?x OPTIONAL { ?s :b ?y } OPTIONAL { ?y :n ?n } }";
        assert_eq!(count(q), 1);
        // with a variable that all have, the optimizer does it
        for q in [
            "SELECT * { ?s :a ?x . ?x :n ?n }",
            "SELECT * { ?s :a ?x OPTIONAL { ?s :b ?y } OPTIONAL { ?s :n ?n } }",
            &format!("SELECT * {{ {min} ?s :n ?n }}"),
            // what is not a look-up stays
            &format!("SELECT * {{ {min} {{ ?r :n ?n FILTER(?n > 1) }} }}"),
            "SELECT * { ?s :a ?x OPTIONAL { ?s :b ?y } OPTIONAL { ?y :n ?n FILTER EXISTS { ?n :a ?x } ?n :c ?z OPTIONAL { ?z :a ?w } } }",
        ] {
            assert_eq!(count(q), 0, "{q}");
        }
    }

    #[test]
    fn graphs() {
        let all = "SELECT DISTINCT ?g { GRAPH ?g { ?s ?p ?o } }";
        assert!(plan(all).contains("patterns: []"));
        for q in [
            "SELECT ?g { GRAPH ?g { ?s ?p ?o } }",
            "SELECT DISTINCT ?g ?s { GRAPH ?g { ?s ?p ?o } }",
            "SELECT DISTINCT ?g { GRAPH ?g { ?s ?p ?s } }",
            "SELECT DISTINCT ?g { GRAPH ?g { ?s ?p ?g } }",
            "SELECT DISTINCT ?g { GRAPH ?g { ?s ?s ?o } }",
            "SELECT DISTINCT ?g { GRAPH ?g { ?s :a ?o } }",
            "SELECT DISTINCT ?s { GRAPH ?g { ?s ?p ?o } }",
        ] {
            assert!(!plan(q).contains("patterns: []"), "{q}");
        }
    }
}
