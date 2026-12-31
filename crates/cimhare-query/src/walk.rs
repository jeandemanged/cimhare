// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Going through the parts of a query.

use oxrdf::Variable;
use spargebra::algebra::{AggregateExpression, Expression, GraphPattern, OrderExpression};
use spargebra::term::{NamedNodePattern, TermPattern};

/// The patterns directly inside another one, and the expressions.
pub(crate) fn inside(g: &GraphPattern) -> (Vec<&GraphPattern>, Vec<&Expression>) {
    use GraphPattern as G;
    match g {
        G::Bgp { .. } | G::Path { .. } | G::Values { .. } => (vec![], vec![]),
        G::Join { left, right }
        | G::Lateral { left, right }
        | G::Union { left, right }
        | G::Minus { left, right } => (vec![left, right], vec![]),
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
        | G::Lateral { left, right }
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

/// The expressions directly inside a pattern, to change them.
pub(crate) fn expressions_mut(g: &mut GraphPattern) -> Vec<&mut Expression> {
    use GraphPattern as G;
    match g {
        G::LeftJoin { expression, .. } => expression.iter_mut().collect(),
        G::Filter { expr, .. } => vec![expr],
        G::Extend { expression, .. } => vec![expression],
        G::OrderBy { expression, .. } => {
            let all = expression.iter_mut().map(|e| match e {
                OrderExpression::Asc(e) | OrderExpression::Desc(e) => e,
            });
            all.collect()
        }
        G::Group { aggregates, .. } => {
            let all = aggregates.iter_mut().filter_map(|(_, a)| match a {
                AggregateExpression::FunctionCall { expr, .. } => Some(expr),
                AggregateExpression::CountSolutions { .. } => None,
            });
            all.collect()
        }
        _ => vec![],
    }
}

/// Lets `HAVING` use the names that `SELECT` gives, as in `SELECT (COUNT(?x) AS ?n) … HAVING (?n > 1)`. In the standard
/// they have no value yet there, so that nothing would be found; but others allow it, and ENTSO-E's shapes use it.
pub(crate) fn names_of_groups(g: &mut GraphPattern) {
    let mut names = vec![];
    let mut at = &mut *g;
    while let GraphPattern::Extend {
        inner,
        variable,
        expression,
    } = at
    {
        within_exists(expression);
        names.push(variable.clone());
        at = inner;
    }
    if let GraphPattern::Filter { expr, .. }
    | GraphPattern::LeftJoin {
        expression: Some(expr),
        ..
    } = at
    {
        within_exists(expr);
    }
    inside_mut(at).into_iter().for_each(names_of_groups);
    // then the names come first
    if !names.is_empty()
        && let Some(having) = having(at)
        && let GraphPattern::Filter { expr, .. } = having
        && names.iter().any(|n| mentions(expr, n))
        && let GraphPattern::Filter { expr, inner } = std::mem::take(having)
    {
        *having = *inner;
        *g = GraphPattern::Filter {
            expr,
            inner: Box::new(std::mem::take(g)),
        };
    }
}
/// The filter that is a `HAVING`.
fn having(g: &mut GraphPattern) -> Option<&mut GraphPattern> {
    match g {
        GraphPattern::Filter { inner, .. } if matches!(**inner, GraphPattern::Group { .. }) => {
            Some(g)
        }
        // VALUES after it
        GraphPattern::Join { left, right } if matches!(**right, GraphPattern::Values { .. }) => {
            having(left)
        }
        _ => None,
    }
}
fn within_exists(e: &mut Expression) {
    let mut open = vec![e];
    while let Some(e) = open.pop() {
        let (patterns, expressions) = within_mut(e);
        patterns.into_iter().for_each(names_of_groups);
        open.extend(expressions);
    }
}
pub(crate) fn is(t: &TermPattern, v: &Variable) -> bool {
    matches!(t, TermPattern::Variable(x) if x == v)
}
pub(crate) fn is_name(t: &NamedNodePattern, v: &Variable) -> bool {
    matches!(t, NamedNodePattern::Variable(x) if x == v)
}
/// Whether an expression depends on a variable, also inside `EXISTS`.
pub(crate) fn mentions(e: &Expression, v: &Variable) -> bool {
    if let Expression::Variable(x) | Expression::Bound(x) = e {
        return x == v;
    }
    let (patterns, expressions) = within(e);
    patterns.into_iter().any(|g| uses(g, v)) || expressions.into_iter().any(|e| mentions(e, v))
}
/// Whether a pattern depends on a variable, which is another one inside a subquery that does not select it.
pub(crate) fn uses(g: &GraphPattern, v: &Variable) -> bool {
    match g {
        GraphPattern::Bgp { patterns } => patterns
            .iter()
            .any(|t| is(&t.subject, v) || is_name(&t.predicate, v) || is(&t.object, v)),
        GraphPattern::Path {
            subject, object, ..
        } => is(subject, v) || is(object, v),
        GraphPattern::Values { variables, .. } | GraphPattern::Project { variables, .. } => {
            variables.contains(v)
        }
        GraphPattern::Graph { name, .. } if is_name(name, v) => true,
        g => {
            let (patterns, expressions) = inside(g);
            patterns.into_iter().any(|g| uses(g, v))
                || expressions.into_iter().any(|e| mentions(e, v))
        }
    }
}
/// Whether all solutions of a pattern have a value for a variable.
pub(crate) fn binds(g: &GraphPattern, v: &Variable) -> bool {
    use GraphPattern as G;
    match g {
        G::Bgp { .. } | G::Path { .. } => uses(g, v),
        G::Join { left, right } | G::Lateral { left, right } => binds(left, v) || binds(right, v),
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
        // UNDEF is no value
        G::Values {
            variables,
            bindings,
        } => {
            let at = variables.iter().position(|x| x == v);
            at.is_some_and(|n| bindings.iter().all(|row| row[n].is_some()))
        }
        G::Service { .. } => false,
    }
}
