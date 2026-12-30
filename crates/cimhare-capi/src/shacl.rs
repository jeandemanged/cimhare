// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! SHACL validation.

use crate::support::*;
use crate::*;
use cimhare::query::Cell;
use cimhare::shacl::{Report, Scope, Severity, Shapes, ShapesError, ValidateOptions, validate};
use cimhare::store::Dataset;
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::Arc;

/// SHACL shapes, for any number of datasets with any profiles.
pub struct cimhare_shapes {
    shapes: Arc<Shapes>,
}
/// What `cimhare_validate` found. Complete: it does not depend on later changes, except that its objects are ids.
pub struct cimhare_report {
    report: Report,
}

/// How many files and problems there are.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_shapes_info {
    /// Number of files, for `cimhare_shapes_file`.
    pub file_count: usize,
    /// Number of problems, for `cimhare_shapes_problem`.
    pub problem_count: usize,
}
/// A shape file with the files that it imports.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_shape_file {
    /// File name.
    pub name: cimhare_str,
    /// IRI of its version; `ptr` is NULL if it gives none.
    pub iri: cimhare_str,
    /// Keyword of the profile it is for, such as `SSH`; `ptr` is NULL if it is for all.
    pub profile: cimhare_str,
}
/// Something of a shape file that cannot be checked.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_shape_problem {
    /// File name.
    pub file: cimhare_str,
    /// IRI of the shape; `ptr` is NULL for the whole file.
    pub shape: cimhare_str,
    /// What is wrong.
    pub reason: cimhare_str,
}

/// On what shapes run.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_scope {
    /// Each shape file on what it is for, by its name and the headers of the instances.
    Auto = 0,
    /// All shapes on each instance by itself.
    Instance = 1,
    /// All shapes on all instances together.
    Together = 2,
}
/// The least serious shapes that run.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_severity {
    /// All.
    Info = 0,
    /// Those of `sh:Warning` and more serious ones.
    Warning = 1,
    /// Those of `sh:Violation`, and of severities that are not SHACL's own.
    Violation = 2,
}
/// Options of `cimhare_validate`. All zero is the default.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_validate_options {
    /// Only these instances, as if the others were not loaded; NULL means all.
    pub instances: *const u32,
    /// Number of `instances`.
    pub instance_count: usize,
    /// A `cimhare_scope`.
    pub scope: u32,
    /// Number of threads; 0 means one per core.
    pub threads: u32,
    /// Longest time in seconds for each query in a shape; 0 means no limit. A query that takes longer is among what could
    /// not be checked.
    pub timeout: f64,
    /// Stop each shape after that many results; 0 means no limit. Shapes with more are among what could not be checked.
    pub limit: u64,
    /// A `cimhare_severity`. Less serious shapes are left out, also for `conforms`.
    pub severity: u32,
}
/// Size of a report.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_report_info {
    /// Whether there are no results of any severity that was asked for, and nothing that could not be checked.
    pub conforms: bool,
    /// Number of results, for `cimhare_report_result`.
    pub result_count: usize,
    /// Number of runs, for `cimhare_report_run`.
    pub run_count: usize,
    /// Number of things that could not be checked, for `cimhare_report_not_run`.
    pub not_run_count: usize,
}
/// Something that does not conform to a shape.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_validation_result {
    /// What was checked: an `OBJECT`, or an `IRI` for the model of a header.
    pub object: cimhare_value,
    /// Name of its class; `ptr` is NULL for none.
    pub class_name: cimhare_str,
    /// The property, or the path as SPARQL writes it; `ptr` is NULL for a shape about the object itself.
    pub property: cimhare_str,
    /// IRI of the property; `ptr` is NULL for a longer path.
    pub property_iri: cimhare_str,
    /// The value that does not conform; `NONE` if it is about how many there are.
    pub value: cimhare_value,
    /// `Violation`, `Warning`, `Info`, or the IRI of another one.
    pub severity: cimhare_str,
    /// The message of the shape.
    pub message: cimhare_str,
    /// What the constraint expects, such as `at least 1 needed, has 0`.
    pub expected: cimhare_str,
    /// The constraint of SHACL, such as `MinCount`.
    pub constraint: cimhare_str,
    /// IRI of the shape.
    pub shape: cimhare_str,
    /// Its name, or the last part of its IRI.
    pub shape_name: cimhare_str,
    /// Name of the file with the shape.
    pub shape_file: cimhare_str,
    /// The instance with the object; `UINT32_MAX` if it is in none.
    pub instance: u32,
}
/// A shape file that ran on some instances.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_run {
    /// Name of the shape file.
    pub shape_file: cimhare_str,
    /// `instance`, `model` for the files of one operator, `merged` for the model of several, or `together`.
    pub scope: cimhare_str,
    /// What it ran on.
    pub instances: cimhare_ids,
    /// Number of results.
    pub result_count: usize,
}
/// Something that could not be checked.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_not_run {
    /// Name of the shape file; `ptr` is NULL if it is not about one.
    pub shape_file: cimhare_str,
    /// IRI of the shape; `ptr` is NULL if it is not about one.
    pub shape: cimhare_str,
    /// The instance that is not checked; `UINT32_MAX` if it is not about one.
    pub instance: u32,
    /// Why.
    pub reason: cimhare_str,
}

impl From<ShapesError> for Failure {
    fn from(e: ShapesError) -> Self {
        match e {
            ShapesError::Read(e) => ModelError::Read(e).into(),
            e => Failure {
                status: cimhare_status::ErrorFormat,
                message: e.to_string(),
            },
        }
    }
}
fn optional(s: Option<&str>) -> cimhare_str {
    s.map_or(cimhare_str::NONE, cimhare_str::of)
}
fn at<T>(found: Option<T>) -> Result<T, Failure> {
    found.ok_or_else(|| argument("there is nothing with this number"))
}
fn cell(keep: &mut Keep, ds: &Dataset, c: &Cell) -> cimhare_value {
    let mut v = cimhare_value::NONE;
    let kind = match c {
        Cell::Object(o) => {
            v.object = o.index() as u32;
            cimhare_type::Object
        }
        Cell::Float(x) => {
            v.number = *x;
            cimhare_type::Float
        }
        Cell::Integer(x) => {
            v.integer = *x;
            cimhare_type::Integer
        }
        Cell::Boolean(x) => {
            v.boolean = *x;
            cimhare_type::Boolean
        }
        Cell::LangText { language, .. } => {
            v.language = keep.text(language);
            cimhare_type::Text
        }
        Cell::Literal(l) => {
            v.object = l.index();
            cimhare_type::Enumeration
        }
        Cell::Iri(_) | Cell::Blank(_) => cimhare_type::Iri,
        _ => cimhare_type::Text,
    };
    v.value_type = kind as u32;
    if v.text.ptr.is_null() && !matches!(c, Cell::Float(_) | Cell::Integer(_) | Cell::Boolean(_)) {
        v.text = match c {
            Cell::LangText { text, .. } => keep.text(text),
            c => keep.text(&c.text(ds)),
        };
    }
    v
}

/// Reads SHACL files in Turtle, also from directories and zips. Free the shapes with `cimhare_shapes_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_shapes_load(
    files: *const cimhare_input,
    file_count: usize,
    out: *mut *mut cimhare_shapes,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (inputs, out) = unsafe { (inputs(files, file_count)?, result(out)?) };
        let shapes = Arc::new(Shapes::load(&inputs)?);
        out.write(Box::into_raw(Box::new(cimhare_shapes { shapes })));
        Ok(())
    })
}
/// The numbers of files and problems.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_shapes_describe(
    shapes: *const cimhare_shapes,
    out: *mut cimhare_shapes_info,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (s, out) = unsafe { (get(shapes)?, result(out)?) };
        out.write(cimhare_shapes_info {
            file_count: s.shapes.files().len(),
            problem_count: s.shapes.problems().len(),
        });
        Ok(())
    })
}
/// A shape file, by number. Files that others import are not listed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_shapes_file(
    shapes: *const cimhare_shapes,
    index: usize,
    out: *mut cimhare_shape_file,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (s, out) = unsafe { (get(shapes)?, result(out)?) };
        let f = at(s.shapes.files().get(index))?;
        out.write(cimhare_shape_file {
            name: cimhare_str::of(f.name()),
            iri: optional(f.iri()),
            profile: optional(f.keyword()),
        });
        Ok(())
    })
}
/// A problem, by number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_shapes_problem(
    shapes: *const cimhare_shapes,
    index: usize,
    out: *mut cimhare_shape_problem,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (s, out) = unsafe { (get(shapes)?, result(out)?) };
        let p = at(s.shapes.problems().get(index))?;
        out.write(cimhare_shape_problem {
            file: cimhare_str::of(&p.file),
            shape: optional(p.shape.as_deref()),
            reason: cimhare_str::of(&p.reason),
        });
        Ok(())
    })
}
/// Frees shapes. Reports stay valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_shapes_free(shapes: *mut cimhare_shapes) {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { free(shapes) }
}

/// Checks a dataset with shapes. `options` can be NULL. Free the report with `cimhare_report_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_validate(
    dataset: *const cimhare_dataset,
    shapes: *const cimhare_shapes,
    options: *const cimhare_validate_options,
    out: *mut *mut cimhare_report,
) -> cimhare_status {
    const AUTO: u32 = cimhare_scope::Auto as u32;
    const INSTANCE: u32 = cimhare_scope::Instance as u32;
    const TOGETHER: u32 = cimhare_scope::Together as u32;
    const INFO: u32 = cimhare_severity::Info as u32;
    const WARNING: u32 = cimhare_severity::Warning as u32;
    const VIOLATION: u32 = cimhare_severity::Violation as u32;
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, s, o, out) =
            unsafe { (get(dataset)?, get(shapes)?, options.as_ref(), result(out)?) };
        d.with(|ds| {
            let mut options = ValidateOptions::default();
            if let Some(o) = o {
                if !o.instances.is_null() {
                    // SAFETY: as above
                    let all = unsafe { slice(o.instances, o.instance_count)? };
                    let ids = all.iter().map(|i| instance_id(ds, *i));
                    options.instances = Some(ids.collect::<Result<_, _>>()?);
                }
                options.scope = match o.scope {
                    AUTO => None,
                    INSTANCE => Some(Scope::Instance),
                    TOGETHER => Some(Scope::Together),
                    _ => return Err(argument("there is no such scope")),
                };
                options.threads = o.threads as usize;
                options.timeout = crate::query::time_limit(o.timeout)?;
                options.limit = NonZeroUsize::new(usize::try_from(o.limit).unwrap_or(usize::MAX));
                options.severity = match o.severity {
                    INFO => None,
                    WARNING => Some(Severity::Warning),
                    VIOLATION => Some(Severity::Violation),
                    _ => return Err(argument("there is no such severity")),
                };
            }
            let report = validate(ds, &s.shapes, &options);
            out.write(Box::into_raw(Box::new(cimhare_report { report })));
            Ok(())
        })
    })
}
/// The size of a report, and whether the dataset conforms.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_report_describe(
    report: *const cimhare_report,
    out: *mut cimhare_report_info,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (r, out) = unsafe { (&get(report)?.report, result(out)?) };
        out.write(cimhare_report_info {
            conforms: r.conforms(),
            result_count: r.len(),
            run_count: r.runs().len(),
            not_run_count: r.not_run().len(),
        });
        Ok(())
    })
}
/// A result, by number. `dataset` is the one that was checked.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_report_result(
    dataset: *const cimhare_dataset,
    report: *const cimhare_report,
    index: usize,
    out: *mut cimhare_validation_result,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, r, out) = unsafe { (get(dataset)?, &get(report)?.report, result(out)?) };
        at((index < r.len()).then_some(()))?;
        let x = r.result(index);
        d.with(|ds| {
            let property = x.property();
            out.write(cimhare_validation_result {
                object: cell(keep, ds, x.focus()),
                class_name: optional(x.class()),
                property: property.map_or(cimhare_str::NONE, |p| keep.text(&p)),
                property_iri: optional(x.property_iri()),
                value: x.value().map_or(cimhare_value::NONE, |v| cell(keep, ds, v)),
                severity: cimhare_str::of(x.severity().name()),
                message: keep.text(&x.message()),
                expected: keep.text(&x.expected()),
                constraint: cimhare_str::of(x.constraint()),
                shape: cimhare_str::of(x.shape().iri()),
                shape_name: cimhare_str::of(x.shape().name()),
                shape_file: cimhare_str::of(x.file().name()),
                instance: x.instance().map_or(NO_ID, |i| i.index() as u32),
            });
            Ok(())
        })
    })
}
/// A run, by number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_report_run(
    report: *const cimhare_report,
    index: usize,
    out: *mut cimhare_run,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (r, out) = unsafe { (&get(report)?.report, result(out)?) };
        let run = at(r.runs().get(index))?;
        let instances = run.instances().iter().map(|i| i.index() as u32);
        out.write(cimhare_run {
            shape_file: cimhare_str::of(r.shapes().files()[run.file()].name()),
            scope: cimhare_str::of(run.scope().name()),
            instances: keep.ids(instances.collect()),
            result_count: run.results(),
        });
        Ok(())
    })
}
/// Something that could not be checked, by number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_report_not_run(
    report: *const cimhare_report,
    index: usize,
    out: *mut cimhare_not_run,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (r, out) = unsafe { (&get(report)?.report, result(out)?) };
        let (file, n) = at(r.not_run().nth(index))?;
        out.write(cimhare_not_run {
            shape_file: optional(file),
            shape: optional(n.shape()),
            instance: n.instance().map_or(NO_ID, |i| i.index() as u32),
            reason: cimhare_str::of(n.reason()),
        });
        Ok(())
    })
}
/// Writes a report as an `sh:ValidationReport` in Turtle, into a new file. `dataset` is the one that was checked.
/// `sh:conforms` is also false if something could not be checked: comments at the start say what.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_report_write_turtle(
    dataset: *const cimhare_dataset,
    report: *const cimhare_report,
    path: cimhare_str,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, r, path) = unsafe { (get(dataset)?, &get(report)?.report, text(path)?) };
        d.with(|ds| {
            let done = r.write_turtle(ds, Path::new(path));
            Ok(done.map_err(cimhare::binding::ModelError::from)?)
        })
    })
}
/// Frees a report.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_report_free(report: *mut cimhare_report) {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { free(report) }
}
