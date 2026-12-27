// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! `cimhare validate`.

use crate::show::{self, count, number};
use crate::{Common, Failure, Outcome};
use cimhare::io::Input;
use cimhare::shacl::{
    Report, Scope, Severity, Shapes, ValidateOptions, ValidationResult, validate,
};
use cimhare::store::{Dataset, InstanceId};
use clap::{Args, ValueEnum};
use serde::ser::{Serialize, SerializeMap, Serializer};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Args)]
pub(crate) struct Options {
    /// Files, zips or directories
    #[arg(required = true, value_name = "FILE")]
    inputs: Vec<PathBuf>,
    /// SHACL files in Turtle, or directories and zips with them; repeat it for several
    #[arg(short, long, required = true, value_name = "PATH")]
    shapes: Vec<PathBuf>,
    /// Run all shapes on each file alone, or on all files together, whatever they are for
    #[arg(long, value_enum)]
    scope: Option<Chosen>,
    /// Longest time for each query in a shape
    #[arg(long, value_name = "SECONDS")]
    timeout: Option<f64>,
    /// Leave out shapes that are less serious
    #[arg(long, value_enum)]
    severity: Option<Least>,
    /// Stop each shape after that many results
    #[arg(long, value_name = "N")]
    limit: Option<NonZeroUsize>,
    /// Objects to list for each shape
    #[arg(long, value_name = "N", default_value_t = 3)]
    examples: usize,
    /// Also write the report as an sh:ValidationReport in Turtle, into a new file
    #[arg(long, value_name = "FILE")]
    report: Option<PathBuf>,
}
#[derive(Clone, Copy, ValueEnum)]
enum Least {
    /// All
    Info,
    /// Warnings and violations
    Warning,
    /// Only violations
    Violation,
}
#[derive(Clone, Copy, ValueEnum)]
enum Chosen {
    /// Each file alone
    Instance,
    /// All files as one model
    Together,
}

pub(crate) fn run(o: &Options, common: &Common, out: &mut dyn Write) -> Result<Outcome, Failure> {
    let sources: Vec<_> = o.shapes.iter().cloned().map(Input::Path).collect();
    let shapes = Arc::new(Shapes::load(&sources)?);
    let loaded = common.read(&o.inputs)?;
    let ds = &loaded.dataset;
    let options = ValidateOptions {
        scope: o.scope.map(|s| match s {
            Chosen::Instance => Scope::Instance,
            Chosen::Together => Scope::Together,
        }),
        threads: common.threads,
        timeout: crate::query::time_limit(o.timeout)?,
        severity: o.severity.map(|s| match s {
            Least::Info => Severity::Info,
            Least::Warning => Severity::Warning,
            Least::Violation => Severity::Violation,
        }),
        limit: o.limit,
        ..ValidateOptions::default()
    };
    let report = validate(ds, &shapes, &options);
    if let Some(path) = &o.report {
        report.write_turtle(ds, path)?;
    }
    if common.json {
        show::json(
            out,
            &Document {
                ds,
                report: &report,
            },
        )?;
    } else {
        show::print_warnings(&loaded);
        text(ds, &report, o.examples, out)?;
    }
    let fine = |r: ValidationResult<'_>| matches!(r.severity(), Severity::Info | Severity::Warning);
    Ok(match report.results().all(fine) {
        true => Outcome::Fine,
        false => Outcome::Difference,
    })
}

fn file(ds: &Dataset, i: Option<InstanceId>) -> Option<&str> {
    let name = &ds.instance(i?).info().name;
    Some(name.rsplit(['/', '\\']).next().unwrap_or(name))
}

fn text(ds: &Dataset, r: &Report, examples: usize, out: &mut dyn Write) -> Result<(), Failure> {
    // by shape and constraint, the most serious first
    let mut groups: BTreeMap<_, Vec<ValidationResult<'_>>> = BTreeMap::new();
    for x in r.results() {
        let severity = match x.severity() {
            Severity::Violation => 0,
            Severity::Other(_) => 1,
            Severity::Warning => 2,
            Severity::Info => 3,
        };
        let key = (severity, x.file().name(), x.shape().iri(), x.constraint());
        groups.entry(key).or_default().push(x);
    }
    for all in groups.values() {
        let x = all[0];
        let (severity, name, n) = (x.severity().name(), x.shape().name(), number(all.len()));
        writeln!(out, "{severity}: {name} ({n})")?;
        // those of queries can have the values of each result
        let is_same = all.iter().all(|o| o.message() == x.message());
        if is_same {
            writeln!(out, "  {}", x.message())?;
        }
        writeln!(out, "  in {}", x.file().name())?;
        let line = |x: &ValidationResult<'_>| {
            let place = match x.class() {
                Some(class) => format!("{class} {}", x.object(ds)),
                None => x.object(ds),
            };
            let what = [x.property(), x.value().map(|v| v.text(ds))];
            let what: Vec<_> = what.into_iter().flatten().collect();
            let mut line = vec![place, what.join(" ")];
            line.push(if is_same { x.expected() } else { x.message() });
            line.push(file(ds, x.instance()).unwrap_or_default().to_owned());
            line
        };
        let rows: Vec<_> = all.iter().take(examples).map(line).collect();
        show::table(out, &rows, &[])?;
        if all.len() > examples {
            writeln!(out, "  … and {} more", number(all.len() - examples))?;
        }
        writeln!(out)?;
    }
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    for (name, n) in r.not_run() {
        let place = [name, file(ds, n.instance())].into_iter().flatten().next();
        let reason = match (place, n.shape()) {
            // one line for all shapes with the same reason
            (_, Some(_)) => n.reason().to_owned(),
            (Some(place), None) => format!("{place}: {}", n.reason()),
            (None, None) => n.reason().to_owned(),
        };
        *reasons.entry(reason).or_default() += 1;
    }
    if !reasons.is_empty() {
        writeln!(out, "Not checked:")?;
        let mut rows: Vec<_> = reasons.into_iter().collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.1));
        let rows: Vec<_> = rows.into_iter().map(|(r, n)| vec![number(n), r]).collect();
        show::table(out, &rows[..rows.len().min(show::SHOWN)], &[0])?;
        show::more(out, rows.len())?;
        writeln!(out)?;
    }
    let mut files: Vec<_> = r.runs().iter().map(|r| r.file()).collect();
    files.sort_unstable();
    files.dedup();
    let used = format!("{} of {}", number(files.len()), r.shapes().files().len());
    let results = count(r.len(), "result", "results");
    writeln!(out, "{results}; {used} shape files are for these files")?;
    Ok(())
}

/// The report as JSON. It is written one result after the other: all of them as one value take several times the
/// memory of the report.
struct Document<'a> {
    ds: &'a Dataset,
    report: &'a Report,
}
/// An array whose items are only made when they are written.
struct Items<F>(F);
impl<F: Fn() -> I, I: Iterator<Item = Json>> Serialize for Items<F> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0())
    }
}
impl Serialize for Document<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let (ds, r) = (self.ds, self.report);
        let value = |v: &cimhare::query::Cell| crate::query::value(ds, Some(v));
        let result = |x: ValidationResult<'_>| {
            json!({
                "severity": x.severity().name(), "shape": x.shape().iri(), "shape_file": x.file().name(),
                "name": x.shape().name(), "message": x.message(), "constraint": x.constraint(),
                "expected": x.expected(), "object": x.object(ds), "class": x.class(), "property": x.property(),
                "value": x.value().map(value), "file": file(ds, x.instance()),
            })
        };
        let runs = r.runs().iter().map(|run| {
            let files: Vec<_> = run.instances().iter().map(|i| file(ds, Some(*i))).collect();
            json!({
                "shape_file": r.shapes().files()[run.file()].name(), "scope": run.scope().name(),
                "files": files, "results": run.results(),
            })
        });
        let not_run = r.not_run().map(|(name, n)| {
            json!({
                "shape_file": name, "shape": n.shape(), "file": file(ds, n.instance()), "reason": n.reason(),
            })
        });
        let mut all = s.serialize_map(None)?;
        all.serialize_entry("conforms", &r.conforms())?;
        all.serialize_entry("results", &Items(|| r.results().map(result)))?;
        all.serialize_entry("runs", &runs.collect::<Json>())?;
        all.serialize_entry("not_run", &not_run.collect::<Json>())?;
        all.end()
    }
}
