// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Writes a query in a way that the evaluator is fast with, and that means the same.
//!
//! The optimizer joins by the variables that all solutions of both sides have. The result of `MIN`, or a variable of
//! `OPTIONAL`, may have no value, so it compares each solution of one side with each of the other. Here such a join
//! becomes a look-up for each solution of one side.
//!
//! An `OPTIONAL` with several patterns is looked up in the same way, so its work depends on the solutions before it and
//! not on the size of the dataset.
//!
//! What follows an `OPTIONAL` in its group is joined with the result of it, so all of that is made first, with values that
//! are dropped later. Here it comes before the `OPTIONAL` where this gives the same solutions.

use crate::walk::{binds, inside_mut, is, is_name, mentions};
use oxrdf::Variable;
use spargebra::algebra::{Expression, GraphPattern};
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
        before_optional(&mut parts);
        // not into the joins again, which are done here
        parts.iter_mut().for_each(|g| improve(g, empty));
        *g = join(parts);
        return;
    }
    inside_mut(g).into_iter().for_each(|g| improve(g, empty));
    if let GraphPattern::LeftJoin { left, right, .. } = g
        && is_look_up(right)
        && is_better_looked_up(left, right)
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
/// Whether the evaluator would read all that the `OPTIONAL` can have, although it could look up what it needs.
fn is_better_looked_up(left: &GraphPattern, right: &GraphPattern) -> bool {
    let (a, b) = (Names::of(left), Names::of(right));
    // its estimate for several patterns is too high, above all with a class
    are_only_maybe_joined(&a, &b) || is_long(right) && !a.all.is_disjoint(&b.bound)
}
/// Whether there is more than one pattern.
fn is_long(g: &GraphPattern) -> bool {
    match g {
        GraphPattern::Bgp { patterns } => patterns.len() > 1,
        GraphPattern::Graph { inner, .. } => is_long(inner),
        _ => false,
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
/// Moves parts of a join into the left side of an `OPTIONAL` among them: `{ A OPTIONAL { B } C }` becomes
/// `{ A C OPTIONAL { B } }`. That is the same if `A` always has a value for each variable of `C` that the `OPTIONAL`
/// uses: otherwise `B` can give one that does not fit `C`, and the solution is lost instead of having no `B`.
///
/// Only one level: the left side is a join then, whose own `OPTIONAL` are next.
fn before_optional(parts: &mut Vec<GraphPattern>) {
    let is_optional = |g: &GraphPattern| matches!(g, GraphPattern::LeftJoin { .. });
    if !parts.iter().any(is_optional) {
        return;
    }
    // those that have what can be moved into them come last
    let mut done: Vec<(Names, GraphPattern)> = vec![];
    let all = std::mem::take(parts).into_iter();
    let mut rest: Vec<_> = all.map(|g| (Names::of(&g), g)).collect();
    while let Some(n) = rest.iter().position(|(_, g)| is_optional(g)) {
        let (names, mut optional) = rest.remove(n);
        let GraphPattern::LeftJoin {
            left,
            right,
            expression,
        } = &mut optional
        else {
            break;
        };
        let mut inside = Names::of(left);
        let given = Names::of(right).all;
        let is_used = |v: &String| {
            let is_in = |e: &Expression| mentions(e, &Variable::new_unchecked(v));
            given.contains(v) || expression.as_ref().is_some_and(is_in)
        };
        let mut can_move = |n: &Names| {
            // all combinations are better made late
            let is_connected = !n.all.is_disjoint(&inside.all);
            let can = is_connected && !n.all.difference(&inside.bound).any(is_used);
            if can {
                inside.all.extend(n.all.iter().cloned());
                inside.bound.extend(n.bound.iter().cloned());
            }
            can
        };
        let mut moved = vec![];
        // one that is moved can connect others
        loop {
            let count = moved.len();
            moved.extend(rest.extract_if(.., |(n, _)| can_move(n)));
            moved.extend(done.extract_if(.., |(n, _)| can_move(n)));
            if moved.len() == count {
                break;
            }
        }
        if moved.is_empty() {
            done.push((names, optional));
            continue;
        }
        for (_, g) in moved {
            **left = GraphPattern::Join {
                left: Box::new(std::mem::take(&mut **left)),
                right: Box::new(g),
            };
        }
        done.push((Names::of(&optional), optional));
    }
    parts.extend(rest.into_iter().chain(done).map(|(_, g)| g));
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
    use spargebra::algebra::GraphPattern;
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
    fn optional_last() {
        let same = |a: &str, b: &str| {
            let plan = |q: &str| plan(&format!("SELECT * {{ {q} }}"));
            assert_eq!(plan(a), plan(b), "{a}");
        };
        let stays = |q: &str| {
            let mut parts = vec![];
            let Query::Select { pattern, .. } = SparqlParser::new()
                .with_prefix("", "http://x#")
                .unwrap()
                .parse_query(&format!("SELECT * {{ {q} }}"))
                .unwrap()
            else {
                panic!()
            };
            let GraphPattern::Project { inner, .. } = pattern else {
                panic!()
            };
            super::flatten(*inner, &mut parts);
            let sorted = |parts: &[GraphPattern]| {
                let mut all: Vec<_> = parts.iter().map(|g| format!("{g:?}")).collect();
                all.sort();
                all
            };
            let before = sorted(&parts);
            super::before_optional(&mut parts);
            assert_eq!(sorted(&parts), before, "{q}");
        };
        same(
            "?s a ?c OPTIONAL { ?s :b ?y } VALUES ?c { :C }",
            "?s a ?c VALUES ?c { :C } OPTIONAL { ?s :b ?y }",
        );
        same(
            "?s :a ?x OPTIONAL { ?s :b ?y } OPTIONAL { ?s :c ?z } ?t :s ?s OPTIONAL { ?t :n ?n }",
            "?s :a ?x . ?t :s ?s OPTIONAL { ?s :b ?y } OPTIONAL { ?s :c ?z } OPTIONAL { ?t :n ?n }",
        );
        // what follows uses the value of the OPTIONAL
        stays("?s :a ?x OPTIONAL { ?s :b ?y } ?y :n ?n");
        stays("?s :a ?x OPTIONAL { ?s :b ?y } ?s :n ?y");
        stays("?s :a ?x OPTIONAL { ?s :b ?y } OPTIONAL { ?s :c ?z } ?s :d ?z");
        // or the other way round
        stays("?s :a ?x OPTIONAL { ?s :b ?y FILTER(?n > 1) } ?s :n ?n");
        stays("?s :a ?x OPTIONAL { ?s :b ?y FILTER EXISTS { ?y :n ?n } } ?s :n ?n");
        // ?x has not always a value
        stays("VALUES (?s ?x) { (:a UNDEF) (:b 1) } OPTIONAL { ?s :b ?x } ?s :n ?x");
        // nothing in common
        stays("?s :a ?x OPTIONAL { ?s :b ?y } ?t :n ?n");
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
/// What `improve` changes must give the same solutions.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod same_solutions {
    use crate::view::View;
    use crate::{Answer, Graphs, QueryOptions, Values, evaluate, limit, parse};
    use cimhare_io::{Input, ReadOptions, read};
    use cimhare_meta::{Registry, Source};
    use cimhare_store::Dataset;
    use spareval::QueryEvaluator;
    use spargebra::Query;

    const DATA: &str = r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
        <md:FullModel rdf:about="urn:uuid:a"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>
        <c:Line rdf:ID="_1"><c:Thing.name>a</c:Thing.name><c:Line.r>1</c:Line.r></c:Line>
        <c:Line rdf:ID="_2"><c:Thing.name>b</c:Thing.name></c:Line>
        <c:Line rdf:ID="_3"><c:Line.r>2</c:Line.r></c:Line>
        <c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_1"/><c:Thing.name>a</c:Thing.name></c:Pin>
        <c:Pin rdf:ID="_q"><c:Pin.Line rdf:resource="#_1"/></c:Pin>
        <c:Pin rdf:ID="_r"><c:Pin.Line rdf:resource="#_2"/><c:Thing.name>c</c:Thing.name></c:Pin></rdf:RDF>"##;

    /// The same numbers each time.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, n: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (self.0 >> 33) as usize % n
        }
        fn one<'a>(&mut self, all: &[&'a str]) -> &'a str {
            all[self.roll(all.len())]
        }
        fn triple(&mut self) -> String {
            let (thing, value) = (["?a", "?b", "?c"], ["?x", "?y", "?b"]);
            let s = self.one(&thing);
            match self.roll(4) {
                0 => format!("{s} a {} . ", self.one(&["ex:Line", "ex:Pin", "?k"])),
                1 => format!("{s} ex:Thing.name {} . ", self.one(&value)),
                2 => format!("{s} ex:Line.r {} . ", self.one(&value)),
                _ => format!("{s} ex:Pin.Line {} . ", self.one(&thing)),
            }
        }
        fn group(&mut self, depth: usize) -> String {
            let mut out = self.triple();
            for _ in 0..1 + self.roll(4) {
                out += &match self.roll(9) {
                    0..3 => self.triple(),
                    3..7 if depth > 0 => format!("OPTIONAL {{ {} }} ", self.group(depth - 1)),
                    7 if depth > 0 => format!(
                        "{{ SELECT ?a (MIN(?m) AS ?x) {{ ?a {} ?m }} GROUP BY ?a }} ",
                        self.one(&["ex:Thing.name", "ex:Line.r"])
                    ),
                    _ => self
                        .one(&[
                            "VALUES ?k { ex:Pin ex:Line } ",
                            "VALUES (?a ?x) { (<#_1> UNDEF) (UNDEF 'a') } ",
                            "VALUES ?x { 'a' 'b' } ",
                            "FILTER(?x = ?y) ",
                            "FILTER(!BOUND(?b)) ",
                            "FILTER EXISTS { ?c ex:Pin.Line ?a } ",
                        ])
                        .to_owned(),
                };
            }
            out
        }
    }
    fn dataset() -> Dataset {
        let mut r = Registry::new();
        let data = include_str!("../../../tests/data/rdfs/new-eq.rdf").into();
        let name = "eq".into();
        r.load("test", &[Source::Bytes { name, data }]).unwrap();
        let input = Input::Bytes {
            name: "a".into(),
            data: DATA.into(),
        };
        read(&r, &[input], &ReadOptions::default()).unwrap().dataset
    }

    #[test]
    fn of_any_query() {
        let ds = dataset();
        let mut dice = Dice(7);
        let (mut changed, mut found) = (0, 0);
        let rounds = std::env::var("ROUNDS").map_or(400, |n| n.parse().unwrap());
        for _ in 0..rounds {
            let text = format!("SELECT * {{ {} }}", dice.group(2));
            let query = parse(&ds, &text).unwrap().query;
            let rows = |improve: bool| {
                let mut query = query.clone();
                let Query::Select { pattern, .. } = &mut query else {
                    panic!()
                };
                if improve {
                    super::improve(pattern, false);
                }
                let is_changed = format!("{pattern:?}");
                let view = View::new(&ds, None, Values::Typed, Graphs::Models);
                let limit = QueryOptions::default().timeout;
                let answer = limit::within(limit, |token| {
                    // that of the evaluator is wrong for some OPTIONAL in OPTIONAL
                    let plain = QueryEvaluator::new().without_optimizations();
                    evaluate(plain, &query, &view, token)
                });
                let Answer::Rows(rows) = answer.unwrap() else {
                    panic!()
                };
                // the order of `SELECT *` can change
                let mut names: Vec<_> = rows.names.iter().enumerate().collect();
                names.sort_by_key(|n| n.1);
                let row = |r: &[_]| {
                    format!(
                        "{:?}",
                        names.iter().map(|n| (n.1, &r[n.0])).collect::<Vec<_>>()
                    )
                };
                let mut all: Vec<_> = rows.iter().map(row).collect();
                all.sort();
                (all, is_changed)
            };
            let (a, b) = (rows(false), rows(true));
            changed += usize::from(a.1 != b.1);
            found += usize::from(!a.0.is_empty());
            assert_eq!(a.0, b.0, "{text}");
        }
        assert!(
            changed > rounds / 4 && found > rounds / 4,
            "{changed} {found}"
        );
    }
}
