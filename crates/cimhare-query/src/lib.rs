// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! SPARQL queries on a [`Dataset`], without a copy of it as RDF.
//!
//! ```no_run
//! # fn f(ds: &cimhare_store::Dataset) -> Result<(), cimhare_query::QueryError> {
//! use cimhare_query::{Answer, Cell, QueryOptions, query};
//!
//! let text = "SELECT ?line ?r WHERE { ?line a cim:ACLineSegment ; cim:ACLineSegment.r ?r }";
//! if let Answer::Rows(rows) = query(ds, text, &QueryOptions::default())?.answer {
//!     for row in rows.iter() {
//!         if let [Some(Cell::Object(line)), Some(Cell::Float(r))] = row {
//!             println!("{} {r}", ds.object_by_id(*line).iri());
//!         }
//!     }
//! }
//! # Ok(()) }
//! ```
//!
//! # What a query sees
//!
//! - The default graph is everything that the files say, together. `GRAPH ?file { … }` and `FROM` take one
//!   file, by the IRI of its model.
//! - Values have the types of the profiles: `cim:ACLineSegment.r` is an `xsd:float`. Values that are not
//!   valid have the type too, and expressions with them are errors. [`Values::Text`] gives all as text.
//! - Floats compare in 32 bits, as the type does. How a number was written is not kept.
//! - Associations are there in the direction that files write.
//! - Headers are there: `?file a md:FullModel ; md:Model.scenarioTime ?t`.
//! - There is no inference. `rdfs:subClassOf` of the profile set is there, so that
//!   `?x a/rdfs:subClassOf* cim:Switch` also gives breakers.
//!
//! The prefixes of the profile set are declared, and `rdf`, `rdfs`, `xsd`, `md`, `dcat` and `dct`.
//!
//! # What it can be
//!
//! `SELECT` and `ASK` of SPARQL 1.1. Not `CONSTRUCT`, `DESCRIBE`, `SERVICE` or updates.

mod check;
mod limit;
mod term;
mod view;

use cimhare_meta::LiteralId;
use cimhare_store::{Dataset, InstanceId, ObjectId};
use oxrdf::Variable;
use spareval::{CancellationToken, QueryEvaluationError, QueryEvaluator, QueryResults};
use spargebra::algebra::QueryDataset;
use spargebra::{Query, SparqlParser};
use std::time::Duration;
use term::Term;
use view::{BASE, View};

/// How a query sees values.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Values {
    /// With the types of the profiles.
    #[default]
    Typed,
    /// All as `xsd:string`, as RDF stores that do not know the profiles have them. For queries written for
    /// those, with comparisons such as `?number = "1"`.
    Text,
}

/// Options of [`query`].
#[derive(Clone, Default, Debug)]
pub struct QueryOptions {
    /// Only what these instances say. `None` means all.
    pub instances: Option<Vec<InstanceId>>,
    /// Longest time. `None` means no limit.
    pub timeout: Option<Duration>,
    /// How values appear.
    pub values: Values,
}

/// Why a query has no result.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum QueryError {
    /// It is not SPARQL.
    #[error("not a valid query: {0}")]
    Syntax(String),
    /// It is SPARQL, or an extension, but not supported.
    #[error("not supported: {0}")]
    Unsupported(String),
    /// `FROM` or `FROM NAMED` with a model that is not in the dataset.
    #[error("the dataset has no model <{0}>")]
    UnknownModel(String),
    /// It took longer than [`QueryOptions::timeout`].
    #[error("the query took longer than {} s", .0.as_secs_f64())]
    Timeout(Duration),
    /// The evaluation failed.
    #[error("the query failed: {0}")]
    Failed(String),
}

/// One value of a result.
#[derive(Clone, PartialEq, Debug)]
#[non_exhaustive]
pub enum Cell {
    /// An object of the dataset, possibly unresolved.
    Object(ObjectId),
    /// A value of an enumeration.
    Literal(LiteralId),
    /// Any other IRI: of a class, a property or a model.
    Iri(String),
    /// A compound or another node without an identifier. The label is only good to see whether two are the
    /// same one.
    Blank(String),
    /// `xsd:float`, `xsd:double` and `xsd:decimal`. As in the dataset if it is a value of it.
    Float(f64),
    /// `xsd:integer`.
    Integer(i64),
    /// `xsd:boolean`.
    Boolean(bool),
    /// Text, dates, and values that are not valid for their type.
    Text(String),
    /// Text with a language tag.
    LangText {
        /// The text.
        text: String,
        /// Language tag.
        language: String,
    },
}

impl Cell {
    /// As text: the IRI of an object, the local name of a literal, `_:` and the label of a blank node.
    /// Language tags are left out.
    pub fn text(&self, ds: &Dataset) -> String {
        match self {
            Cell::Object(o) => ds.object_by_id(*o).iri(),
            Cell::Literal(l) => ds.profile_set().literal(*l).local_name().to_owned(),
            Cell::Iri(t) | Cell::Text(t) | Cell::LangText { text: t, .. } => t.clone(),
            Cell::Blank(label) => format!("_:{label}"),
            Cell::Float(x) => x.to_string(),
            Cell::Integer(x) => x.to_string(),
            Cell::Boolean(x) => x.to_string(),
        }
    }
}

/// Rows of a `SELECT`, complete.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct Rows {
    /// Names of the columns, without `?`.
    pub names: Vec<String>,
    /// The values, row after row. `None` if the variable has no value.
    pub cells: Vec<Option<Cell>>,
    /// Number of rows, also if there are no columns.
    pub count: usize,
}
impl Rows {
    /// The rows. Each has as many cells as there are names.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &[Option<Cell>]> {
        let n = self.names.len();
        (0..self.count).map(move |r| &self.cells[r * n..(r + 1) * n])
    }
}

/// What a query found.
#[derive(Clone, PartialEq, Debug)]
pub enum Answer {
    /// Of `SELECT`.
    Rows(Rows),
    /// Of `ASK`.
    Boolean(bool),
}

/// An answer, with what is odd about the query.
#[derive(Clone, PartialEq, Debug)]
pub struct Outcome {
    /// The answer.
    pub answer: Answer,
    /// Parts of the query that are valid but probably do not mean what they should, such as a number compared
    /// with text, or a class that does not exist.
    pub warnings: Vec<String>,
}

fn failed(e: impl std::fmt::Display) -> QueryError {
    QueryError::Failed(e.to_string())
}

/// Runs a `SELECT` or `ASK` query. The answer is complete when it returns.
pub fn query(ds: &Dataset, text: &str, options: &QueryOptions) -> Result<Outcome, QueryError> {
    let mut query = parse(ds, text)?;
    let mut view = View::new(ds, options.instances.as_deref(), options.values);
    let (dataset, pattern) = match &mut query {
        Query::Select {
            dataset, pattern, ..
        }
        | Query::Ask {
            dataset, pattern, ..
        } => (dataset, pattern),
        Query::Construct { .. } => return unsupported("CONSTRUCT; use SELECT"),
        Query::Describe { .. } => return unsupported("DESCRIBE; use SELECT"),
    };
    if let Some(QueryDataset { default, named }) = dataset.take() {
        let named = named.unwrap_or_default();
        view.restrict(&default, &named)
            .map_err(QueryError::UnknownModel)?;
    }
    let set = ds.profile_set().clone();
    let warnings = check::Check::run(&view, &set, options.values, pattern)?;
    let answer = limit::within(options.timeout, |token| evaluate(&query, &view, token))?;
    Ok(Outcome { answer, warnings })
}
fn unsupported<T>(what: &str) -> Result<T, QueryError> {
    Err(QueryError::Unsupported(what.into()))
}

fn parse(ds: &Dataset, text: &str) -> Result<Query, QueryError> {
    let parser = || {
        let mut p = SparqlParser::new().with_base_iri(BASE).map_err(failed)?;
        for (name, iri) in check::prefixes(ds.profile_set()) {
            // a namespace of a profile that is no IRI can only be missed by its own prefix
            p = match p.clone().with_prefix(name, iri) {
                Ok(p) => p,
                Err(_) => p,
            };
        }
        Ok(p)
    };
    let error = match parser()?.parse_query(text) {
        Ok(q) => return Ok(q),
        Err(e) => e,
    };
    if parser()?
        .parse_update(text)
        .is_ok_and(|u| !u.operations.is_empty())
    {
        return unsupported("updates; change the dataset with an edit");
    }
    Err(QueryError::Syntax(error.to_string()))
}

fn evaluate(
    query: &Query,
    view: &View<'_>,
    token: CancellationToken,
) -> Result<Answer, QueryEvaluationError> {
    let evaluator = QueryEvaluator::new().with_cancellation_token(token);
    match evaluator.prepare(query).execute(view.clone())? {
        QueryResults::Boolean(b) => Ok(Answer::Boolean(b)),
        QueryResults::Solutions(solutions) => {
            let names: Vec<Variable> = solutions.variables().to_vec();
            let mut rows = Rows {
                names: names.iter().map(|v| v.as_str().to_owned()).collect(),
                ..Rows::default()
            };
            for s in solutions {
                let s = s?;
                rows.count += 1;
                rows.cells
                    .extend((0..names.len()).map(|n| s.get(n).map(|t| cell(view, t))));
            }
            Ok(Answer::Rows(rows))
        }
        QueryResults::Graph(_) => Ok(Answer::Rows(Rows::default())),
    }
}

fn cell(view: &View<'_>, t: &oxrdf::Term) -> Cell {
    match view.intern(t.clone()) {
        Term::Object(o) => Cell::Object(o),
        Term::Literal(l) => Cell::Literal(l),
        Term::Float(x) => Cell::Float(x.0),
        Term::Decimal(x) => Cell::Float(x.0),
        Term::Integer(i) => Cell::Integer(i),
        Term::Boolean(b) => Cell::Boolean(b),
        Term::Text(t, _) => Cell::Text(t.to_string()),
        Term::Lang(text, language) => Cell::LangText {
            text: text.to_string(),
            language: language.to_string(),
        },
        _ => match t {
            oxrdf::Term::NamedNode(n) => Cell::Iri(n.as_str().to_owned()),
            oxrdf::Term::BlankNode(b) => Cell::Blank(b.as_str().to_owned()),
            oxrdf::Term::Literal(l) => {
                let double = l.datatype().as_str() == format!("{}double", term::XSD);
                let number = double.then(|| Term::literal(l.value().to_owned().into(), FLOAT));
                match number {
                    Some(Term::Float(x)) => Cell::Float(x.0),
                    _ => Cell::Text(l.value().to_owned()),
                }
            }
        },
    }
}
const FLOAT: cimhare_meta::Primitive = cimhare_meta::Primitive::Float;
