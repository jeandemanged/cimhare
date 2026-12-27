// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What a query says before it runs: refuses what the evaluator would get wrong or not do, warns of what is
//! valid but surprising, and gives IRIs the spelling of the view.

use crate::term::{RDF, SUB_CLASS_OF, TYPE, XSD, xsd};
use crate::view::View;
use crate::{QueryError, Values};
use cimhare_meta::{Datatype, Primitive, ProfileSet, PropertyId};
use oxrdf::{Literal, NamedNode, Variable};
use spargebra::algebra::{
    AggregateExpression, Expression, Function, GraphPattern, OrderExpression,
    PropertyPathExpression,
};
use spargebra::term::{GroundTerm, NamedNodePattern, TermPattern};
use std::collections::{BTreeMap, BTreeSet};

/// The casts of SPARQL 1.1.
const CASTS: [&str; 7] = [
    "string", "boolean", "double", "float", "decimal", "integer", "dateTime",
];

pub(crate) struct Check<'v, 'd> {
    view: &'v View<'d>,
    set: &'v ProfileSet,
    typed: bool,
    /// Properties whose value a variable is.
    variables: BTreeMap<String, BTreeSet<PropertyId>>,
    /// Variables that are used as text.
    compared: Vec<(String, Use)>,
    warnings: Vec<String>,
}

/// How a query uses a variable as text.
enum Use {
    /// Compared with this.
    Equal(String),
    /// Argument of this function.
    Function(String),
}

fn is_number_or_boolean(p: Primitive) -> bool {
    use Primitive as P;
    matches!(p, P::Float | P::Decimal | P::Integer | P::Boolean)
}
/// Whether values of this type are `xsd:string`.
fn is_string(p: Primitive) -> bool {
    p != Primitive::LangString && xsd(p) == "string"
}

fn unsupported<T>(what: impl Into<String>) -> Result<T, QueryError> {
    Err(QueryError::Unsupported(what.into()))
}
fn local(iri: &str) -> &str {
    iri.rsplit(['#', '/']).next().unwrap_or(iri)
}
fn article(word: &str) -> &str {
    match word.starts_with(['a', 'i']) {
        true => "an",
        false => "a",
    }
}

impl<'v, 'd> Check<'v, 'd> {
    /// Checks a query and changes its IRIs. Returns the warnings.
    pub fn run(
        view: &'v View<'d>,
        set: &'v ProfileSet,
        values: Values,
        pattern: &mut GraphPattern,
    ) -> Result<Vec<String>, QueryError> {
        let mut c = Check {
            view,
            set,
            typed: values == Values::Typed,
            variables: BTreeMap::new(),
            compared: vec![],
            warnings: vec![],
        };
        c.pattern(pattern)?;
        for (v, how) in std::mem::take(&mut c.compared) {
            c.used_as_text(&v, &how);
        }
        let mut seen = BTreeSet::new();
        c.warnings.retain(|w| seen.insert(w.clone()));
        Ok(c.warnings)
    }

    fn primitive(&self, p: PropertyId) -> Option<Primitive> {
        let PropertyId::Attribute(a) = p else {
            return None;
        };
        match self.set.attribute(a).datatype() {
            Datatype::Primitive(p) => Some(p),
            _ => None,
        }
    }
    fn name(&self, p: PropertyId) -> &str {
        match p {
            PropertyId::Attribute(a) => self.set.attribute(a).local_name(),
            PropertyId::End(e) => self.set.end(e).local_name(),
        }
    }
    /// A value that is not text is never equal to text, and no argument for text functions.
    fn used_as_text(&mut self, variable: &str, how: &Use) {
        let Some(all) = self.variables.get(variable) else {
            return;
        };
        let kind = |p: &PropertyId| {
            let kind = self.primitive(*p);
            kind.filter(|k| *k != Primitive::LangString && !is_string(*k))
        };
        // a variable that can also be text is left alone
        let (Some(first), true) = (all.first(), all.iter().all(|p| kind(p).is_some())) else {
            return;
        };
        let Some(k) = kind(first) else { return };
        let (name, number, k) = (self.name(*first), is_number_or_boolean(k), xsd(k));
        let article = article(k);
        self.warnings.push(match how {
            Use::Equal(text) => {
                let value = match number {
                    true => format!("{}, or ", text.trim()),
                    false => String::new(),
                };
                format!(
                    "{name} is {article} {k}, so ?{variable} is never equal to the text \"{text}\": \
                     write {value}STR(?{variable}) = \"{text}\""
                )
            }
            Use::Function(f) => format!(
                "{name} is {article} {k}, so {f}(?{variable}) is an error for each value, not text: \
                 write {f}(STR(?{variable}))"
            ),
        });
    }

    fn iri(&self, n: &mut NamedNode) {
        if let Some(c) = self.view.canonical_iri(n.as_str()) {
            *n = c;
        }
    }
    fn term(&self, t: &mut TermPattern) {
        if let TermPattern::NamedNode(n) = t {
            self.iri(n);
        }
    }
    fn known_property(&mut self, iri: &str) {
        if self.view.knows_property(iri) {
            return;
        }
        let name = local(iri);
        let same = self.set.attributes().map(|a| a.iri());
        let mut same = same.chain(self.set.ends().map(|e| e.iri()));
        let hint = same.find(|i| local(i) == name);
        let hint = hint.map_or(String::new(), |i| format!("; there is <{i}>"));
        self.warnings.push(format!(
            "neither the profiles nor the files have the property <{iri}>{hint}"
        ));
    }
    fn known_class(&mut self, iri: &str) {
        if !self.view.knows_class(iri) {
            let same = self.set.classes_by_name(local(iri)).next();
            let hint = same.map_or(String::new(), |c| format!("; there is <{}>", c.iri()));
            self.warnings.push(format!(
                "neither the profiles nor the files have the class <{iri}>{hint}"
            ));
        } else if self.view.has_only_subclasses(iri) {
            let name = local(iri);
            self.warnings.push(format!(
                "no object has exactly the class {name}, only subclasses of it: \
                 for those too, write a/rdfs:subClassOf* instead of a"
            ));
        }
    }

    /// One triple of a pattern, with a property that is written there.
    fn triple(&mut self, p: &NamedNode, object: &TermPattern) {
        self.known_property(p.as_str());
        if p.as_str() == TYPE {
            if let TermPattern::NamedNode(c) = object {
                self.known_class(c.as_str());
            }
            return;
        }
        let Some(property) = self.set.property_by_iri(p.as_str()) else {
            return;
        };
        match object {
            TermPattern::Variable(v) => {
                let all = self.variables.entry(v.as_str().to_owned()).or_default();
                all.insert(property);
            }
            TermPattern::Literal(l) if self.typed => self.literal(property, l),
            _ => {}
        }
    }
    /// A literal in a pattern matches only values of the same type.
    fn literal(&mut self, property: PropertyId, l: &Literal) {
        let name = self.name(property).to_owned();
        let Some(k) = self.primitive(property) else {
            self.warnings.push(format!(
                "the values of {name} are not literals, so the pattern with {l} finds nothing"
            ));
            return;
        };
        let expected = xsd(k);
        let given = l.datatype().as_str().to_owned();
        if k == Primitive::LangString || given.strip_prefix(XSD) == Some(expected) {
            return;
        }
        let (a, b) = (article(expected), local(&given));
        let text = l.value();
        let filter = match k {
            k if is_number_or_boolean(k) => format!("?x = {text}"),
            k if is_string(k) => format!("?x = \"{text}\""),
            _ => format!("STR(?x) = \"{text}\""),
        };
        self.warnings.push(format!(
            "{name} is {a} {expected}, so the pattern with the {b} {l} finds nothing: \
             use a variable and FILTER({filter})"
        ));
    }

    fn path(&mut self, p: &PropertyPathExpression) {
        use PropertyPathExpression as P;
        match p {
            P::NamedNode(n) => self.known_property(n.as_str()),
            P::Reverse(a) | P::ZeroOrMore(a) | P::OneOrMore(a) | P::ZeroOrOne(a) => self.path(a),
            P::Sequence(a, b) | P::Alternative(a, b) => {
                self.path(a);
                self.path(b);
            }
            P::NegatedPropertySet(all) => {
                for n in all {
                    self.known_property(n.as_str());
                }
            }
        }
    }

    fn pattern(&mut self, g: &mut GraphPattern) -> Result<(), QueryError> {
        use GraphPattern as G;
        match g {
            G::Bgp { patterns } => {
                for t in patterns {
                    if let NamedNodePattern::NamedNode(p) = &t.predicate {
                        self.triple(p, &t.object);
                    }
                    self.term(&mut t.subject);
                    self.term(&mut t.object);
                }
            }
            G::Path {
                subject,
                path,
                object,
            } => {
                self.path(path);
                if let PropertyPathExpression::Sequence(first, rest) = path
                    && matches!(&**first, PropertyPathExpression::NamedNode(n) if n.as_str() == TYPE)
                    && matches!(&**rest, PropertyPathExpression::ZeroOrMore(p)
                        if matches!(&**p, PropertyPathExpression::NamedNode(n) if n.as_str() == SUB_CLASS_OF))
                    && let TermPattern::NamedNode(c) = object
                    && !self.view.knows_class(c.as_str())
                {
                    self.known_class(c.as_str());
                }
                self.term(subject);
                self.term(object);
            }
            G::Join { left, right } | G::Union { left, right } | G::Minus { left, right } => {
                self.pattern(left)?;
                self.pattern(right)?;
            }
            G::LeftJoin {
                left,
                right,
                expression,
            } => {
                self.pattern(left)?;
                self.pattern(right)?;
                if let Some(e) = expression {
                    self.expression(e)?;
                }
            }
            G::Filter { expr, inner } => {
                self.pattern(inner)?;
                self.expression(expr)?;
            }
            G::Graph { name, inner } => {
                if let NamedNodePattern::NamedNode(n) = name {
                    self.iri(n);
                }
                self.pattern(inner)?;
            }
            G::Extend {
                inner, expression, ..
            } => {
                self.pattern(inner)?;
                self.expression(expression)?;
            }
            G::Values {
                variables,
                bindings,
            } => {
                for row in bindings {
                    for (v, t) in variables.iter().zip(row) {
                        match t {
                            Some(GroundTerm::NamedNode(n)) => self.iri(n),
                            Some(GroundTerm::Literal(l)) => self.compare(v, l),
                            None => {}
                        }
                    }
                }
            }
            G::OrderBy { inner, expression } => {
                self.pattern(inner)?;
                for e in expression {
                    match e {
                        OrderExpression::Asc(e) | OrderExpression::Desc(e) => self.expression(e)?,
                    }
                }
            }
            G::Project { inner, .. }
            | G::Distinct { inner }
            | G::Reduced { inner }
            | G::Slice { inner, .. } => self.pattern(inner)?,
            G::Group {
                inner, aggregates, ..
            } => {
                self.pattern(inner)?;
                for (_, a) in aggregates {
                    if let AggregateExpression::FunctionCall { name, expr, .. } = a {
                        if let spargebra::algebra::AggregateFunction::Custom(n) = name {
                            return unsupported(format!("the function {n}"));
                        }
                        self.expression(expr)?;
                    }
                }
            }
            G::Service { .. } => {
                return unsupported("SERVICE: queries see only the dataset");
            }
        }
        Ok(())
    }

    fn compare(&mut self, v: &Variable, l: &Literal) {
        if self.typed && l.datatype().as_str().strip_prefix(XSD) == Some("string") {
            let how = Use::Equal(l.value().to_owned());
            self.compared.push((v.as_str().to_owned(), how));
        }
    }

    fn expression(&mut self, e: &mut Expression) -> Result<(), QueryError> {
        use Expression as E;
        match e {
            E::NamedNode(n) => self.iri(n),
            E::Literal(_) | E::Variable(_) | E::Bound(_) => {}
            E::Equal(a, b) => {
                if let (E::Variable(v), E::Literal(l)) | (E::Literal(l), E::Variable(v)) =
                    (&**a, &**b)
                {
                    self.compare(v, l);
                }
                self.expression(a)?;
                self.expression(b)?;
            }
            E::Or(a, b)
            | E::And(a, b)
            | E::SameTerm(a, b)
            | E::Greater(a, b)
            | E::GreaterOrEqual(a, b)
            | E::Less(a, b)
            | E::LessOrEqual(a, b)
            | E::Add(a, b)
            | E::Subtract(a, b)
            | E::Multiply(a, b)
            | E::Divide(a, b) => {
                self.expression(a)?;
                self.expression(b)?;
            }
            E::In(a, all) => {
                for x in all.iter_mut() {
                    if let (E::Variable(v), E::Literal(l)) = (&**a, &*x) {
                        self.compare(v, l);
                    }
                    self.expression(x)?;
                }
                self.expression(a)?;
            }
            E::UnaryPlus(a) | E::UnaryMinus(a) | E::Not(a) => self.expression(a)?,
            E::Exists(g) => self.pattern(g)?,
            E::If(a, b, c) => {
                self.expression(a)?;
                self.expression(b)?;
                self.expression(c)?;
            }
            E::Coalesce(all) => {
                for x in all {
                    self.expression(x)?;
                }
            }
            E::FunctionCall(f, all) => {
                match f {
                    Function::Custom(n) => {
                        let cast = n.as_str().strip_prefix(XSD);
                        if !cast.is_some_and(|c| CASTS.contains(&c)) {
                            return unsupported(format!(
                                "the function {n}: it is not one of SPARQL 1.1"
                            ));
                        }
                        if all.len() != 1 {
                            return unsupported(format!("{n} with {} arguments", all.len()));
                        }
                    }
                    Function::Regex => self.regex(all.get(1), all.get(2))?,
                    Function::Replace => self.regex(all.get(1), all.get(3))?,
                    _ => {}
                }
                if self.typed
                    && takes_text(f)
                    && let Some(E::Variable(v)) = all.first()
                {
                    let how = Use::Function(f.to_string());
                    self.compared.push((v.as_str().to_owned(), how));
                }
                for x in all {
                    self.expression(x)?;
                }
            }
        }
        Ok(())
    }

    fn regex(
        &mut self,
        pattern: Option<&Expression>,
        flags: Option<&Expression>,
    ) -> Result<(), QueryError> {
        let flags = match flags {
            Some(Expression::Literal(l)) => l.value(),
            _ => "",
        };
        if let Some(f) = flags.chars().find(|f| !"smixq".contains(*f)) {
            return unsupported(format!("the flag {f} of a regular expression"));
        }
        match pattern {
            Some(Expression::Literal(_)) if flags.contains('q') => Ok(()),
            Some(Expression::Literal(l)) => regex_problem(l.value()).map_or(Ok(()), |why| {
                unsupported(format!("the regular expression {l}: {why}"))
            }),
            Some(_) => {
                self.warnings.push(
                    "a regular expression that the query makes is not checked before: one that is not \
                     supported finds nothing"
                        .into(),
                );
                Ok(())
            }
            None => Ok(()),
        }
    }
}

/// Whether the first argument must be text.
fn takes_text(f: &Function) -> bool {
    use Function as F;
    matches!(
        f,
        F::Regex
            | F::Replace
            | F::Contains
            | F::StrStarts
            | F::StrEnds
            | F::StrBefore
            | F::StrAfter
            | F::StrLen
            | F::SubStr
            | F::UCase
            | F::LCase
            | F::Concat
            | F::EncodeForUri
    )
}

/// Why the regular expressions of Rust are not those of XPath for this one.
fn regex_problem(p: &str) -> Option<String> {
    let mut chars = p.chars().peekable();
    let mut in_class = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(d @ '1'..='9') => return Some(format!("back-references such as \\{d}")),
                Some(d @ ('i' | 'I' | 'c' | 'C')) => return Some(format!("\\{d}")),
                _ => {}
            },
            '[' if in_class => {}
            '[' => in_class = true,
            ']' => in_class = false,
            '-' if in_class && chars.peek() == Some(&'[') => {
                return Some("a class without another, -[…]".into());
            }
            _ => {}
        }
    }
    let error = regex::Regex::new(p).err()?.to_string();
    // the last line says what it is, those before show where
    let last = error.lines().last().unwrap_or_default();
    Some(last.trim_start_matches("error: ").to_owned())
}

/// Prefixes that queries need not declare.
pub(crate) fn prefixes(set: &ProfileSet) -> BTreeMap<&str, &str> {
    let mut all: BTreeMap<_, _> = [
        ("rdf", RDF),
        ("rdfs", crate::term::RDFS),
        ("xsd", XSD),
        ("md", "http://iec.ch/TC57/61970-552/ModelDescription/1#"),
        ("dcat", "http://www.w3.org/ns/dcat#"),
        ("dct", "http://purl.org/dc/terms/"),
        ("dcterms", "http://purl.org/dc/terms/"),
    ]
    .into();
    for (p, n) in set.namespaces().filter(|(p, _)| !p.is_empty()) {
        all.entry(p).or_insert(n);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::regex_problem;

    #[test]
    fn regular_expressions() {
        for good in ["^a.*b$", "[a-z0-9_-]+", r"\d{2}\.\d", r"[\]\\-]", "(a|b)?"] {
            assert_eq!(regex_problem(good), None, "{good}");
        }
        for bad in [r"(a)\1", r"\i\c*", "[a-z-[aeiou]]", "a(?=b)", "(", "[a"] {
            assert!(regex_problem(bad).is_some(), "{bad}");
        }
    }
}
