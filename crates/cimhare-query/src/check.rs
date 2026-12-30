// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What a query says before it runs: refuses what the evaluator would get wrong or not do, warns of what is
//! valid but surprising, and gives IRIs the spelling of the view.

use crate::term::{RDF, SUB_CLASS_OF, TYPE, XSD, str_of, text_of, xsd};
use crate::view::View;
use crate::{QueryError, Values};
use cimhare_meta::{Datatype, Primitive, ProfileSet, PropertyId};
use oxrdf::{Literal, NamedNode, Variable};
use regex::{Regex, RegexBuilder};
use spargebra::algebra::{
    AggregateExpression, AggregateFunction, Expression, Function, GraphPattern, OrderExpression,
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
    /// Variables that are the subject of a triple, so never text.
    subjects: BTreeSet<String>,
    /// Variables that are used as text.
    compared: Vec<(String, Use)>,
    /// Variables that are the result of `LANG`.
    tags: BTreeSet<String>,
    /// Prefixes that the query uses but does not declare, and that stand for several namespaces.
    prefixes: &'v [Ambiguous],
    /// Calls of `DATATYPE` so far.
    datatypes: usize,
    parts: usize,
    warnings: Vec<String>,
}

/// A prefix that profiles use for more than one namespace.
#[derive(Debug)]
pub(crate) struct Ambiguous {
    pub prefix: String,
    /// What it means in a query.
    pub namespace: String,
    pub others: Vec<String>,
}

/// How a query uses a variable as text.
enum Use {
    /// Compared with this.
    Equal(String),
    /// Its `STR` compared with this.
    Str(String),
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

fn is_text(l: &Literal) -> bool {
    l.datatype().as_str().strip_prefix(XSD) == Some("string")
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
        prefixes: &'v [Ambiguous],
        pattern: &mut GraphPattern,
    ) -> Result<Vec<String>, QueryError> {
        let mut c = Check {
            view,
            set,
            typed: values == Values::Typed,
            variables: BTreeMap::new(),
            subjects: BTreeSet::new(),
            compared: vec![],
            tags: BTreeSet::new(),
            prefixes,
            datatypes: 0,
            parts: 0,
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
    /// What a variable is if it can only be an IRI.
    fn iri_of(&self, variable: &str) -> Option<String> {
        let Some(all) = self.variables.get(variable) else {
            let object = || format!("?{variable} is an object");
            return self.subjects.contains(variable).then(object);
        };
        let kind = |p: &PropertyId| match p {
            PropertyId::End(_) => Some("an association"),
            PropertyId::Attribute(a) => match self.set.attribute(*a).datatype() {
                Datatype::Enumeration(_) => Some("an enumeration"),
                _ => None,
            },
        };
        // a variable that can also be text is left alone
        if !all.iter().all(|p| kind(p).is_some()) {
            return None;
        }
        let first = all.first()?;
        Some(format!("{} is {}", self.name(*first), kind(first)?))
    }
    /// A value that is not text is never equal to text, and no argument for text functions.
    fn used_as_text(&mut self, variable: &str, how: &Use) {
        if let Use::Function(f) = how
            && let Some(what) = self.iri_of(variable)
        {
            self.warnings.push(format!(
                "{what}, so {f}(?{variable}) is an error for each value, not text: \
                 write {f}(STR(?{variable}))"
            ));
            return;
        }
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
        let name = self.name(*first);
        if !self.typed {
            if let Use::Equal(text) | Use::Str(text) = how
                && let Some(given) = text_of(text, k)
                && given != *text
            {
                self.warnings.push(format!(
                    "{name} is {} {}, and as text ?{variable} is never \"{text}\": write \"{given}\"",
                    article(xsd(k)),
                    xsd(k)
                ));
            }
            return;
        }
        // what `STR` gives, not how a file or the query writes it
        let given = |text: &str| str_of(text, k).unwrap_or_else(|| text.to_owned());
        if let Use::Str(text) = how {
            let given = given(text);
            if given != *text {
                self.warnings.push(format!(
                    "{name} is {} {}, so STR(?{variable}) is never \"{text}\": write \"{given}\"",
                    article(xsd(k)),
                    xsd(k)
                ));
            }
            return;
        }
        let is_time = |text: &str| k == Primitive::DateTime && str_of(text, k).is_some();
        let (number, k) = (is_number_or_boolean(k), xsd(k));
        let article = article(k);
        self.warnings.push(match how {
            Use::Equal(text) => {
                let value = match number {
                    true => format!("{}, or ", text.trim()),
                    false if is_time(text) => format!("\"{text}\"^^xsd:dateTime, or "),
                    false => String::new(),
                };
                let given = given(text);
                format!(
                    "{name} is {article} {k}, so ?{variable} is never equal to the text \"{text}\": \
                     write {value}STR(?{variable}) = \"{given}\""
                )
            }
            Use::Str(_) => return,
            Use::Function(f) => format!(
                "{name} is {article} {k}, so {f}(?{variable}) is an error for each value, not text: \
                 write {f}(STR(?{variable}))"
            ),
        });
    }

    fn iri(&mut self, n: &mut NamedNode) {
        self.other_namespace(n.as_str());
        if let Some(c) = self.view.canonical_iri(n.as_str()) {
            *n = c;
        }
    }
    /// Warns if the profiles have the same name in another namespace with the same prefix.
    fn other_namespace(&mut self, iri: &str) {
        for a in self.prefixes {
            let Some(name) = iri.strip_prefix(a.namespace.as_str()) else {
                continue;
            };
            let mut others = a.others.iter();
            let there = |i: &str| {
                self.set.class_by_iri(i).is_some() || self.set.property_by_iri(i).is_some()
            };
            if let Some(o) = others.find(|o| there(&format!("{o}{name}"))) {
                let p = &a.prefix;
                self.warnings.push(format!(
                    "{p}:{name} is <{iri}>, but the profiles also have <{o}{name}>: to choose, declare the prefix, \
                     PREFIX {p}: <{}>, and another one for <{o}>",
                    a.namespace
                ));
            }
        }
    }
    /// Counts a part of the query. They are nested at most as deep as there are parts.
    fn part(&mut self) -> Result<(), QueryError> {
        self.parts += 1;
        match self.parts > crate::stack::PARTS {
            true => Err(crate::stack::too_large()),
            false => Ok(()),
        }
    }
    fn term(&mut self, t: &mut TermPattern) {
        if let TermPattern::NamedNode(n) = t {
            self.iri(n);
        }
    }
    fn known_property(&mut self, iri: &str) {
        self.other_namespace(iri);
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
    fn triple(&mut self, p: &NamedNode, object: &mut TermPattern) {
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
            TermPattern::Literal(l) if is_text(l) => {
                // how a file writes a number is not known
                let kind = self.primitive(property);
                if let Some(text) = kind.and_then(|k| text_of(l.value(), k)) {
                    *l = Literal::new_simple_literal(text);
                }
            }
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
        if k == Primitive::LangString
            || given.strip_prefix(XSD) == Some(expected)
            || k == Primitive::Float && given.strip_prefix(XSD) == Some("double")
            || l.language().is_some() && is_string(k)
        {
            return;
        }
        let (a, b) = (article(expected), local(&given));
        let text = l.value();
        let filter = match k {
            k if is_number_or_boolean(k) => format!("?x = {text}"),
            k if is_string(k) => format!("?x = \"{text}\""),
            Primitive::DateTime if str_of(text, k).is_some() => {
                format!("?x = \"{text}\"^^xsd:dateTime")
            }
            _ => format!("STR(?x) = \"{text}\""),
        };
        self.warnings.push(format!(
            "{name} is {a} {expected}, so the pattern with the {b} {l} finds nothing: \
             use a variable and FILTER({filter})"
        ));
    }

    fn path(&mut self, p: &PropertyPathExpression) -> Result<(), QueryError> {
        use PropertyPathExpression as P;
        self.part()?;
        match p {
            P::NamedNode(n) => self.known_property(n.as_str()),
            P::Reverse(a) | P::ZeroOrMore(a) | P::OneOrMore(a) | P::ZeroOrOne(a) => self.path(a)?,
            P::Sequence(a, b) | P::Alternative(a, b) => {
                self.path(a)?;
                self.path(b)?;
            }
            P::NegatedPropertySet(all) => {
                for n in all {
                    self.known_property(n.as_str());
                }
            }
        }
        Ok(())
    }

    fn pattern(&mut self, g: &mut GraphPattern) -> Result<(), QueryError> {
        use GraphPattern as G;
        self.part()?;
        match g {
            G::Bgp { patterns } => {
                for t in patterns {
                    self.part()?;
                    if let NamedNodePattern::NamedNode(p) = &t.predicate {
                        self.triple(p, &mut t.object);
                    }
                    if let TermPattern::Variable(v) = &t.subject {
                        self.subjects.insert(v.as_str().to_owned());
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
                self.path(path)?;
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
                inner,
                expression,
                variable,
            } => {
                self.pattern(inner)?;
                if self.is_tag(expression) {
                    self.tags.insert(variable.as_str().to_owned());
                }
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
                        if let AggregateFunction::Custom(n) = name {
                            return unsupported(format!("the function {n}"));
                        }
                        self.expression(expr)?;
                        // an error for all but text in the standard, but others join IRIs and numbers too
                        if matches!(name, AggregateFunction::GroupConcat { .. }) {
                            let of = vec![std::mem::replace(expr, Expression::Coalesce(vec![]))];
                            *expr = Expression::FunctionCall(Function::Str, of);
                        }
                    }
                }
            }
            G::Service { .. } => {
                return unsupported("SERVICE: queries see only the dataset");
            }
            G::Lateral { .. } => return unsupported("LATERAL, which is not SPARQL 1.1"),
        }
        Ok(())
    }

    /// Whether this is a language tag. `LANG` gives them in lower case.
    fn is_tag(&self, e: &Expression) -> bool {
        match e {
            Expression::FunctionCall(Function::Lang, _) => true,
            Expression::Variable(v) => self.tags.contains(v.as_str()),
            _ => false,
        }
    }
    /// Notes a comparison with text.
    fn compare_with(&mut self, e: &Expression, l: &Literal) {
        match e {
            Expression::Variable(v) => self.compare(v, l),
            Expression::FunctionCall(Function::Str, a) => {
                if let [Expression::Variable(v)] = &a[..] {
                    let how = Use::Str(l.value().to_owned());
                    self.compared.push((v.as_str().to_owned(), how));
                }
            }
            _ => {}
        }
    }
    fn compare(&mut self, v: &Variable, l: &Literal) {
        if is_text(l) {
            let how = Use::Equal(l.value().to_owned());
            self.compared.push((v.as_str().to_owned(), how));
        }
    }

    fn expression(&mut self, e: &mut Expression) -> Result<(), QueryError> {
        use Expression as E;
        if !matches!(e, E::NamedNode(_) | E::Literal(_) | E::Variable(_)) {
            self.part()?;
        }
        match e {
            E::NamedNode(n) => self.iri(n),
            E::Literal(l) => {
                let mut datatype = l.datatype().into_owned();
                if as_double(&mut datatype) {
                    *l = Literal::new_typed_literal(l.value(), datatype);
                }
            }
            E::Variable(_) | E::Bound(_) => {}
            E::Equal(a, b) => {
                if let (x, E::Literal(l)) | (E::Literal(l), x) = (&**a, &**b) {
                    self.compare_with(x, l);
                }
                self.tag_texts([&mut **a, &mut **b]);
                self.expression(a)?;
                self.expression(b)?;
            }
            E::Or(a, b)
            | E::And(a, b)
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
            E::SameTerm(a, b) => {
                self.tag_texts([&mut **a, &mut **b]);
                self.expression(a)?;
                self.expression(b)?;
            }
            E::In(a, all) => {
                self.tag_texts(std::iter::once(&mut **a).chain(all.iter_mut()));
                for x in all.iter_mut() {
                    if let E::Literal(l) = &*x {
                        self.compare_with(a, l);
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
                        as_double(n);
                        if all.len() != 1 {
                            return unsupported(format!("{n} with {} arguments", all.len()));
                        }
                    }
                    Function::Regex => {
                        self.regex(all.get(1), all.get(2))?;
                    }
                    Function::Replace => {
                        let flags = all.get(3).cloned();
                        let regex = self.regex(all.get(1), flags.as_ref())?;
                        self.replacement(all.get_mut(2), regex.as_ref(), flags.as_ref())?;
                    }
                    Function::StrDt => {
                        if let Some(E::NamedNode(n)) = all.get_mut(1) {
                            as_double(n);
                        }
                    }
                    Function::Contains
                    | Function::StrStarts
                    | Function::StrEnds
                    | Function::StrBefore
                    | Function::StrAfter => self.tag_texts(all.iter_mut()),
                    _ => {}
                }
                let texts = match f {
                    Function::Concat => all.len(),
                    _ => usize::from(takes_text(f)),
                };
                for x in all.iter().take(texts) {
                    if let E::Variable(v) = x {
                        let how = Use::Function(f.to_string());
                        self.compared.push((v.as_str().to_owned(), how));
                    }
                }
                let before = self.datatypes;
                for x in all.iter_mut() {
                    self.expression(x)?;
                }
                if !matches!(f, Function::Datatype) {
                    return Ok(());
                }
                self.datatypes += 1;
                // not one inside another: each time doubles the expression
                if self.datatypes == before + 1 {
                    // the only place where the type shows
                    let named = |name| Box::new(E::NamedNode(xsd_name(name)));
                    let is_double = E::Equal(Box::new(e.clone()), named("double"));
                    *e = E::If(Box::new(is_double), named("float"), Box::new(e.clone()));
                }
            }
        }
        Ok(())
    }

    /// Gives the texts that belong to a language tag the case of `LANG`.
    fn tag_texts<'e>(&self, all: impl IntoIterator<Item = &'e mut Expression>) {
        let mut all: Vec<_> = all.into_iter().collect();
        if all.iter().any(|e| self.is_tag(e)) {
            for e in &mut all {
                if let Expression::Literal(l) = &mut **e
                    && is_text(l)
                {
                    *l = Literal::new_simple_literal(l.value().to_ascii_lowercase());
                }
            }
        }
    }

    /// Checks the pattern and the flags. Returns them if they are known.
    fn regex(
        &mut self,
        pattern: Option<&Expression>,
        flags: Option<&Expression>,
    ) -> Result<Option<Regex>, QueryError> {
        let flags = match flags {
            None => "",
            Some(Expression::Literal(l)) => l.value(),
            Some(_) => return Ok(self.computed("a regular expression with flags")),
        };
        let Some(Expression::Literal(l)) = pattern else {
            return Ok(self.computed("a regular expression"));
        };
        match regex(l.value(), flags) {
            Ok(r) => Ok(Some(r)),
            Err(why) => unsupported(format!("the regular expression {l}: {why}")),
        }
    }
    fn computed<T>(&mut self, what: &str) -> Option<T> {
        self.warnings.push(format!(
            "{what} that the query makes is not checked before: one that is not supported finds nothing, or \
             something else"
        ));
        None
    }
    /// Writes the replacement in the way of the evaluator.
    fn replacement(
        &mut self,
        text: Option<&mut Expression>,
        regex: Option<&Regex>,
        flags: Option<&Expression>,
    ) -> Result<(), QueryError> {
        let Some(Expression::Literal(l)) = text else {
            self.computed::<()>("a replacement");
            return Ok(());
        };
        let plain = matches!(flags, Some(Expression::Literal(f)) if f.value().contains('q'));
        let new = match plain {
            true => l.value().replace('$', "$$"),
            false => match replacement(l.value(), regex.map_or(9, |r| r.captures_len() - 1)) {
                Ok(new) => new,
                Err(why) => return unsupported(format!("the replacement {l}: {why}")),
            },
        };
        *l = Literal::new_simple_literal(new);
        Ok(())
    }
}

fn xsd_name(name: &str) -> NamedNode {
    NamedNode::new_unchecked(format!("{XSD}{name}"))
}
/// The evaluator has the floats of the view as doubles, so those of the query must be, too.
fn as_double(datatype: &mut NamedNode) -> bool {
    let is_float = datatype.as_str().strip_prefix(XSD) == Some("float");
    if is_float {
        *datatype = xsd_name("double");
    }
    is_float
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

/// The evaluator refuses larger ones without a word.
const REGEX_SIZE: usize = 1_000_000;

/// Compiles a regular expression as `REGEX` in a query does, with its flags: some of `smixq`.
///
/// # Errors
/// Why it cannot, or would mean something else than in SPARQL.
pub fn regex(p: &str, flags: &str) -> Result<Regex, String> {
    if let Some(f) = flags.chars().find(|f| !"smixq".contains(*f)) {
        return Err(format!("the flag {f}"));
    }
    let quoted = flags.contains('q');
    if !quoted && let Some(why) = other_meaning(p, flags.contains('x')) {
        return Err(why);
    }
    let p = match quoted {
        true => regex::escape(p),
        false => p.to_owned(),
    };
    let built = RegexBuilder::new(&p)
        .size_limit(REGEX_SIZE)
        .dot_matches_new_line(flags.contains('s'))
        .multi_line(flags.contains('m'))
        .case_insensitive(flags.contains('i'))
        .ignore_whitespace(flags.contains('x'))
        .build();
    built.map_err(|e| match e {
        regex::Error::CompiledTooBig(_) => {
            "it is too large; \\w and \\d stand for thousands of characters, [A-Za-z0-9_] is small"
                .into()
        }
        e => {
            // the last line says what it is, those before show where
            let text = e.to_string();
            let last = text.lines().last().unwrap_or_default();
            last.trim_start_matches("error: ").to_owned()
        }
    })
}
/// What Rust understands in another way than XPath. `x`: with the flag that ignores white space.
fn other_meaning(p: &str, x: bool) -> Option<String> {
    let mut chars = p.chars().peekable();
    let mut in_class = false;
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        match c {
            '\\' => match chars.next() {
                Some(d @ '1'..='9') => return Some(format!("back-references such as \\{d}")),
                Some(d @ ('i' | 'I' | 'c' | 'C')) => return Some(format!("\\{d}")),
                _ => {}
            },
            '-' if in_class && next == Some('[') => {
                return Some("a class without another, -[…]".into());
            }
            '[' if in_class => return Some("[ in a class; write \\[".into()),
            '&' | '-' | '~' if in_class && next == Some(c) => {
                return Some(format!("{c}{c} in a class; write \\{c}"));
            }
            c if in_class && x && c.is_whitespace() => {
                return Some("white space in a class, with the flag x".into());
            }
            '#' if x => return Some("# with the flag x; write \\#".into()),
            '[' => {
                in_class = true;
                chars.next_if_eq(&'^');
                if chars.peek() == Some(&']') {
                    return Some("a class that starts with ]; write \\]".into());
                }
            }
            ']' => in_class = false,
            _ => {}
        }
    }
    None
}
/// A replacement of XPath as one of Rust: `$1x` as `${1}x`, and `\$` as `$$`.
fn replacement(text: &str, groups: usize) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('$') => out += "$$",
                Some('\\') => out.push('\\'),
                _ => return Err("\\ can only stand before $ or another \\".into()),
            },
            '$' => {
                let digit = |c: Option<&char>| c.and_then(|c| c.to_digit(10)).map(|d| d as usize);
                let mut n =
                    digit(chars.peek()).ok_or("$ needs a number after it, or \\ before it")?;
                chars.next();
                // as many digits as there are groups
                while let Some(d) = digit(chars.peek()).filter(|d| n > 0 && n * 10 + d <= groups) {
                    n = n * 10 + d;
                    chars.next();
                }
                out += &format!("${{{n}}}");
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

/// Prefixes that queries need not declare, and those of them that profiles use for several namespaces.
pub(crate) fn prefixes(set: &ProfileSet) -> (BTreeMap<&str, &str>, Vec<Ambiguous>) {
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
    let mut others: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (p, n) in set.namespaces().filter(|(p, _)| !p.is_empty()) {
        if *all.entry(p).or_insert(n) != n {
            others.entry(p).or_default().push(n.to_owned());
        }
    }
    let ambiguous = others.into_iter().map(|(p, others)| Ambiguous {
        prefix: p.to_owned(),
        namespace: all[p].to_owned(),
        others,
    });
    let ambiguous = ambiguous.collect();
    (all, ambiguous)
}

#[cfg(test)]
mod tests {
    use super::{regex as compile, replacement};

    #[test]
    fn regular_expressions() {
        for good in ["^a.*b$", "[a-z0-9_-]+", r"\d{2}\.\d", r"[\]\\-]", "(a|b)?"] {
            assert!(compile(good, "").is_ok(), "{good}");
        }
        let bad = [
            r"(a)\1",
            r"\i\c*",
            "[a-z-[aeiou]]",
            "a(?=b)",
            "(",
            "[a",
            "[a&&b]",
            "[+--]",
            "[a~~b]",
            "[[a]",
            "[]a]",
            "[^]a]",
            r"^\w{1,20}",
        ];
        for bad in bad {
            assert!(compile(bad, "").is_err(), "{bad}");
            assert!(compile(bad, "q").is_ok(), "{bad}");
        }
        assert!(compile("[a ]#", "").is_ok());
        assert!(compile("[a ]", "x").is_err() && compile("a#", "x").is_err());
    }

    #[test]
    fn replacements() {
        let cases = [
            ("$1x", "${1}x"),
            (r"\$1\\", r"$$1\"),
            ("$12", "${1}2"),
            ("$0$9", "${0}${9}"),
        ];
        for (text, want) in cases {
            assert_eq!(replacement(text, 3).as_deref(), Ok(want));
        }
        assert_eq!(replacement("$12", 12).as_deref(), Ok("${12}"));
        for bad in ["$", "$a", r"\", r"\n", "${1}"] {
            assert!(replacement(bad, 3).is_err(), "{bad}");
        }
    }
}
