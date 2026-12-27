// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What a validation found.

use crate::shape::{Path as PropertyPath, Rule, Shape, ShapeId, local, shown};
use crate::{Severity, ShapeFile, ShapeInfo, Shapes, path_text};
use cimhare_io::WriteError;
use cimhare_query::Cell;
use cimhare_store::{Dataset, InstanceId};
use hashbrown::HashSet;
use oxrdf::Literal;
use std::io::{self, Write};
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Options of [`validate`](crate::validate).
#[derive(Clone, Default, Debug)]
pub struct ValidateOptions {
    /// Only these instances, as if the others were not loaded. `None` means all.
    pub instances: Option<Vec<InstanceId>>,
    /// On what all shapes run, whatever profile they are for: [`Scope::Instance`] for each instance by itself, or
    /// [`Scope::Together`]. `None` chooses for each shape file: see the [crate documentation](crate).
    pub scope: Option<Scope>,
    /// Number of threads; 0 means one per core.
    pub threads: usize,
    /// Longest time for each query in a shape, on what it runs on. `None` means no limit. A query that takes longer is
    /// in [`Report::not_run`].
    pub timeout: Option<Duration>,
    /// Leave out shapes that are less serious: they do not run, are not in the report, and do not matter for
    /// [`Report::conforms`]. Inside `sh:node`, `sh:not` and the like, all count. `None` means all.
    pub severity: Option<Severity>,
    /// Stop each shape after that many results, on all instances together. The first ones are in the report, and
    /// [`Report::not_run`] has the shapes with more. `None` means no limit.
    pub limit: Option<NonZeroUsize>,
}

/// What shapes ran on.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Scope {
    /// One instance.
    Instance,
    /// The instances of one operator that go together.
    Model,
    /// The model of several operators.
    Merged,
    /// All instances, as the caller chose.
    Together,
}
impl Scope {
    /// Its name in lower case.
    pub fn name(self) -> &'static str {
        match self {
            Scope::Instance => "instance",
            Scope::Model => "model",
            Scope::Merged => "merged",
            Scope::Together => "together",
        }
    }
}

/// One shape file on some instances.
#[derive(Clone, Debug)]
pub struct Run {
    pub(crate) file: usize,
    pub(crate) instances: Vec<InstanceId>,
    pub(crate) types: Vec<InstanceId>,
    pub(crate) scope: Scope,
    pub(crate) results: usize,
}
impl Run {
    /// The place of the file in [`Shapes::files`].
    pub fn file(&self) -> usize {
        self.file
    }
    /// What it ran on.
    pub fn instances(&self) -> &[InstanceId] {
        &self.instances
    }
    /// What these are.
    pub fn scope(&self) -> Scope {
        self.scope
    }
    /// Number of results.
    pub fn results(&self) -> usize {
        self.results
    }
}

/// Something that could not be checked.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NotRun {
    pub(crate) file: Option<usize>,
    pub(crate) shape: Option<String>,
    pub(crate) instance: Option<InstanceId>,
    pub(crate) reason: String,
}
impl NotRun {
    /// IRI of the shape. `None` for a whole file.
    pub fn shape(&self) -> Option<&str> {
        self.shape.as_deref()
    }
    /// The instance that is not checked, if it is about one.
    pub fn instance(&self) -> Option<InstanceId> {
        self.instance
    }
    /// Why.
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Found {
    pub run: usize,
    pub file: usize,
    pub shape: ShapeId,
    pub rule: usize,
    pub component: &'static str,
    pub focus: Cell,
    /// The datatype of the focus node, if it is not the one that such a value usually has.
    pub focus_datatype: Option<Box<str>>,
    pub class: Option<String>,
    pub value: Option<Cell>,
    /// The same of the value.
    pub datatype: Option<Box<str>>,
    pub property: Option<String>,
    pub count: Option<usize>,
    pub language: Option<String>,
    pub instance: Option<InstanceId>,
    /// Those that the shape does not have, in all languages.
    pub messages: Vec<Literal>,
}
/// What makes two results the same.
type Key = (
    usize,
    ShapeId,
    usize,
    &'static str,
    Cell,
    Option<Cell>,
    Option<String>,
    Vec<Literal>,
    [Option<Box<str>>; 2],
    Option<String>,
);
impl Found {
    pub fn key(&self) -> Key {
        let (focus, value) = (self.focus.clone(), self.value.clone());
        (
            self.run,
            self.shape,
            self.rule,
            self.component,
            focus,
            value,
            self.property.clone(),
            self.messages.clone(),
            [self.focus_datatype.clone(), self.datatype.clone()],
            self.language.clone(),
        )
    }
}

/// What a validation found.
#[derive(Clone, Debug)]
pub struct Report {
    shapes: Arc<Shapes>,
    found: Vec<Found>,
    runs: Vec<Run>,
    not_run: Vec<(Option<String>, NotRun)>,
}
impl Report {
    pub(crate) fn new(
        shapes: Arc<Shapes>,
        found: Vec<Found>,
        runs: Vec<Run>,
        not_run: Vec<NotRun>,
        severity: Option<&Severity>,
    ) -> Report {
        let name = |n: NotRun| (n.file.map(|f| shapes.files[f].name.clone()), n);
        let mut all: Vec<_> = not_run.into_iter().map(name).collect();
        // of the shapes, only those that would have run
        let used: HashSet<usize> = runs.iter().map(|r| r.file).collect();
        for (p, (file, of)) in shapes.problems.iter().zip(&shapes.problem_files) {
            let is_wanted = severity.is_none_or(|s| of.is_at_least(s));
            // a file that is not valid could have been for anything
            if is_wanted && file.is_none_or(|f| used.contains(&f)) {
                all.push((
                    Some(p.file.clone()),
                    NotRun {
                        file: None,
                        shape: p.shape.clone(),
                        instance: None,
                        reason: p.reason.clone(),
                    },
                ));
            }
        }
        Report {
            shapes: shapes.clone(),
            found,
            runs,
            not_run: all,
        }
    }
    /// The shapes.
    pub fn shapes(&self) -> &Arc<Shapes> {
        &self.shapes
    }
    /// Whether there are no results of any severity, as in the standard, and nothing that could not be checked. With
    /// [`ValidateOptions::severity`], only of those that are asked for.
    pub fn conforms(&self) -> bool {
        self.found.is_empty() && self.not_run.is_empty()
    }
    /// Number of results.
    pub fn len(&self) -> usize {
        self.found.len()
    }
    /// Whether there are no results.
    pub fn is_empty(&self) -> bool {
        self.found.is_empty()
    }
    /// What does not conform, in the order of the shape files.
    pub fn results(&self) -> impl ExactSizeIterator<Item = ValidationResult<'_>> {
        (0..self.found.len()).map(|n| self.result(n))
    }
    /// One result, by its place.
    ///
    /// # Panics
    /// If there are fewer.
    pub fn result(&self, n: usize) -> ValidationResult<'_> {
        ValidationResult {
            report: self,
            found: &self.found[n],
        }
    }
    /// The shape files that ran, and on what.
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }
    /// Writes it as an `sh:ValidationReport` in Turtle, for other tools. `sh:conforms` is [`Report::conforms`], so also
    /// `false` if something could not be checked: comments at the start say what.
    ///
    /// # Errors
    /// Of the output.
    pub fn to_turtle(&self, ds: &Dataset, out: &mut dyn Write) -> io::Result<()> {
        crate::turtle::write(self, ds, out)
    }
    /// Writes the same into a new file.
    ///
    /// # Errors
    /// If the file exists or cannot be written.
    pub fn write_turtle(&self, ds: &Dataset, path: &Path) -> Result<(), WriteError> {
        cimhare_io::create(path, |out| {
            self.to_turtle(ds, out).map_err(|source| WriteError::Io {
                path: path.display().to_string(),
                source,
            })
        })
    }
    /// What could not be checked, with the name of the shape file if it is about one.
    pub fn not_run(&self) -> impl ExactSizeIterator<Item = (Option<&str>, &NotRun)> {
        self.not_run.iter().map(|(f, n)| (f.as_deref(), n))
    }
}

/// Something that does not conform to a shape.
#[derive(Clone, Copy, Debug)]
pub struct ValidationResult<'r> {
    report: &'r Report,
    pub(crate) found: &'r Found,
}
impl<'r> ValidationResult<'r> {
    pub(crate) fn data(self) -> &'r Shape {
        &self.file().compiled.shapes[self.found.shape as usize]
    }
    /// What was checked: an object, or the model of a header, or a compound (`sh:focusNode`).
    pub fn focus(self) -> &'r Cell {
        &self.found.focus
    }
    /// The IRI of what was checked.
    pub fn object(self, ds: &Dataset) -> String {
        self.found.focus.text(ds)
    }
    /// Name of its class.
    pub fn class(self) -> Option<&'r str> {
        self.found.class.as_deref()
    }
    /// The property (`sh:resultPath`), as SPARQL writes paths: `Terminal.ConductingEquipment/rdf:type`. `None` for a
    /// shape about the object itself.
    pub fn property(self) -> Option<String> {
        match (&self.found.property, &self.data().path) {
            (Some(p), _) => Some(local(p).to_owned()),
            (None, Some(p)) => Some(path_text(p)),
            (None, None) => None,
        }
    }
    /// IRI of the property, if the path is no more than that.
    pub fn property_iri(self) -> Option<&'r str> {
        match (&self.found.property, &self.data().path) {
            (Some(p), _) => Some(p),
            (None, Some(PropertyPath::Property(p))) => crate::graph::iri(p).map(|n| n.as_str()),
            _ => None,
        }
    }
    /// The value that does not conform. `None` if it is about how many there are.
    pub fn value(self) -> Option<&'r Cell> {
        self.found.value.as_ref()
    }
    /// How serious it is.
    pub fn severity(self) -> &'r Severity {
        &self.data().severity
    }
    /// The message of the shape, or what the constraint expects if it has none.
    pub fn message(self) -> String {
        let own = shown(&self.found.messages);
        own.or_else(|| self.data().message.clone())
            .unwrap_or_else(|| self.expected())
    }
    /// What the constraint expects, with the limit that the message of the shape often leaves out.
    pub fn expected(self) -> String {
        let f = self.found;
        let shape = self.data();
        let rule = shape.rules.get(f.rule);
        let text = |t: &oxrdf::Term| match t {
            oxrdf::Term::NamedNode(n) => local(n.as_str()).to_owned(),
            oxrdf::Term::Literal(l) => l.value().to_owned(),
            t => t.to_string(),
        };
        let has = f.count.unwrap_or_default();
        use Rule as R;
        match rule {
            Some(R::MinCount(n)) => format!("at least {n} needed, has {has}"),
            Some(R::MaxCount(n)) => format!("at most {n} allowed, has {has}"),
            Some(R::Datatype(d)) => format!("must be a valid {}", local(d)),
            Some(R::NodeKind(k)) => {
                let all = [
                    (k.iri, "an IRI"),
                    (k.blank, "a node without an IRI"),
                    (k.literal, "a literal"),
                ];
                let all: Vec<_> = all.iter().filter(|x| x.0).map(|x| x.1).collect();
                format!("must be {}", all.join(" or "))
            }
            Some(R::Class(c)) => format!("must be a {}", text(c)),
            Some(R::In(all)) => {
                let mut all: Vec<_> = all.iter().map(text).collect();
                all.sort();
                let more = all.len().saturating_sub(10);
                all.truncate(10);
                let more = match more {
                    0 => String::new(),
                    n => format!(" and {n} more"),
                };
                format!("must be one of: {}{more}", all.join(", "))
            }
            Some(R::HasValue(x)) => format!("must have the value {}", text(x)),
            Some(R::MinInclusive(x)) => format!("must be at least {}", text(x)),
            Some(R::MinExclusive(x)) => format!("must be more than {}", text(x)),
            Some(R::MaxInclusive(x)) => format!("must be at most {}", text(x)),
            Some(R::MaxExclusive(x)) => format!("must be less than {}", text(x)),
            Some(R::MinLength(n)) => format!("must have at least {n} characters"),
            Some(R::MaxLength(n)) => format!("must have at most {n} characters"),
            Some(R::LessThan(p)) => format!("must be less than {}", text(p)),
            Some(R::LessThanOrEquals(p)) => format!("must be at most {}", text(p)),
            Some(R::Equals(p)) => format!("must have the same values as {}", text(p)),
            Some(R::Disjoint(p)) => format!("must not be a value of {} too", text(p)),
            Some(R::Pattern(p)) => match &p.flags[..] {
                "" => format!("must match {}", p.text),
                flags => format!("must match {} with the flags {flags}", p.text),
            },
            Some(R::LanguageIn(all)) => {
                format!("must be text with one of the languages: {}", all.join(", "))
            }
            Some(R::UniqueLang) => {
                let language = f.language.as_deref().unwrap_or_default();
                format!("at most one text in each language allowed, has more in {language}")
            }
            Some(R::And(_)) => "must conform to all shapes of a list".into(),
            Some(R::Or(_)) => "must conform to one of the shapes of a list".into(),
            Some(R::Xone(_)) => "must conform to exactly one of the shapes of a list".into(),
            Some(R::Not(_)) => "must not conform to a shape".into(),
            Some(R::Node(_)) => "must conform to another shape".into(),
            Some(R::Closed(_)) => "is not a property that the shape allows".into(),
            Some(R::Qualified { min, max, .. }) => match f.component {
                "QualifiedMinCount" => format!(
                    "at least {} needed that conform to a shape, has {has}",
                    min.unwrap_or_default()
                ),
                _ => format!(
                    "at most {} allowed that conform to a shape, has {has}",
                    max.unwrap_or_default()
                ),
            },
            Some(R::Sparql(_)) => "must not be a solution of the query of the shape".into(),
            Some(R::Property(_)) | None => "does not conform".into(),
        }
    }
    /// The constraint of SHACL: `MinCount`, `Datatype`, `In`, `SPARQL`…
    pub fn constraint(self) -> &'static str {
        self.found.component
    }
    /// The shape (`sh:sourceShape`).
    pub fn shape(self) -> ShapeInfo<'r> {
        ShapeInfo { shape: self.data() }
    }
    /// The file of the shape.
    pub fn file(self) -> &'r ShapeFile {
        &self.report.shapes.files[self.found.file]
    }
    /// The instance with the object: the one that was checked, or, of several, the one that defines it.
    pub fn instance(self) -> Option<InstanceId> {
        self.found.instance
    }
    /// The run that found it, by its place in [`Report::runs`].
    pub fn run(self) -> usize {
        self.found.run
    }
}
