// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! C ABI of cimhare. The rules that hold for all functions are at the top of `include/cimhare.h`,
//! which is generated from this file.

// what callers must do is in the header, once for all functions
#![allow(clippy::missing_safety_doc, non_camel_case_types)]

mod files;
mod journal;
mod model;
mod query;
mod shacl;
mod support;
mod typed;
pub use files::*;
pub use journal::*;
pub use model::*;
pub use query::*;
pub use shacl::*;
pub use typed::*;

use cimhare::binding::{self, Change, Model, ModelError, NewValue};
use cimhare::meta::{Datatype, Primitive, ProfileSet, PropertyId};
use cimhare::store::{DeleteMode, ObjectId};
use cimhare::{columns, io, names};
use std::collections::HashMap;
use std::ffi::c_char;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use support::*;

/// Changes with every incompatible change. Compare it with `cimhare_abi_version()` at load.
pub const CIMHARE_ABI_VERSION: u32 = 0;

/// Version of the library in use.
#[unsafe(no_mangle)]
pub extern "C" fn cimhare_abi_version() -> u32 {
    CIMHARE_ABI_VERSION
}

/// Result of a call.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_status {
    /// Success.
    Ok = 0,
    /// Wrong argument, such as NULL, text that is not UTF-8, or an id that does not exist.
    ErrorArgument = 1,
    /// Nothing has the given name. Not used for missing values.
    ErrorNotFound = 2,
    /// A file cannot be opened, read or written, or exists already.
    ErrorIo = 3,
    /// The content of a file is wrong, or cannot be written in the format.
    ErrorFormat = 4,
    /// A change is refused.
    ErrorEdit = 5,
    /// A mistake in cimhare. The handles in use should be freed.
    ErrorInternal = 6,
    /// A query is not valid or not supported, or its evaluation failed.
    ErrorQuery = 7,
    /// A query took too long.
    ErrorTimeout = 8,
}

/// Text: `len` bytes of UTF-8.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_str {
    /// NULL if there is no text, which is not the same as empty text.
    pub ptr: *const c_char,
    /// Number of bytes.
    pub len: usize,
}
/// Several numbers, such as object ids.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_ids {
    /// NULL if `len` is 0.
    pub ptr: *const u32,
    /// Number of ids.
    pub len: usize,
}

/// Several texts.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_strs {
    /// NULL if `len` is 0.
    pub ptr: *const cimhare_str,
    /// Number of texts.
    pub len: usize,
}

/// Imported profiles. Immutable.
pub struct cimhare_profiles {
    set: Arc<ProfileSet>,
    /// Repairs made by the import, for `cimhare_profiles_describe`.
    diagnostics: Vec<String>,
}
/// A model in memory.
pub struct cimhare_dataset {
    model: Arc<Model>,
}
/// Changes that are applied together.
pub struct cimhare_edit {
    model: Arc<Model>,
    changes: Mutex<Vec<Change>>,
    message: Mutex<Option<String>>,
}
/// Columns of values.
pub struct cimhare_table {
    columns: Vec<Held>,
}

/// Why the last call on this thread failed. Does not count as a call itself.
#[unsafe(no_mangle)]
pub extern "C" fn cimhare_last_error() -> cimhare_str {
    let found = LAST_ERROR.try_with(|e| cimhare_str::of(&e.borrow()));
    found.unwrap_or(cimhare_str::NONE)
}

// --- profiles

/// Imports RDFS files, or all `.rdf` files of directories, as one profile set. `name` is only a label
/// for messages; if its `ptr` is NULL, it is the first path.
///
/// With `cache`, the result is kept in the cache directory of the user, keyed by the content of the
/// files and the version of cimhare.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_profiles_load(
    name: cimhare_str,
    paths: *const cimhare_str,
    path_count: usize,
    cache: bool,
    out: *mut *mut cimhare_profiles,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (name, paths, out) = unsafe {
            (
                optional_text(name)?,
                texts(paths, path_count)?,
                result(out)?,
            )
        };
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        if paths.is_empty() {
            return Err(argument("no path given"));
        }
        let (set, found) = binding::load_profiles(name, &paths, cache)?;
        let diagnostics = found.iter().map(ToString::to_string).collect();
        out.write(Box::into_raw(Box::new(cimhare_profiles {
            set,
            diagnostics,
        })));
        Ok(())
    })
}
/// What a profile set is.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_profiles_info {
    /// Name given to `cimhare_profiles_load`, or the first path.
    pub name: cimhare_str,
    /// Quirks of the RDFS files that were repaired. Empty for a handle from `cimhare_dataset_profiles`.
    pub diagnostics: cimhare_strs,
}
/// Describes a profile set.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_profiles_describe(
    profiles: *const cimhare_profiles,
    out: *mut cimhare_profiles_info,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, out) = unsafe { (get(profiles)?, result(out)?) };
        out.write(cimhare_profiles_info {
            name: keep.text(p.set.name()),
            diagnostics: keep.owned_strs(p.diagnostics.clone()),
        });
        Ok(())
    })
}
/// Whether two handles are of the same profile set, so that ids of one are valid for the other. Tells
/// which one a dataset uses, after a read with several.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_profiles_same(
    a: *const cimhare_profiles,
    b: *const cimhare_profiles,
    out: *mut bool,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (a, b, out) = unsafe { (get(a)?, get(b)?, result(out)?) };
        out.write(Arc::ptr_eq(&a.set, &b.set));
        Ok(())
    })
}
/// Frees the handle. Datasets that use the profiles stay valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_profiles_free(profiles: *mut cimhare_profiles) {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { free(profiles) }
}
/// Finds a class by local name, or by IRI if several have the same local name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_class(
    profiles: *const cimhare_profiles,
    name: cimhare_str,
    out: *mut u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, name, out) = unsafe { (get(profiles)?, text(name)?, result(out)?) };
        out.write(names::class(&p.set, name)?.id().index());
        Ok(())
    })
}
/// Finds a property of a class, also an inherited one, by short name (`r`), qualified name
/// (`ACLineSegment.r`) or IRI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_property(
    profiles: *const cimhare_profiles,
    class_id: u32,
    name: cimhare_str,
    out: *mut u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, name, out) = unsafe { (get(profiles)?, text(name)?, result(out)?) };
        let class = p.set.class(to_class(&p.set, class_id)?);
        out.write(number(&p.set, names::property(class, name)?));
        Ok(())
    })
}

/// A class.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_class_info {
    /// Full IRI.
    pub iri: cimhare_str,
    /// Local name.
    pub name: cimhare_str,
    /// HTML. `ptr` is NULL if there is none.
    pub documentation: cimhare_str,
    /// All superclasses, nearest first.
    pub superclasses: cimhare_ids,
    /// Attributes and association ends, with inherited ones.
    pub properties: cimhare_ids,
    /// Whether it is a type of values and not of objects.
    pub is_compound: bool,
    /// All subclasses, at any depth.
    pub subclasses: cimhare_ids,
    /// Attributes and association ends it declares itself.
    pub own_properties: cimhare_ids,
    /// Profiles that mention it, see `cimhare_profile_describe`.
    pub profiles: cimhare_ids,
    /// Stereotypes that cimhare does not interpret, such as `European`.
    pub stereotypes: cimhare_strs,
    /// The superclasses one level up.
    pub direct_superclasses: cimhare_ids,
    /// The subclasses one level down.
    pub direct_subclasses: cimhare_ids,
}
/// Type of an attribute, a value or a column.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_type {
    /// No value.
    None = 0,
    /// `double`.
    Float = 1,
    /// `int64_t`.
    Integer = 2,
    /// `bool`.
    Boolean = 3,
    /// Text. Also dates, durations and `xsd:anyURI`.
    Text = 4,
    /// Local name of a literal, such as `PhaseCode.ABC`.
    Enumeration = 5,
    /// Reference to an object.
    Object = 6,
    /// A value with parts. Read the parts with paths, see `cimhare_table_new`.
    Compound = 7,
    /// Text that is not valid for the type of the attribute.
    Invalid = 8,
    /// IRI of something that is not an object, or `_:` and a label for something without one. In results
    /// of queries, and what the profiles do not declare.
    Iri = 9,
}
/// An attribute or association end.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_property_info {
    /// Full IRI.
    pub iri: cimhare_str,
    /// Short name.
    pub name: cimhare_str,
    /// HTML. `ptr` is NULL if there is none.
    pub documentation: cimhare_str,
    /// Type of the values.
    pub value_type: cimhare_type,
    /// Target class of an association, or class of a compound; otherwise `UINT32_MAX`.
    pub class_id: u32,
    /// Whether an object can have several targets.
    pub is_many: bool,
    /// False for the end of an association that files do not write.
    pub is_exchanged: bool,
    /// Primitive (`Float`, `DateTime`), or name of the enumeration, compound or target class.
    pub type_name: cimhare_str,
    /// Class that declares it.
    pub declaring_class: u32,
    /// Enumeration of its values, see `cimhare_enumeration_describe`; otherwise `UINT32_MAX`.
    pub enumeration: u32,
    /// Other end of an association; otherwise `UINT32_MAX`.
    pub inverse: u32,
    /// Such as `kV`; `ptr` is NULL if the profiles fix none.
    pub unit: cimhare_str,
    /// Profiles that include it.
    pub profiles: cimhare_ids,
    /// Stereotypes that cimhare does not interpret.
    pub stereotypes: cimhare_strs,
}
/// Number of classes. Their ids are `0` to the number minus 1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_class_count(profiles: *const cimhare_profiles) -> u32 {
    // SAFETY: the caller follows the rules at the top of the header
    let found = unsafe { get(profiles) };
    found.map_or(0, |p| p.set.classes().len() as u32)
}
/// Describes a class.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_class_describe(
    profiles: *const cimhare_profiles,
    class_id: u32,
    out: *mut cimhare_class_info,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, out) = unsafe { (get(profiles)?, result(out)?) };
        let c = p.set.class(to_class(&p.set, class_id)?);
        let supers = c.ancestors().map(|c| c.id().index()).collect();
        let direct_supers = c.superclasses().map(|c| c.id().index()).collect();
        let properties = names::properties(c).map(|x| number(&p.set, x.0)).collect();
        let subclasses = c.descendants().map(|c| c.id().index()).collect();
        let direct_subclasses = names::subclasses(c).map(|c| c.id().index()).collect();
        let own = names::own_properties(c)
            .map(|x| number(&p.set, x))
            .collect();
        let profiles = p.set.profiles().filter(|f| f.class_usage(c.id()).is_some());
        out.write(cimhare_class_info {
            iri: cimhare_str::of(c.iri()),
            name: cimhare_str::of(c.local_name()),
            documentation: c.documentation().map_or(cimhare_str::NONE, cimhare_str::of),
            superclasses: keep.ids(supers),
            properties: keep.ids(properties),
            is_compound: c.is_compound(),
            subclasses: keep.ids(subclasses),
            own_properties: keep.ids(own),
            profiles: keep.ids(profiles.map(|f| f.id().index()).collect()),
            stereotypes: keep.strs(c.stereotypes()),
            direct_superclasses: keep.ids(direct_supers),
            direct_subclasses: keep.ids(direct_subclasses),
        });
        Ok(())
    })
}
/// Describes a property.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_property_describe(
    profiles: *const cimhare_profiles,
    property: u32,
    out: *mut cimhare_property_info,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (p, out) = unsafe { (get(profiles)?, result(out)?) };
        let (set, property) = (&p.set, property_id(&p.set, property)?);
        let iri = names::iri(set, property);
        let included = set
            .profiles()
            .filter(|f| f.multiplicity(property).is_some());
        let mut info = cimhare_property_info {
            iri: cimhare_str::of(iri),
            name: cimhare_str::of(names::short(iri)),
            documentation: cimhare_str::NONE,
            value_type: cimhare_type::Object,
            class_id: NO_ID,
            is_many: false,
            is_exchanged: true,
            type_name: keep.text(&names::type_name(set, property)),
            declaring_class: names::declaring_class(set, property).id().index(),
            enumeration: NO_ID,
            inverse: NO_ID,
            unit: binding::unit(set, property).map_or(cimhare_str::NONE, |u| keep.text(&u)),
            profiles: keep.ids(included.map(|f| f.id().index()).collect()),
            stereotypes: keep.strs(names::stereotypes(set, property).into_iter()),
        };
        let documentation = match property {
            PropertyId::End(e) => {
                info.class_id = set.end(e).target_class().id().index();
                info.is_many = names::is_many(set, e);
                info.is_exchanged = set.end(e).is_exchanged();
                info.inverse = number(set, PropertyId::End(set.end(e).opposite().id()));
                set.end(e).documentation()
            }
            PropertyId::Attribute(a) => {
                let a = set.attribute(a);
                info.value_type = match a.datatype() {
                    Datatype::Primitive(Primitive::Float | Primitive::Decimal) => {
                        cimhare_type::Float
                    }
                    Datatype::Primitive(Primitive::Integer) => cimhare_type::Integer,
                    Datatype::Primitive(Primitive::Boolean) => cimhare_type::Boolean,
                    Datatype::Primitive(_) => cimhare_type::Text,
                    Datatype::Enumeration(e) => {
                        info.enumeration = e.index();
                        cimhare_type::Enumeration
                    }
                    Datatype::Compound(c) => {
                        info.class_id = c.index();
                        cimhare_type::Compound
                    }
                };
                a.documentation()
            }
        };
        info.documentation = documentation.map_or(cimhare_str::NONE, cimhare_str::of);
        out.write(info);
        Ok(())
    })
}

// --- reading and writing files

/// Options of `cimhare_read`, `cimhare_dataset_add` and `cimhare_apply`. Fill with zeros for the defaults.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_read_options {
    /// Number of threads; 0 means one per core.
    pub threads: u32,
    /// Whether the first mistake in a file is an error. Otherwise it is repaired, with a warning.
    pub strict: bool,
    /// For `cimhare_dataset_add`: the new files are one commit, which `cimhare_undo` removes, if a
    /// checkpoint is held.
    pub record: bool,
    /// Whether to apply difference models that do not fit the model as far as they can be. Otherwise
    /// they are an error, see `cimhare_difference_conflicts`.
    pub ignore_conflicts: bool,
    /// Wrong namespaces, with the right ones to read instead.
    pub namespace_aliases: *const cimhare_alias,
    /// Number of `namespace_aliases`.
    pub namespace_alias_count: usize,
    /// The files that difference models change: names, or model ids. By default, those of the models that
    /// they supersede.
    pub to: *const cimhare_str,
    /// Number of `to`.
    pub to_count: usize,
    /// Message of the commit, for `cimhare_dataset_add` and `cimhare_apply`; can be NULL.
    pub message: cimhare_str,
}
/// A namespace that files use by mistake.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_alias {
    /// As in the files.
    pub wrong: cimhare_str,
    /// What it should be.
    pub right: cimhare_str,
}
/// Something to read: a file, a zip or a directory, or the content of a file.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_input {
    /// The path. With `data`, a name for messages, whose extension, if any, helps to find the format.
    pub name: cimhare_str,
    /// Content of a model file or a zip, which is copied; NULL to read the path.
    pub data: *const u8,
    /// Number of bytes of `data`.
    pub size: usize,
}
/// Reads files, zips and directories into one dataset. If several profile sets are given, the headers
/// decide which one is used. Difference models among them are applied to the others, see `cimhare_apply`.
/// `options` can be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_read(
    profiles: *const *const cimhare_profiles,
    profiles_count: usize,
    inputs: *const cimhare_input,
    input_count: usize,
    options: *const cimhare_read_options,
    out: *mut *mut cimhare_dataset,
) -> cimhare_status {
    call(|_| {
        support::no_misfits();
        // SAFETY: the caller follows the rules at the top of the header
        let (sets, all_inputs, options, out) = unsafe {
            (
                slice(profiles, profiles_count)?,
                support::inputs(inputs, input_count)?,
                read_options(options)?,
                result(out)?,
            )
        };
        let mut all = vec![];
        for p in sets {
            // SAFETY: the caller follows the rules at the top of the header
            all.push(Arc::clone(unsafe { &get(*p)?.set }));
        }
        let model = Arc::new(Model::read(&all, &all_inputs, &options)?);
        out.write(Box::into_raw(Box::new(cimhare_dataset { model })));
        Ok(())
    })
}
/// Adds files to a dataset, and applies difference models. If it fails, the dataset is unchanged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_dataset_add(
    dataset: *mut cimhare_dataset,
    inputs: *const cimhare_input,
    input_count: usize,
    options: *const cimhare_read_options,
) -> cimhare_status {
    call(|_| {
        support::no_misfits();
        // SAFETY: the caller follows the rules at the top of the header
        let (d, inputs, options) = unsafe {
            (
                get(dataset)?,
                support::inputs(inputs, input_count)?,
                read_options(options)?,
            )
        };
        Ok(d.model.add(&inputs, &options)?)
    })
}
/// Frees a dataset.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_dataset_free(dataset: *mut cimhare_dataset) {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { free(dataset) }
}
/// The profiles of a dataset, as a new handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_dataset_profiles(
    dataset: *const cimhare_dataset,
    out: *mut *mut cimhare_profiles,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        let set = d.model.with(|ds, _| Arc::clone(ds.profile_set()))?;
        let diagnostics = vec![];
        out.write(Box::into_raw(Box::new(cimhare_profiles {
            set,
            diagnostics,
        })));
        Ok(())
    })
}
/// Something that was repaired or looked odd.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_warning {
    /// Such as `InvalidValue`.
    pub kind: cimhare_str,
    /// File name.
    pub file: cimhare_str,
    /// Explanation for the user.
    pub message: cimhare_str,
    /// How often it occurs in the file.
    pub count: usize,
    /// 0 if it is not about a line.
    pub line: u32,
}
/// Number of warnings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_warning_count(dataset: *const cimhare_dataset) -> usize {
    // SAFETY: the caller follows the rules at the top of the header
    let found = unsafe { get(dataset) };
    let count = |d: &cimhare_dataset| d.model.with(|_, w| w.len()).unwrap_or(0);
    found.map_or(0, count)
}
/// One warning.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_warning_get(
    dataset: *const cimhare_dataset,
    index: usize,
    out: *mut cimhare_warning,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        let found = d.model.with(|_, w| w.get(index).cloned())?;
        let w = found.ok_or_else(|| argument("there is no warning with this number"))?;
        out.write(cimhare_warning {
            kind: keep.text(&w.kind),
            file: keep.text(&w.file),
            message: keep.text(&w.message),
            count: w.count,
            line: w.line,
        });
        Ok(())
    })
}
/// Writes one file per instance into a directory, or into a zip if `path` ends in `.zip`. Existing
/// files are never overwritten. `canonical` gives the same bytes for the same content.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_write(
    dataset: *const cimhare_dataset,
    path: cimhare_str,
    canonical: bool,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, path) = unsafe { (get(dataset)?, text(path)?) };
        let options = io::WriteOptions {
            style: match canonical {
                true => io::Style::Canonical,
                false => io::Style::Source,
            },
            ..io::WriteOptions::default()
        };
        d.model.write(Path::new(path), &options)?;
        Ok(())
    })
}
/// Which files get a new header when written.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_headers {
    /// Those changed since they were read or last written.
    Auto = 0,
    /// All files written.
    New = 1,
    /// None: headers are written as they are.
    Keep = 2,
}
/// What to do with references that neither their file nor a file it depends on defines.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_check {
    /// Write, and report them.
    Warn = 0,
    /// Write nothing: `CIMHARE_STATUS_ERROR_FORMAT`, with the references in the report.
    Fail = 1,
    /// Do not check.
    Off = 2,
}
/// A file format for writing.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_format {
    /// CIM/XML, `.xml`.
    CimXml = 0,
    /// Turtle, `.ttl`.
    Turtle = 1,
    /// TriG, `.trig`: one named graph per file.
    Trig = 2,
    /// The binary format of cimhare, `.chb`: the whole dataset in one file, for caching. Only cimhare
    /// reads it, with the same profiles. Headers stay as they are, the other options do not apply,
    /// and the report lists no files. A path ending in `.chb` gives it whatever the format.
    Binary = 3,
}
/// Options of `cimhare_write_files`. Fill with zeros for the defaults.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_write_options {
    /// The same bytes for the same content.
    pub canonical: bool,
    /// A `cimhare_headers`.
    pub headers: u32,
    /// A `cimhare_check`.
    pub check: u32,
    /// Only these instances; all if `instance_count` is 0 and `instances` NULL.
    pub instances: *const u32,
    /// Number of `instances`.
    pub instance_count: usize,
    /// Only instances with a profile of these keywords, such as `SSH`; all if 0.
    pub profiles: *const cimhare_str,
    /// Number of `profiles`.
    pub profile_count: usize,
    /// A `cimhare_format`.
    pub format: u32,
}
/// A reference that neither its file nor a file it depends on defines.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_missing {
    /// The file.
    pub instance: u32,
    /// The object that refers.
    pub object: u32,
    /// The property.
    pub property: u32,
    /// The object referred to.
    pub target: u32,
}
/// What a write did. Valid until the next call on this thread.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_write_report {
    /// Number of files written.
    pub file_count: usize,
    /// References that the files written and their dependencies do not define.
    pub missing: *const cimhare_missing,
    /// Number of `missing`.
    pub missing_count: usize,
    /// Files not written that name a model by an id it no longer has.
    pub stale: cimhare_ids,
    /// The files written, in the order of the instances.
    pub files: *const cimhare_written,
    /// Model ids that files written depend on but no loaded file has. References that could be in them
    /// are not reported.
    pub not_loaded: cimhare_strs,
}
/// One file that a write made.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_written {
    /// The file of the dataset.
    pub instance: u32,
    /// Name of the file written, in the directory or zip.
    pub name: cimhare_str,
    /// Model id written; `ptr` is NULL without a header.
    pub id: cimhare_str,
    /// The model id it replaces, if it got a new header; otherwise `ptr` is NULL.
    pub supersedes: cimhare_str,
    /// Whether it got a new header.
    pub new_header: bool,
}
/// Writes one Arrow IPC file per class with objects into a directory, made if needed:
/// `ACLineSegment.arrow`, … with one row per object, for analysis; it cannot be read back. Existing
/// files are not overwritten. `files`, if not NULL, gets the paths written, sorted.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_write_arrow(
    dataset: *const cimhare_dataset,
    path: cimhare_str,
    files: *mut cimhare_strs,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, path) = unsafe { (get(dataset)?, text(path)?) };
        let written = d
            .model
            .with(|ds, _| cimhare::arrow::write_dir(ds, Path::new(path)))??;
        // SAFETY: as above; NULL means no list
        if let Some(out) = unsafe { files.as_mut() } {
            *out = keep.owned_strs(written.iter().map(|p| p.display().to_string()).collect());
        }
        Ok(())
    })
}
/// Writes as `cimhare_write`, choosing files and headers, and checking references. `options` and
/// `report` can be NULL. With `CIMHARE_CHECK_FAIL` and references missing, nothing is written, the status
/// is `CIMHARE_STATUS_ERROR_FORMAT`, and the report has them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_write_files(
    dataset: *const cimhare_dataset,
    path: cimhare_str,
    options: *const cimhare_write_options,
    report: *mut cimhare_write_report,
) -> cimhare_status {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { write_with(dataset, path, options, report, Model::write) }
}
/// Writes a CIM/XML difference model for each file that changed: since a checkpoint of `dataset`, or from
/// the files of the dataset `base`. The other one of the two is NULL. The path is that of a new zip if it
/// ends in `.zip`, otherwise of a directory. `EQ.xml` gives `EQ_diff.xml`.
///
/// Each difference supersedes the model that it starts from, which must be as read or written. It has the
/// model id and header of the file, renewed first if the file changed since it was read or written.
/// Files of `base` are paired by their profiles and modeling authority set. A file without counterpart is
/// an error, unless `instances` or `profiles` of the options leave it out. `headers` and `format` of the
/// options must be 0. In the report, `supersedes` is the model that the difference starts from.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_write_differences(
    dataset: *const cimhare_dataset,
    path: cimhare_str,
    checkpoint: *const cimhare_checkpoint,
    base: *const cimhare_dataset,
    options: *const cimhare_write_options,
    report: *mut cimhare_write_report,
) -> cimhare_status {
    // SAFETY: the caller follows the rules at the top of the header; NULL means the other one
    let (since, from) = unsafe { (checkpoint.as_ref(), base.as_ref()) };
    let write = |model: &Model, path: &Path, options: &io::WriteOptions| match (since, from) {
        (Some(c), None) => model.write_differences_since(c.id, path, options),
        (None, Some(b)) => model.write_differences_from(&b.model, path, options),
        _ => Err(ModelError::Write(io::WriteError::Unsuitable(
            "either a checkpoint or a base".into(),
        ))),
    };
    // SAFETY: as above
    if let (Some(c), Some(d)) = (since, unsafe { dataset.as_ref() })
        && !std::sync::Arc::ptr_eq(&c.model, &d.model)
    {
        return call(|_| Err(argument("the checkpoint is of another dataset")));
    }
    // SAFETY: as above
    unsafe { write_with(dataset, path, options, report, write) }
}
unsafe fn write_with(
    dataset: *const cimhare_dataset,
    path: cimhare_str,
    options: *const cimhare_write_options,
    report: *mut cimhare_write_report,
    write: impl FnOnce(&Model, &Path, &io::WriteOptions) -> Result<io::WriteReport, ModelError>,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, path) = unsafe { (get(dataset)?, text(path)?) };
        // SAFETY: as above
        let o = unsafe { options.as_ref() };
        let set = d
            .model
            .with(|ds, _| std::sync::Arc::clone(ds.profile_set()))?;
        let mut w = io::WriteOptions::default();
        if let Some(o) = o {
            w.style = match o.canonical {
                true => io::Style::Canonical,
                false => io::Style::Source,
            };
            w.headers = match o.headers {
                0 => io::Headers::Auto,
                1 => io::Headers::New,
                2 => io::Headers::Keep,
                _ => return Err(argument("unknown cimhare_headers")),
            };
            w.check = match o.check {
                0 => io::Check::Warn,
                1 => io::Check::Fail,
                2 => io::Check::Off,
                _ => return Err(argument("unknown cimhare_check")),
            };
            w.format = match o.format {
                0 => io::Format::CimXml,
                1 => io::Format::Turtle,
                2 => io::Format::TriG,
                3 => io::Format::Binary,
                _ => return Err(argument("unknown cimhare_format")),
            };
            // SAFETY: as above
            let ids = unsafe { slice(o.instances, o.instance_count)? };
            if !o.instances.is_null() || o.instance_count > 0 {
                let all = d.model.with(|ds, _| {
                    ids.iter()
                        .map(|i| instance_id(ds, *i))
                        .collect::<Result<Vec<_>, _>>()
                })??;
                w.instances = Some(all);
            }
            // SAFETY: as above
            let keywords = unsafe { texts(o.profiles, o.profile_count)? };
            if !keywords.is_empty() {
                let mut all = vec![];
                for k in keywords {
                    all.extend(profiles_of(&set, k)?);
                }
                w.profiles = Some(all);
            }
        }
        let fill = |keep: &mut Keep,
                    files: &[io::Written],
                    missing: &[io::Missing],
                    stale: &[cimhare::store::InstanceId],
                    not_loaded: &[String]| {
            let all: Vec<_> = missing
                .iter()
                .map(|m| cimhare_missing {
                    instance: m.instance.index() as u32,
                    object: m.object.index() as u32,
                    property: number(&set, PropertyId::End(m.end)),
                    target: m.target.index() as u32,
                })
                .collect();
            let count = all.len();
            let mut written = vec![];
            for f in files {
                let mut one =
                    |t: &Option<String>| t.as_ref().map_or(cimhare_str::NONE, |t| keep.text(t));
                written.push(cimhare_written {
                    instance: f.instance.index() as u32,
                    id: one(&f.id),
                    supersedes: one(&f.supersedes),
                    name: keep.text(&f.name),
                    new_header: f.new_header,
                });
            }
            cimhare_write_report {
                file_count: files.len(),
                missing: keep.list(all),
                missing_count: count,
                stale: keep.ids(stale.iter().map(|i| i.index() as u32).collect()),
                files: keep.list(written),
                not_loaded: keep.owned_strs(not_loaded.to_vec()),
            }
        };
        // SAFETY: as above; NULL means no report
        let out = unsafe { report.as_mut() };
        match write(&d.model, Path::new(path), &w) {
            Ok(r) => {
                if let Some(out) = out {
                    *out = fill(keep, &r.files, &r.missing, &r.stale, &r.not_loaded);
                }
                Ok(())
            }
            Err(ModelError::Write(io::WriteError::Missing(m))) => {
                if let Some(out) = out {
                    *out = fill(keep, &[], &m, &[], &[]);
                }
                Err(ModelError::Write(io::WriteError::Missing(m)).into())
            }
            Err(e) => Err(e.into()),
        }
    })
}
/// Which header field `cimhare_edit_header` sets.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_header_field {
    /// `Model.description`.
    Description = 0,
    /// `Model.scenarioTime`.
    ScenarioTime = 1,
    /// `Model.version`.
    Version = 2,
    /// `Model.modelingAuthoritySet`.
    ModelingAuthoritySet = 3,
    /// `Model.DependentOn`: model ids.
    DependentOn = 4,
    /// `Model.Supersedes`: model ids.
    Supersedes = 5,
}
/// Replaces a field of the header of a file; no value removes it. A text field takes at most one. The
/// file then counts as changed, and gets a new header when written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_header(
    edit: *mut cimhare_edit,
    instance: u32,
    field: u32,
    values: *const cimhare_str,
    value_count: usize,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (e, values) = unsafe { (get(edit)?, texts(values, value_count)?) };
        let field = match field {
            0 => io::HeaderField::Description,
            1 => io::HeaderField::ScenarioTime,
            2 => io::HeaderField::Version,
            3 => io::HeaderField::ModelingAuthoritySet,
            4 => io::HeaderField::DependentOn,
            5 => io::HeaderField::Supersedes,
            _ => return Err(argument("unknown cimhare_header_field")),
        };
        let instance = e.with(|ds| instance_id(ds, instance))?;
        e.push(vec![Change::Header {
            instance,
            field,
            values: values.iter().map(|v| (*v).to_owned()).collect(),
        }])?;
        Ok(())
    })
}
/// Number of instances (files). `cimhare_instances` gives their ids.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_instance_count(dataset: *const cimhare_dataset) -> u32 {
    // SAFETY: the caller follows the rules at the top of the header
    let found = unsafe { get(dataset) };
    let count = |d: &cimhare_dataset| d.model.with(|ds, _| ds.instances().count()).unwrap_or(0);
    found.map_or(0, count) as u32
}
/// Name of an instance: the path of its file.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_instance_name(
    dataset: *const cimhare_dataset,
    instance: u32,
    out: *mut cimhare_str,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            let i = ds.instance(instance_id(ds, instance)?);
            out.write(keep.text(&i.info().name));
            Ok(())
        })
    })
}

// --- objects

/// Finds an object. `_x`, `#_x` and `urn:uuid:x` name the same one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_object_find(
    dataset: *const cimhare_dataset,
    iri: cimhare_str,
    out: *mut u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, iri, out) = unsafe { (get(dataset)?, text(iri)?, result(out)?) };
        d.with(|ds| {
            let o = ds.object(iri).ok_or_else(|| Failure {
                status: cimhare_status::ErrorNotFound,
                message: format!("no object {iri:?}"),
            })?;
            out.write(o.id().index() as u32);
            Ok(())
        })
    })
}
/// An object.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_object_info {
    /// `urn:uuid:…` for UUIDs, otherwise the identifier without `#`.
    pub iri: cimhare_str,
    /// Most specific class; `UINT32_MAX` if unresolved, or if the profiles do not have the class.
    pub class_id: u32,
    /// Whether some file describes it, and not only refers to it.
    pub is_resolved: bool,
    /// The CIM mRID: the `IdentifiedObject.mRID` value if a file gives one, otherwise the identifier
    /// without `urn:uuid:` and a leading `_`.
    pub mrid: cimhare_str,
}
/// Describes an object.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_object_describe(
    dataset: *const cimhare_dataset,
    object: u32,
    out: *mut cimhare_object_info,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            let o = ds.object_by_id(object_id(ds, object)?);
            out.write(cimhare_object_info {
                iri: keep.text(&o.iri()),
                class_id: o.class().map_or(NO_ID, |c| c.id().index()),
                is_resolved: o.is_resolved(),
                mrid: keep.text(&o.mrid()),
            });
            Ok(())
        })
    })
}
/// Objects of a class and its subclasses, in load order. `UINT32_MAX` gives all.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_objects(
    dataset: *const cimhare_dataset,
    class_id: u32,
    out: *mut cimhare_ids,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            let found = match class_id {
                NO_ID => ds.objects().map(|o| o.id().index() as u32).collect(),
                c => {
                    let c = to_class(ds.profile_set(), c)?;
                    ds.objects_of(c).map(|o| o.id().index() as u32).collect()
                }
            };
            out.write(keep.ids(found));
            Ok(())
        })
    })
}
/// A value. Only the field for its type is set; the others are zero.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_value {
    /// A `cimhare_type`, which says which field to read. A plain number, because callers can write it
    /// too, and a wrong one must be an error.
    pub value_type: u32,
    /// For `BOOLEAN`.
    pub boolean: bool,
    /// For `OBJECT`: its id. For `ENUMERATION`: the id of the literal, for `cimhare_literal_describe`; it is not
    /// read when a value is set.
    pub object: u32,
    /// For `COMPOUND`: its class; `UINT32_MAX` if unknown.
    pub class_id: u32,
    /// For `FLOAT`.
    pub number: f64,
    /// For `INTEGER`.
    pub integer: i64,
    /// For `TEXT`, `ENUMERATION`, `IRI` and `INVALID`.
    pub text: cimhare_str,
    /// Language of a text; `ptr` is NULL if it has none.
    pub language: cimhare_str,
    /// For `COMPOUND`: names of its parts, short, or the IRI if the profiles do not declare one.
    pub part_names: *const cimhare_str,
    /// Values of the parts, in the order of `part_names`.
    pub part_values: *const cimhare_value,
    /// Number of parts.
    pub part_count: usize,
}
/// One thing that files say about an object.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_part {
    /// Short name; the IRI if it would be ambiguous, or if the profiles do not declare the property.
    pub name: cimhare_str,
    /// `UINT32_MAX` if the profiles do not declare it.
    pub property: u32,
    /// The value, or for an association the target (type `OBJECT`).
    pub value: cimhare_value,
}
/// The value of an attribute, or the target of an association. If files disagree, the first in load
/// order. No value is not an error, but gives the type `NONE`. An association that allows several targets
/// is an error: use `cimhare_targets`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_get(
    dataset: *const cimhare_dataset,
    object: u32,
    property: u32,
    out: *mut cimhare_value,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            let set = ds.profile_set();
            let o = ds.object_by_id(object_id(ds, object)?);
            let mut value = cimhare_value::NONE;
            match property_id(set, property)? {
                PropertyId::End(e) if names::is_many(set, e) => {
                    return Err(argument(
                        "the association can have several targets: use cimhare_targets",
                    ));
                }
                PropertyId::End(e) => {
                    if let Some(t) = o.target(e) {
                        value.value_type = cimhare_type::Object as u32;
                        value.object = t.id().index() as u32;
                    }
                }
                PropertyId::Attribute(a) => {
                    if let Some(v) = o.get(a) {
                        value = keep.value(set, v)?;
                    }
                }
            }
            out.write(value);
            Ok(())
        })
    })
}
/// All targets of an association, in either direction, each once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_targets(
    dataset: *const cimhare_dataset,
    object: u32,
    property: u32,
    out: *mut cimhare_ids,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            let o = ds.object_by_id(object_id(ds, object)?);
            let PropertyId::End(e) = property_id(ds.profile_set(), property)? else {
                return Err(argument("the property is not an association"));
            };
            out.write(keep.ids(o.targets(e).map(|t| t.id().index() as u32).collect()));
            Ok(())
        })
    })
}

// --- many objects at once

/// Follows an association for many objects. There is one entry per link: `targets[i]` is a target of
/// `objects[sources[i]]`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_follow(
    dataset: *const cimhare_dataset,
    objects: *const u32,
    object_count: usize,
    property: cimhare_str,
    sources: *mut cimhare_ids,
    targets: *mut cimhare_ids,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, objects, name, out_sources, out_targets) = unsafe {
            (
                get(dataset)?,
                slice(objects, object_count)?,
                text(property)?,
                result(sources)?,
                result(targets)?,
            )
        };
        d.with(|ds| {
            let links = columns::follow(ds, None, &object_ids(ds, objects)?, name)?;
            let targets = links.targets.iter().map(|t| t.index() as u32).collect();
            out_sources.write(keep.ids(links.sources));
            out_targets.write(keep.ids(targets));
            Ok(())
        })
    })
}
/// Reads values of many objects: one column per path, one row per object, all from the same moment.
///
/// A path is a property name, or associations and a property separated by `/`, such as
/// `Region/Region/name`. It cannot go through an association that allows several targets.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_table_new(
    dataset: *const cimhare_dataset,
    objects: *const u32,
    object_count: usize,
    paths: *const cimhare_str,
    path_count: usize,
    out: *mut *mut cimhare_table,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, objects, paths, out) = unsafe {
            (
                get(dataset)?,
                slice(objects, object_count)?,
                texts(paths, path_count)?,
                result(out)?,
            )
        };
        d.with(|ds| {
            let found = columns::read(ds, None, &object_ids(ds, objects)?, &paths)?;
            let columns = found
                .into_iter()
                .map(|c| Held::new(ds.profile_set(), c, objects.len()))
                .collect::<Result<_, _>>()?;
            out.write(Box::into_raw(Box::new(cimhare_table { columns })));
            Ok(())
        })
    })
}
/// Frees a table and its arrays.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_table_free(table: *mut cimhare_table) {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { free(table) }
}
/// A column. Its arrays belong to the table and are never changed.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_column {
    /// Says which array to read.
    pub value_type: cimhare_type,
    /// Number of rows.
    pub len: usize,
    /// Bit `i % 8` of byte `i / 8` is set if row `i` has a valid value, as in Arrow.
    pub validity: *const u8,
    /// For `FLOAT`; NaN if missing.
    pub numbers: *const f64,
    /// For `INTEGER`; 0 if missing.
    pub integers: *const i64,
    /// For `BOOLEAN`, one byte each; 0 if missing.
    pub booleans: *const u8,
    /// For `OBJECT`; `UINT32_MAX` if missing.
    pub objects: *const u32,
    /// For `TEXT` and `ENUMERATION`: text `i` is `text[offsets[i]]` up to `text[offsets[i + 1]]`, as in
    /// an Arrow large string array.
    pub offsets: *const i64,
    /// See `offsets`.
    pub text: *const c_char,
    /// Rows with a value that is not valid for its type. They count as missing.
    pub invalid_count: usize,
}
/// One column, in the order of the paths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_table_column(
    table: *const cimhare_table,
    index: usize,
    out: *mut cimhare_column,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (t, out) = unsafe { (get(table)?, result(out)?) };
        let c = t.columns.get(index);
        out.write(
            c.ok_or_else(|| argument("there is no column with this number"))?
                .view(),
        );
        Ok(())
    })
}

// --- changes

/// Starts a group of changes. The dataset changes at `cimhare_edit_commit`, not before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_new(
    dataset: *mut cimhare_dataset,
    out: *mut *mut cimhare_edit,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        out.write(Box::into_raw(Box::new(cimhare_edit {
            model: Arc::clone(&d.model),
            changes: Mutex::default(),
            message: Mutex::default(),
        })));
        Ok(())
    })
}
/// Sets an attribute, or links an object. The type `NONE` removes the value or the links. `instance`
/// says which file gets or loses the value; `UINT32_MAX` removes it from all files, and for a value
/// chooses: the files that have one, or else the only one
/// whose profile owns it.
///
/// A value that cannot be set is refused here already, except what later changes can make right: a
/// mandatory link that is removed is checked by `cimhare_edit_commit`. For a Float, an Integer is fine
/// too; a literal can be given as `TEXT` or `ENUMERATION`. An association takes `OBJECT`; where it allows
/// one target, it replaces the old one, and where it allows several, it is added.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_set(
    edit: *mut cimhare_edit,
    object: u32,
    property: u32,
    value: *const cimhare_value,
    instance: u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (e, raw) = unsafe { (get(edit)?, get(value)?) };
        const OBJECT: u32 = cimhare_type::Object as u32;
        const NONE: u32 = cimhare_type::None as u32;
        let (target, value_type) = (raw.object, raw.value_type);
        let value = match value_type {
            OBJECT => None,
            // SAFETY: as above
            _ => unsafe { new_value(raw)? },
        };
        let change = e.with(|ds| {
            let object = object_id(ds, object)?;
            let instance = match instance {
                NO_ID => None,
                i => Some(instance_id(ds, i)?),
            };
            Ok(match property_id(ds.profile_set(), property)? {
                PropertyId::Attribute(attribute) => Change::Set {
                    object,
                    attribute,
                    value,
                    instance,
                },
                PropertyId::End(end) => match (value_type, instance) {
                    (OBJECT, _) => Change::Link {
                        object,
                        end,
                        target: object_id(ds, target)?,
                        instance,
                    },
                    (NONE, None) => Change::Links {
                        object,
                        end,
                        targets: vec![],
                    },
                    _ => return Err(argument("an association takes an OBJECT, or NONE")),
                },
            })
        })?;
        e.push(vec![change])
    })
}
/// Sets a Float attribute of many objects. NaN leaves the object as it is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_set_numbers(
    edit: *mut cimhare_edit,
    objects: *const u32,
    values: *const f64,
    count: usize,
    property: cimhare_str,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (e, objects, values, name) = unsafe {
            (
                get(edit)?,
                slice(objects, count)?,
                slice(values, count)?,
                text(property)?,
            )
        };
        let changes = e.with(|ds| {
            let each = objects.iter().zip(values).filter(|(_, x)| !x.is_nan());
            set_each(ds, name, each.map(|(o, x)| (*o, NewValue::Float(*x))))
        })?;
        e.push(changes)
    })
}
/// Removes a link.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_unlink(
    edit: *mut cimhare_edit,
    object: u32,
    property: u32,
    target: u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let e = unsafe { get(edit)? };
        let change = e.with(|ds| {
            let PropertyId::End(end) = property_id(ds.profile_set(), property)? else {
                return Err(argument("the property is not an association"));
            };
            Ok(Change::Unlink {
                object: object_id(ds, object)?,
                end,
                target: object_id(ds, target)?,
            })
        })?;
        e.push(vec![change])
    })
}
/// Creates an object of a class and gives its id, which can be used in this edit at once. Without `iri`
/// (its `ptr` NULL) it gets a new `urn:uuid:`. `instance` says which file defines it; `UINT32_MAX`
/// chooses the only one whose profile defines the class.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_create(
    edit: *mut cimhare_edit,
    class_id: u32,
    iri: cimhare_str,
    instance: u32,
    out: *mut u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (e, iri, out) = unsafe { (get(edit)?, optional_text(iri)?, result(out)?) };
        let (class, instance) = e.with(|ds| {
            let instance = match instance {
                NO_ID => None,
                i => Some(instance_id(ds, i)?),
            };
            Ok((to_class(ds.profile_set(), class_id)?, instance))
        })?;
        let object = e.model.reserve(iri)?;
        e.push(vec![Change::Create {
            object,
            class,
            instance,
        }])?;
        out.write(object.index() as u32);
        Ok(())
    })
}
/// Gives an object created in this edit its mRID, in the file that defines it, if the profiles of that file
/// make it mandatory. `property` is the attribute `IdentifiedObject.mRID`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_set_mrid(
    edit: *mut cimhare_edit,
    object: u32,
    property: u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let e = unsafe { get(edit)? };
        let change = e.with(|ds| {
            let PropertyId::Attribute(attribute) = property_id(ds.profile_set(), property)? else {
                return Err(argument("the property is not an attribute"));
            };
            let object = object_id(ds, object)?;
            Ok(Change::Mrid { object, attribute })
        })?;
        e.push(vec![change])
    })
}
/// Number of changes in the edit, for `cimhare_edit_rollback`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_mark(
    edit: *const cimhare_edit,
    out: *mut usize,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (e, out) = unsafe { (get(edit)?, result(out)?) };
        out.write(e.changes.lock().map_err(|_| ModelError::Broken)?.len());
        Ok(())
    })
}
/// Drops the changes made since `cimhare_edit_mark` gave `mark`, so that several calls are made as one or
/// not at all.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_rollback(
    edit: *mut cimhare_edit,
    mark: usize,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let e = unsafe { get(edit)? };
        let mut all = e.changes.lock().map_err(|_| ModelError::Broken)?;
        all.truncate(mark);
        Ok(())
    })
}
/// Adds an object to a file without defining it (`rdf:about`), as SSH adds to what EQ defines, also when
/// the file that defines it is not loaded. Gives its id.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_describe(
    edit: *mut cimhare_edit,
    instance: u32,
    iri: cimhare_str,
    class_id: u32,
    out: *mut u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (e, iri, out) = unsafe { (get(edit)?, text(iri)?, result(out)?) };
        let (class, instance) = e.with(|ds| {
            Ok((
                to_class(ds.profile_set(), class_id)?,
                instance_id(ds, instance)?,
            ))
        })?;
        let object = e.model.reserve(Some(iri))?;
        e.push(vec![Change::Describe {
            object,
            class,
            instance,
        }])?;
        out.write(object.index() as u32);
        Ok(())
    })
}
/// Deletes objects from all files. References to them that are optional are removed. Objects that need
/// them through a mandatory reference make `cimhare_edit_commit` fail, unless the edit changes or deletes
/// them too, or `cascade` deletes them, and so on. See `cimhare_deletion` for a dry run.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_delete(
    edit: *mut cimhare_edit,
    objects: *const u32,
    count: usize,
    cascade: bool,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (e, objects) = unsafe { (get(edit)?, slice(objects, count)?) };
        let objects = e.with(|ds| object_ids(ds, objects))?;
        e.push(vec![Change::Delete { objects, cascade }])
    })
}
/// Removes a file from the dataset with all that it says; the file on disk is not touched. Objects that
/// only it describes are gone, and references to them from other files stay, unresolved.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_remove(
    edit: *mut cimhare_edit,
    instance: u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let e = unsafe { get(edit)? };
        let instance = e.with(|ds| instance_id(ds, instance))?;
        e.push(vec![Change::Remove { instance }])
    })
}
/// Applies all changes, or none if it fails, and frees the edit in both cases.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_commit(edit: *mut cimhare_edit) -> cimhare_status {
    call(|_| {
        if edit.is_null() {
            return Err(argument("a pointer is NULL"));
        }
        // SAFETY: the caller follows the rules at the top of the header
        let e = unsafe { Box::from_raw(edit) };
        let changes = e.changes.lock().map_err(|_| ModelError::Broken)?;
        let message = e.message.lock().map_err(|_| ModelError::Broken)?;
        e.model.apply_with(&changes, message.as_deref())?;
        Ok(())
    })
}
/// Drops the changes. Not needed after `cimhare_edit_commit`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_free(edit: *mut cimhare_edit) {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { free(edit) }
}
