// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! `cimhare query`.

use crate::show::{self, count, csv};
use crate::{Common, Failure, Outcome};
use cimhare::query::{Answer, Cell, Graphs, QueryOptions, Rows, Values, query};
use cimhare::store::Dataset;
use clap::Args;
use serde_json::{Value as Json, json};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Args)]
pub(crate) struct Options {
    /// Files, zips or directories
    #[arg(required = true, value_name = "FILE")]
    inputs: Vec<PathBuf>,
    /// File with a SPARQL query, SELECT or ASK; - reads it from the standard input
    #[arg(
        short,
        long,
        value_name = "FILE",
        required_unless_present = "expression"
    )]
    query: Option<PathBuf>,
    /// The query itself
    #[arg(short, long, value_name = "SPARQL", conflicts_with = "query")]
    expression: Option<String>,
    /// See all values as text, for queries written for stores that do not know the profiles
    #[arg(long)]
    text: bool,
    /// `GRAPH ?g { … }` takes files by name (`file:EQ.xml`), not models by id
    #[arg(long)]
    graphs_of_files: bool,
    /// Give up after this time
    #[arg(long, value_name = "SECONDS")]
    timeout: Option<f64>,
    /// Print rows as CSV
    #[arg(long, conflicts_with = "json")]
    csv: bool,
}

pub(crate) fn time_limit(seconds: Option<f64>) -> Result<Option<Duration>, Failure> {
    let limit = seconds.map(Duration::try_from_secs_f64).transpose();
    Ok(limit.map_err(|e| format!("--timeout: {e}"))?)
}

pub(crate) fn run(o: &Options, common: &Common, out: &mut dyn Write) -> Result<Outcome, Failure> {
    let text = match (&o.expression, &o.query) {
        (Some(text), _) => text.clone(),
        (None, Some(path)) if path.as_os_str() == "-" => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            text
        }
        (None, Some(path)) => {
            std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?
        }
        (None, None) => return Err("no query".into()),
    };
    let options = QueryOptions {
        timeout: time_limit(o.timeout)?,
        values: match o.text {
            true => Values::Text,
            false => Values::Typed,
        },
        graphs: match o.graphs_of_files {
            true => Graphs::Files,
            false => Graphs::Models,
        },
        ..QueryOptions::default()
    };
    let loaded = common.read(&o.inputs)?;
    let ds = &loaded.dataset;
    let found = query(ds, &text, &options)?;
    if !common.json {
        show::print_warnings(&loaded);
        for w in &found.warnings {
            eprintln!("query: {w}");
        }
    }
    match &found.answer {
        Answer::Boolean(b) if common.json => {
            show::json(out, &json!({ "answer": b, "warnings": found.warnings }))?;
        }
        Answer::Boolean(b) => writeln!(out, "{b}")?,
        Answer::Rows(rows) if common.json => {
            let row =
                |r: &[Option<Cell>]| r.iter().map(|c| value(ds, c.as_ref())).collect::<Json>();
            let all: Vec<Json> = rows.iter().map(row).collect();
            let all = json!({ "columns": rows.names, "rows": all, "warnings": found.warnings });
            show::json(out, &all)?;
        }
        Answer::Rows(rows) if o.csv => {
            for r in lines(ds, rows) {
                let fields: Vec<_> = r.iter().map(|t| csv(t)).collect();
                writeln!(out, "{}", fields.join(","))?;
            }
        }
        Answer::Rows(rows) => {
            let is_number = |i: &usize| {
                let mut cells = rows.iter().filter_map(|r| r[*i].as_ref());
                cells.all(|c| matches!(c, Cell::Float(_) | Cell::Integer(_)))
            };
            let right: Vec<_> = (0..rows.names.len()).filter(is_number).collect();
            let all: Vec<_> = lines(ds, rows).collect();
            show::table(out, &all, &right)?;
            writeln!(out, "{}", count(rows.count, "row", "rows"))?;
        }
    }
    Ok(Outcome::Fine)
}

/// Names of the columns, then the rows.
fn lines<'a>(ds: &'a Dataset, rows: &'a Rows) -> impl Iterator<Item = Vec<String>> + 'a {
    let text = |c: &Option<Cell>| c.as_ref().map(|c| c.text(ds)).unwrap_or_default();
    let all = rows.iter().map(move |r| r.iter().map(text).collect());
    std::iter::once(rows.names.clone()).chain(all)
}
pub(crate) fn value(ds: &Dataset, c: Option<&Cell>) -> Json {
    match c {
        None => Json::Null,
        Some(Cell::Object(o)) => show::reference(ds, *o),
        // JSON has no NaN or infinity
        Some(Cell::Float(x)) if x.is_finite() => json!(x),
        Some(Cell::Integer(x)) => json!(x),
        Some(Cell::Boolean(x)) => json!(x),
        Some(Cell::LangText { text, language }) => json!({ "text": text, "language": language }),
        Some(c) => json!(c.text(ds)),
    }
}
