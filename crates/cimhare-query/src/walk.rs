// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Going through the parts of a query.

use hashbrown::HashMap;
use oxrdf::Variable;
use spargebra::algebra::{AggregateExpression, Expression, GraphPattern, OrderExpression};

/// The patterns directly inside another one, and the expressions.
pub(crate) fn inside(g: &GraphPattern) -> (Vec<&GraphPattern>, Vec<&Expression>) {
    use GraphPattern as G;
    match g {
        G::Bgp { .. } | G::Path { .. } | G::Values { .. } => (vec![], vec![]),
        G::Join { left, right } | G::Union { left, right } | G::Minus { left, right } => {
            (vec![left, right], vec![])
        }
        G::LeftJoin {
            left,
            right,
            expression,
        } => (vec![left, right], expression.iter().collect()),
        G::Filter { expr, inner } => (vec![inner], vec![expr]),
        G::Extend {
            inner, expression, ..
        } => (vec![inner], vec![expression]),
        G::OrderBy { inner, expression } => {
            let all = expression.iter().map(|e| match e {
                OrderExpression::Asc(e) | OrderExpression::Desc(e) => e,
            });
            (vec![inner], all.collect())
        }
        G::Group {
            inner, aggregates, ..
        } => {
            let all = aggregates.iter().filter_map(|(_, a)| match a {
                AggregateExpression::FunctionCall { expr, .. } => Some(expr),
                AggregateExpression::CountSolutions { .. } => None,
            });
            (vec![inner], all.collect())
        }
        G::Graph { inner, .. }
        | G::Service { inner, .. }
        | G::Project { inner, .. }
        | G::Distinct { inner }
        | G::Reduced { inner }
        | G::Slice { inner, .. } => (vec![inner], vec![]),
    }
}
/// The same for an expression.
pub(crate) fn within(e: &Expression) -> (Vec<&GraphPattern>, Vec<&Expression>) {
    use Expression as E;
    match e {
        E::NamedNode(_) | E::Literal(_) | E::Variable(_) | E::Bound(_) => (vec![], vec![]),
        E::Or(a, b)
        | E::And(a, b)
        | E::Equal(a, b)
        | E::SameTerm(a, b)
        | E::Greater(a, b)
        | E::GreaterOrEqual(a, b)
        | E::Less(a, b)
        | E::LessOrEqual(a, b)
        | E::Add(a, b)
        | E::Subtract(a, b)
        | E::Multiply(a, b)
        | E::Divide(a, b) => (vec![], vec![a, b]),
        E::UnaryPlus(a) | E::UnaryMinus(a) | E::Not(a) => (vec![], vec![a]),
        E::In(a, all) => (vec![], std::iter::once(&**a).chain(all).collect()),
        E::Exists(g) => (vec![g], vec![]),
        E::If(a, b, c) => (vec![], vec![a, b, c]),
        E::Coalesce(all) | E::FunctionCall(_, all) => (vec![], all.iter().collect()),
    }
}

/// The same, to change them.
pub(crate) fn within_mut(e: &mut Expression) -> (Vec<&mut GraphPattern>, Vec<&mut Expression>) {
    use Expression as E;
    match e {
        E::NamedNode(_) | E::Literal(_) | E::Variable(_) | E::Bound(_) => (vec![], vec![]),
        E::Or(a, b)
        | E::And(a, b)
        | E::Equal(a, b)
        | E::SameTerm(a, b)
        | E::Greater(a, b)
        | E::GreaterOrEqual(a, b)
        | E::Less(a, b)
        | E::LessOrEqual(a, b)
        | E::Add(a, b)
        | E::Subtract(a, b)
        | E::Multiply(a, b)
        | E::Divide(a, b) => (vec![], vec![a, b]),
        E::UnaryPlus(a) | E::UnaryMinus(a) | E::Not(a) => (vec![], vec![a]),
        E::In(a, all) => (vec![], std::iter::once(&mut **a).chain(all).collect()),
        E::Exists(g) => (vec![g], vec![]),
        E::If(a, b, c) => (vec![], vec![a, b, c]),
        E::Coalesce(all) | E::FunctionCall(_, all) => (vec![], all.iter_mut().collect()),
    }
}

/// The same, to change them.
pub(crate) fn inside_mut(g: &mut GraphPattern) -> Vec<&mut GraphPattern> {
    use GraphPattern as G;
    match g {
        G::Bgp { .. } | G::Path { .. } | G::Values { .. } => vec![],
        G::Join { left, right }
        | G::Union { left, right }
        | G::Minus { left, right }
        | G::LeftJoin { left, right, .. } => vec![left, right],
        G::Filter { inner, .. }
        | G::Extend { inner, .. }
        | G::OrderBy { inner, .. }
        | G::Group { inner, .. }
        | G::Graph { inner, .. }
        | G::Service { inner, .. }
        | G::Project { inner, .. }
        | G::Distinct { inner }
        | G::Reduced { inner }
        | G::Slice { inner, .. } => vec![inner],
    }
}

/// Lets `HAVING` use the names that `SELECT` gives, as in `SELECT (COUNT(?x) AS ?n) … HAVING (?n > 1)`. In the standard
/// they have no value yet there, so that nothing would be found; but others allow it, and ENTSO-E's shapes use it.
/// Does not look into `EXISTS`.
pub(crate) fn names_of_groups(g: &mut GraphPattern) {
    // the names are only needed if there is a HAVING at the end
    let mut end = &*g;
    while let GraphPattern::Extend { inner, .. } = end {
        end = inner;
    }
    let having = matches!(end, GraphPattern::Filter { inner, .. }
        if matches!(**inner, GraphPattern::Group { .. }));
    let mut names: Vec<(Variable, Expression)> = vec![];
    let mut at = g;
    while let GraphPattern::Extend {
        inner,
        variable,
        expression,
    } = at
    {
        if having {
            names.push((variable.clone(), expression.clone()));
        }
        at = inner;
    }
    if having
        && let GraphPattern::Filter { expr, inner } = at
        && let GraphPattern::Group { variables, .. } = &**inner
    {
        names.retain(|n| !variables.contains(&n.0));
        // a name can use those before it
        let mut known = HashMap::new();
        let mut left = MOST;
        for (v, mut e) in names.into_iter().rev() {
            replace(&mut e, &known, &mut left);
            let size = size(&e);
            known.insert(v, (e, size));
        }
        replace(expr, &known, &mut left);
    }
    inside_mut(at).into_iter().for_each(names_of_groups);
}
/// Parts that this can add. Names that use others twice, which use others twice, would soon be too long.
const MOST: usize = 10_000;
fn replace(e: &mut Expression, names: &HashMap<Variable, (Expression, usize)>, left: &mut usize) {
    if let Expression::Variable(v) = e {
        if let Some((with, size)) = names.get(v)
            && let Some(rest) = left.checked_sub(*size)
        {
            *left = rest;
            *e = with.clone();
        }
        return;
    }
    let (_, expressions) = within_mut(e);
    for e in expressions {
        replace(e, names, left);
    }
}
fn size(e: &Expression) -> usize {
    let (_, expressions) = within(e);
    1 + expressions.into_iter().map(size).sum::<usize>()
}
