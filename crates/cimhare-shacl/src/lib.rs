// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Checks a [`Dataset`] with SHACL shapes, without a copy of it as RDF.
//!
//! ```no_run
//! # fn f(ds: &cimhare_store::Dataset) -> Result<(), cimhare_shacl::ShapesError> {
//! use cimhare_io::Input;
//! use cimhare_shacl::{Shapes, ValidateOptions, validate};
//! use std::sync::Arc;
//!
//! let shapes = Arc::new(Shapes::load(&[Input::path("CGMES/SHACL")])?);
//! let report = validate(ds, &shapes, &ValidateOptions::default());
//! for r in report.results() {
//!     println!("{} {} {}", r.severity().name(), r.object(ds), r.message());
//! }
//! # Ok(()) }
//! ```
//!
//! # What runs on what
//!
//! The files of ENTSO-E are not one graph of shapes for one graph of data: what is mandatory in EQ is not in DY,
//! and a rule for one file is wrong for all files together. So each shape file is used by itself, on what it is
//! for, which its name and the headers of the instances say:
//!
//! - **One instance:** the shapes of a profile, on each instance with that profile. For equipment, the classes of
//!   referenced objects are looked up in all equipment and boundary files, and for `sh:class` in all files.
//! - **One operator's model:** `NotSolvedMAS`, and `SolvedMAS` if there is an SV. An EQ with its boundary, SSH,
//!   TP and SV, as the headers put them together. An SSH and the one that supersedes it make one model each.
//! - **Also the merged model:** `CrossProfile` and `InverseAssociation`. In it, each SSH is replaced by the one that
//!   supersedes it.
//!
//! [`Report::runs`] has what ran, and [`Report::not_run`] what could not. [`ValidateOptions::scope`] chooses
//! instead.
//!
//! # What it can check
//!
//! SHACL Core, `sh:sparql` with `SELECT`, and `sh:SPARQLTarget`. The tests are those of the W3C, but for constraint
//! components of one's own. Shapes with these, with JavaScript or with rules are in [`Report::not_run`]. `sh:class` accepts the subclasses of the profile set.
//! `sh:targetClass` selects them too, but not those that the shapes for the same profile list as targets of their
//! own: ENTSO-E's shapes for `RegulatingControl` are wrong for `TapChangerControl`, which has others.
//! For `sh:nodeKind`, text that is an IRI is both a literal and an IRI, as files write it either way.

mod check;
mod graph;
mod load;
mod plan;
mod report;
mod shape;
mod turtle;
#[cfg(test)]
mod w3c;

pub use load::{Kind, ShapeFile, ShapeInfo, ShapeProblem, Shapes, ShapesError};
pub use report::{NotRun, Report, Run, Scope, ValidateOptions, ValidationResult};
pub use shape::Severity;

use check::{Bound, Check, Known, Raw};
use cimhare_query::{Cell, Sees, Triples};
use cimhare_store::{Dataset, InstanceId, ObjectId};
use hashbrown::{HashMap, HashSet};
use oxrdf::Term;
use report::Found;
use shape::{Compiled, Path, ShapeId, Target};
use std::num::NonZeroUsize;
use std::sync::Arc;

/// Checks a dataset.
pub fn validate(ds: &Dataset, shapes: &Arc<Shapes>, options: &ValidateOptions) -> Report {
    validate_with(ds, shapes, options, &|| Triples::new(ds))
}
/// `triples` makes those of the dataset, for each thread.
fn validate_with<'d>(
    ds: &'d Dataset,
    shapes: &Arc<Shapes>,
    options: &ValidateOptions,
    triples: &(dyn Fn() -> Triples<'d> + Sync),
) -> Report {
    let everything: Vec<InstanceId> = match &options.instances {
        Some(all) => {
            let mut seen = HashSet::new();
            all.iter().copied().filter(|i| seen.insert(*i)).collect()
        }
        None => ds.instances().map(|i| i.id()).collect(),
    };
    let (mut runs, mut not_run) = plan::plan(ds, shapes, &everything, options.scope);
    drop_foreign(&triples(), shapes, &mut runs, &mut not_run);
    // an instance that nothing ran on would seem to conform
    let mut told: HashSet<InstanceId> = runs.iter().flat_map(|r| &r.instances).copied().collect();
    told.extend(not_run.iter().filter_map(|n| n.instance));
    let left = everything.iter().filter(|i| !told.contains(*i));
    not_run.extend(left.map(|i| NotRun {
        file: None,
        shape: None,
        instance: Some(*i),
        reason: "none of the shapes are for it".into(),
    }));
    if let Some(least) = &options.severity {
        // files in which no shape is serious enough
        not_run.retain(|n| {
            let of = n.file.map(|f| &shapes.files[f].compiled.severity);
            of.is_none_or(|s| s.as_ref().is_some_and(|s| s.is_at_least(least)))
        });
    }
    let threads = match options.threads {
        0 => std::thread::available_parallelism().map_or(1, usize::from),
        n => n,
    };
    let limit = options.limit.map(NonZeroUsize::get);
    let roots = |r: &Run| shapes.files[r.file].compiled.roots.len();
    let tasks: Vec<(usize, usize)> = (0..runs.len())
        .flat_map(|n| (0..roots(&runs[n])).map(move |root| (n, root)))
        .collect();
    // tasks next to each other use the same shapes and instances
    const TOGETHER: usize = 8;
    let budgets = check::Budgets::default();
    // only the queries need a large stack
    let has_queries = runs
        .iter()
        .any(|r| shapes.files[r.file].compiled.has_queries());
    let results = load::in_parallel_with(
        tasks.len().div_ceil(TOGETHER),
        threads,
        has_queries.then_some(cimhare_query::STACK),
        || (triples(), HashMap::new()),
        |(triples, bound), n| {
            let (mut out, mut failed) = (vec![], vec![]);
            let end = ((n + 1) * TOGETHER).min(tasks.len());
            for (run, root) in &tasks[n * TOGETHER..end] {
                let r = &runs[*run];
                let file = &shapes.files[r.file];
                let bound = bound
                    .entry(r.file)
                    .or_insert_with(|| Bound::new(&file.compiled, file.is_implicit(), triples));
                debug_assert!(*root < bound.roots());
                let (part, types) = (triples.part(&r.instances), triples.part(&r.types));
                let all = triples.part(&everything);
                let check = Check {
                    triples,
                    shapes: bound,
                    part: &part,
                    sees: Sees {
                        part: &part,
                        types: &types,
                        all: &all,
                    },
                    all: &all,
                    known: Known::default(),
                    severity: options.severity.as_ref(),
                    limit,
                    timeout: options.timeout,
                    run: *run,
                    budgets: &budgets,
                };
                let mut seen = HashSet::new();
                check.root(*root, &mut |raw| {
                    let shape = raw.shape;
                    if !check.is_open(shape) {
                        return;
                    }
                    let f = found(ds, triples, r, *run, raw);
                    if limit.is_some() {
                        if !seen.insert(f.key()) {
                            return;
                        }
                        check.known.count(shape);
                    }
                    out.push(f);
                });
                let label = |s: u32| file.compiled.shapes[s as usize].label.clone();
                failed.extend(check.known.failed().into_iter().map(|(s, reason)| NotRun {
                    file: Some(r.file),
                    shape: Some(label(s)),
                    instance: None,
                    reason,
                }));
            }
            (out, failed)
        },
    );
    // two shapes with targets can share one for a property
    let mut seen = HashSet::new();
    let mut all = vec![];
    let mut counts: HashMap<(usize, ShapeId), usize> = HashMap::new();
    for (found, failed) in results {
        for f in found {
            if !seen.insert(f.key()) {
                continue;
            }
            if let Some(limit) = limit {
                let n = counts.entry((f.file, f.shape)).or_default();
                *n += 1;
                if *n - 1 == limit {
                    let shapes = &shapes.files[f.file].compiled.shapes;
                    not_run.push(NotRun {
                        file: Some(f.file),
                        shape: Some(shapes[f.shape as usize].label.clone()),
                        instance: None,
                        reason: format!("stopped at the limit of {limit} results: there are more"),
                    });
                }
                if *n > limit {
                    continue;
                }
            }
            runs[f.run].results += 1;
            all.push(f);
        }
        for f in failed {
            if !not_run.contains(&f) {
                not_run.push(f);
            }
        }
    }
    let severity = options.severity.as_ref();
    Report::new(shapes.clone(), all, runs, not_run, severity)
}

fn found<'d>(ds: &Dataset, t: &Triples<'d>, r: &Run, run: usize, raw: Raw<'d>) -> Found {
    let focus = t.cell(&raw.focus);
    let instance = match (&r.instances[..], &focus) {
        ([one], _) => Some(*one),
        (all, Cell::Object(o)) => home(ds, *o, all),
        _ => None,
    };
    let value = raw.value.map(|v| (t.cell(&v), v));
    Found {
        run,
        file: r.file,
        shape: raw.shape,
        rule: raw.rule,
        component: raw.component,
        class: match &focus {
            Cell::Object(o) => ds
                .object_by_id(*o)
                .class()
                .map(|c| c.local_name().to_owned()),
            _ => None,
        },
        focus_datatype: turtle::datatype(t, &raw.focus, &focus),
        focus,
        datatype: value.as_ref().and_then(|(c, v)| turtle::datatype(t, v, c)),
        value: value.map(|v| v.0),
        property: raw.property.map(|p| t.text(&p)),
        count: raw.count,
        language: raw.language,
        messages: raw.messages,
        instance,
    }
}
/// The instance that defines an object, or the first one that says something about it.
fn home(ds: &Dataset, o: ObjectId, among: &[InstanceId]) -> Option<InstanceId> {
    let object = ds.object_by_id(o);
    let said: Vec<_> = object
        .fragments()
        .filter(|f| among.contains(&f.instance().id()))
        .collect();
    let defining = said.iter().find(|f| f.defines());
    defining.or(said.first()).map(|f| f.instance().id())
}

/// Leaves out shape files that are for another profile set: they would find nothing, and seem to pass.
fn drop_foreign(t: &Triples<'_>, shapes: &Shapes, runs: &mut Vec<Run>, not_run: &mut Vec<NotRun>) {
    let mut foreign = HashSet::new();
    for n in runs.iter().map(|r| r.file).collect::<HashSet<_>>() {
        let c = &shapes.files[n].compiled;
        if !c.roots.is_empty() && !knows_any(t, c) {
            foreign.insert(n);
        }
    }
    runs.retain(|r| !foreign.contains(&r.file));
    let mut foreign: Vec<_> = foreign.into_iter().collect();
    foreign.sort_unstable();
    not_run.extend(foreign.into_iter().map(|file| NotRun {
        file: Some(file),
        shape: None,
        instance: None,
        reason: "neither the profile set nor the data has any class or property that its shapes are for"
            .into(),
    }));
}
fn knows_any(t: &Triples<'_>, c: &Compiled) -> bool {
    let known = |x: &Term, is: &dyn Fn(&str) -> bool| graph::iri(x).is_some_and(|n| is(n.as_str()));
    // `rdf:type`, for all objects, says nothing about the profiles
    let general = |t: &&Target<Term>| match t {
        Target::SubjectsOf(p) | Target::ObjectsOf(p) => known(p, &|n| n == graph::TYPE),
        _ => false,
    };
    let all = c.roots.iter().flat_map(|r| &r.1);
    let mut all = all.filter(|t| !general(t)).peekable();
    all.peek().is_none()
        || all.any(|target| match target {
            Target::Class(c) => known(c, &|n| t.knows_class(n)),
            Target::SubjectsOf(p) | Target::ObjectsOf(p) => known(p, &|n| t.knows_property(n)),
            Target::Node(_) => true,
            Target::Select(q) => {
                let names = q.names();
                let any = |n: &&str| t.knows_class(n) || t.knows_property(n);
                names.is_empty() || names.iter().any(any)
            }
        })
}

/// A path as SPARQL writes it, with the last part of each IRI.
fn path_text(p: &Path<Term>) -> String {
    let inner = |p: &Path<Term>| match p {
        // ^a* is the same as (^a)*
        Path::Property(_) | Path::Inverse(_) => path_text(p),
        p => format!("({})", path_text(p)),
    };
    let join = |all: &[Path<Term>], with| all.iter().map(inner).collect::<Vec<_>>().join(with);
    match p {
        Path::Property(p) => match graph::iri(p) {
            Some(n) if n.as_str() == graph::TYPE => "rdf:type".into(),
            Some(n) => shape::local(n.as_str()).to_owned(),
            None => p.to_string(),
        },
        Path::Inverse(p) => format!("^{}", inner(p)),
        Path::Sequence(all) => join(all, "/"),
        Path::Alternative(all) => join(all, "|"),
        Path::ZeroOrMore(p) => format!("{}*", inner(p)),
        Path::OneOrMore(p) => format!("{}+", inner(p)),
        Path::ZeroOrOne(p) => format!("{}?", inner(p)),
    }
}
