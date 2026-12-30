// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What all functions of the C ABI need: checked arguments, errors, and the memory of results.

use crate::*;
use cimhare::columns::{Column, Values};
use cimhare::io::{
    DifferenceConflict, DifferenceOptions, Input, Mode, OnConflict, ReadError, ReadOptions,
    WriteError,
};
use cimhare::meta::{AttrId, ClassId, EndId};
use cimhare::names::NameError;
use cimhare::store::{
    Compound, Dataset, EditError, InstanceId, Link, ObjectId, StatementValue, Value,
};
use std::cell::RefCell;
use std::error::Error;
use std::mem::MaybeUninit;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Stands for no class, instance or object.
pub(crate) const NO_ID: u32 = u32::MAX;

// --- calls and errors

thread_local! {
    pub(crate) static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
    /// What refused the last deletion on this thread.
    pub(crate) static REFUSED: RefCell<Vec<Link>> = const { RefCell::new(Vec::new()) };
    /// Where the last difference on this thread did not fit.
    pub(crate) static MISFITS: RefCell<Vec<DifferenceConflict>> = const { RefCell::new(Vec::new()) };
    /// Memory of the last result on this thread.
    static RESULT: RefCell<Keep> = RefCell::default();
}

/// Forgets the conflicts of an earlier call, before one that can have its own.
pub(crate) fn no_misfits() {
    let _ = MISFITS.try_with(|m| m.borrow_mut().clear());
}

#[derive(Debug)]
pub(crate) struct Failure {
    pub status: cimhare_status,
    pub message: String,
}
pub(crate) fn argument(message: &str) -> Failure {
    Failure {
        status: cimhare_status::ErrorArgument,
        message: message.into(),
    }
}

/// Runs a function of the ABI. What `Keep` holds lives until the end of the next call, so the results
/// of one call can be arguments of the next.
pub(crate) fn call(f: impl FnOnce(&mut Keep) -> Result<(), Failure>) -> cimhare_status {
    let mut keep = Keep::default();
    // after a panic, a lock in the model says that it cannot be used
    let done = catch_unwind(AssertUnwindSafe(|| f(&mut keep)));
    // `try_with`: the thread may be ending
    let _ = RESULT.try_with(|r| *r.borrow_mut() = keep);
    let failure = match done {
        Ok(Ok(())) => return cimhare_status::Ok,
        Ok(Err(f)) => f,
        Err(panic) => {
            let text = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied());
            Failure {
                status: cimhare_status::ErrorInternal,
                message: format!("mistake in cimhare: {}", text.unwrap_or("unknown")),
            }
        }
    };
    let _ = LAST_ERROR.try_with(|e| *e.borrow_mut() = failure.message);
    failure.status
}

/// The message with its causes, unless it has them already.
fn message(e: &dyn Error) -> String {
    let mut text = e.to_string();
    let mut cause = e.source();
    while let Some(c) = cause {
        let c_text = c.to_string();
        if !text.contains(&c_text) {
            text = format!("{text}: {c_text}");
        }
        cause = c.source();
    }
    text
}
impl From<cimhare::meta::Error> for Failure {
    fn from(e: cimhare::meta::Error) -> Self {
        use cimhare::meta::Error::*;
        let status = match &e {
            Io { .. } | NoFiles(_) => cimhare_status::ErrorIo,
            DuplicateName(_) => cimhare_status::ErrorArgument,
            _ => cimhare_status::ErrorFormat,
        };
        Failure {
            status,
            message: message(&e),
        }
    }
}
impl From<ModelError> for Failure {
    fn from(e: ModelError) -> Self {
        let refused = match &e {
            ModelError::Edit(EditError::Needed { by, .. }) => by.clone(),
            _ => vec![],
        };
        let _ = REFUSED.try_with(|r| *r.borrow_mut() = refused);
        let misfits = cimhare::binding::misfits(&e);
        let _ = MISFITS.try_with(|m| *m.borrow_mut() = misfits);
        let status = match e {
            ModelError::Profiles(e) => return e.into(),
            ModelError::Read(ReadError::Io { .. })
            | ModelError::Write(WriteError::Io { .. } | WriteError::Exists(_)) => {
                cimhare_status::ErrorIo
            }
            ModelError::Read(_) | ModelError::Write(_) => cimhare_status::ErrorFormat,
            ModelError::Edit(_) => cimhare_status::ErrorEdit,
            ModelError::Broken => cimhare_status::ErrorInternal,
        };
        Failure {
            status,
            message: message(&e),
        }
    }
}
impl From<cimhare::arrow::ExportError> for Failure {
    fn from(e: cimhare::arrow::ExportError) -> Self {
        use cimhare::arrow::ExportError;
        let status = match e {
            ExportError::Name(e) => return e.into(),
            ExportError::Io { .. } => cimhare_status::ErrorIo,
            _ => cimhare_status::ErrorFormat,
        };
        Failure {
            status,
            message: message(&e),
        }
    }
}
impl From<NameError> for Failure {
    fn from(e: NameError) -> Self {
        let status = match e {
            NameError::Unknown { .. } | NameError::NoFile { .. } => cimhare_status::ErrorNotFound,
            _ => cimhare_status::ErrorArgument,
        };
        Failure {
            status,
            message: e.to_string(),
        }
    }
}

// --- arguments
//
// SAFETY of all of these: a pointer that is not NULL points to what its type says, for as long as the
// function of the ABI runs.

pub(crate) unsafe fn get<'a, T>(p: *const T) -> Result<&'a T, Failure> {
    // SAFETY: see above
    unsafe { p.as_ref() }.ok_or_else(|| argument("a pointer is NULL"))
}
/// The place for a result, checked before the work is done.
pub(crate) unsafe fn result<'a, T>(p: *mut T) -> Result<&'a mut MaybeUninit<T>, Failure> {
    // SAFETY: see above; the memory can be uninitialized
    unsafe { p.cast::<MaybeUninit<T>>().as_mut() }.ok_or_else(|| argument("a pointer is NULL"))
}
pub(crate) unsafe fn slice<'a, T>(p: *const T, len: usize) -> Result<&'a [T], Failure> {
    if len == 0 {
        return Ok(&[]);
    }
    if p.is_null() {
        return Err(argument("a pointer is NULL, but its length is not 0"));
    }
    if len > isize::MAX as usize / size_of::<T>().max(1) {
        return Err(argument("a length is too large"));
    }
    // SAFETY: see above
    Ok(unsafe { std::slice::from_raw_parts(p, len) })
}
pub(crate) unsafe fn text<'a>(s: cimhare_str) -> Result<&'a str, Failure> {
    // SAFETY: see above
    let bytes = unsafe { slice(s.ptr.cast::<u8>(), s.len)? };
    std::str::from_utf8(bytes).map_err(|_| argument("a text is not UTF-8"))
}
pub(crate) unsafe fn optional_text<'a>(s: cimhare_str) -> Result<Option<&'a str>, Failure> {
    if s.ptr.is_null() && s.len == 0 {
        return Ok(None);
    }
    // SAFETY: see above
    unsafe { text(s) }.map(Some)
}
pub(crate) unsafe fn texts<'a>(p: *const cimhare_str, n: usize) -> Result<Vec<&'a str>, Failure> {
    // SAFETY: see above
    unsafe { slice(p, n)?.iter().map(|s| text(*s)).collect() }
}
pub(crate) unsafe fn inputs(p: *const cimhare_input, n: usize) -> Result<Vec<Input>, Failure> {
    // SAFETY: see above
    let all = unsafe { slice(p, n)? };
    let input = |i: &cimhare_input| {
        // SAFETY: see above
        let name = unsafe { text(i.name)? };
        if i.data.is_null() {
            return Ok(Input::path(name));
        }
        // SAFETY: see above
        let data = unsafe { slice(i.data, i.size)? }.to_vec();
        let name = name.to_owned();
        Ok(Input::Bytes { name, data })
    };
    all.iter().map(input).collect()
}
pub(crate) unsafe fn read_options(p: *const cimhare_read_options) -> Result<ReadOptions, Failure> {
    // SAFETY: see above
    let Some(o) = (unsafe { p.as_ref() }) else {
        return Ok(ReadOptions::default());
    };
    let mut aliases = vec![];
    // SAFETY: see above
    for a in unsafe { slice(o.namespace_aliases, o.namespace_alias_count)? } {
        // SAFETY: see above
        let (wrong, right) = unsafe { (text(a.wrong)?, text(a.right)?) };
        aliases.push((wrong.to_owned(), right.to_owned()));
    }
    Ok(ReadOptions {
        namespace_aliases: aliases,
        mode: match o.strict {
            true => Mode::Strict,
            false => Mode::Tolerant,
        },
        threads: o.threads as usize,
        record: o.record,
        difference: DifferenceOptions {
            // SAFETY: see above
            to: unsafe { texts(o.to, o.to_count)? }
                .into_iter()
                .map(str::to_owned)
                .collect(),
            on_conflict: match o.ignore_conflicts {
                true => OnConflict::Ignore,
                false => OnConflict::Refuse,
            },
            // SAFETY: see above
            message: unsafe { optional_text(o.message)? }.map(str::to_owned),
        },
        ..ReadOptions::default()
    })
}
/// `None` for the type `NONE`.
pub(crate) unsafe fn new_value(v: &cimhare_value) -> Result<Option<NewValue>, Failure> {
    const FLOAT: u32 = cimhare_type::Float as u32;
    const INTEGER: u32 = cimhare_type::Integer as u32;
    const BOOLEAN: u32 = cimhare_type::Boolean as u32;
    const TEXT: u32 = cimhare_type::Text as u32;
    const ENUMERATION: u32 = cimhare_type::Enumeration as u32;
    const NONE: u32 = cimhare_type::None as u32;
    Ok(Some(match v.value_type {
        NONE => return Ok(None),
        FLOAT => NewValue::Float(v.number),
        INTEGER => NewValue::Integer(v.integer),
        BOOLEAN => NewValue::Boolean(v.boolean),
        TEXT | ENUMERATION => {
            // SAFETY: see above
            let (t, language) = unsafe { (text(v.text)?, optional_text(v.language)?) };
            match language {
                Some(l) => NewValue::LangText(t.into(), l.into()),
                None => NewValue::Text(t.into()),
            }
        }
        _ => return Err(argument("a value of this type cannot be set")),
    }))
}
/// Frees a handle; NULL is fine.
pub(crate) unsafe fn free<T>(p: *mut T) {
    if !p.is_null() {
        // SAFETY: handles come from `Box::into_raw`, and the caller frees each once
        drop(unsafe { Box::from_raw(p) });
    }
}

// --- ids

pub(crate) fn to_class(set: &ProfileSet, class: u32) -> Result<ClassId, Failure> {
    match (class as usize) < set.classes().len() {
        true => Ok(ClassId::from_index(class)),
        false => Err(argument("there is no class with this id")),
    }
}
/// Attributes first, then association ends.
pub(crate) fn number(set: &ProfileSet, property: PropertyId) -> u32 {
    match property {
        PropertyId::Attribute(a) => a.index(),
        PropertyId::End(e) => set.attributes().len() as u32 + e.index(),
    }
}
pub(crate) fn property_id(set: &ProfileSet, property: u32) -> Result<PropertyId, Failure> {
    let (attributes, ends) = (set.attributes().len() as u32, set.ends().len() as u32);
    match property.checked_sub(attributes) {
        None => Ok(PropertyId::Attribute(AttrId::from_index(property))),
        Some(e) if e < ends => Ok(PropertyId::End(EndId::from_index(e))),
        Some(_) => Err(argument("there is no property with this id")),
    }
}
pub(crate) fn object_id(ds: &Dataset, object: u32) -> Result<ObjectId, Failure> {
    match (object as usize) < ds.object_count() {
        true => Ok(ObjectId::from_index(object)),
        false => Err(argument("there is no object with this id")),
    }
}
pub(crate) fn object_ids(ds: &Dataset, objects: &[u32]) -> Result<Vec<ObjectId>, Failure> {
    objects.iter().map(|o| object_id(ds, *o)).collect()
}
pub(crate) fn instance_id(ds: &Dataset, instance: u32) -> Result<InstanceId, Failure> {
    // also one that was removed: it still has a name and a header
    match (instance as usize) < ds.next_instance().index() {
        true => Ok(InstanceId::from_index(instance)),
        false => Err(argument("there is no instance with this id")),
    }
}

impl cimhare_dataset {
    pub(crate) fn with<R>(
        &self,
        f: impl FnOnce(&Dataset) -> Result<R, Failure>,
    ) -> Result<R, Failure> {
        self.model.with(|ds, _| f(ds))?
    }
}
impl cimhare_edit {
    pub(crate) fn with<R>(
        &self,
        f: impl FnOnce(&Dataset) -> Result<R, Failure>,
    ) -> Result<R, Failure> {
        self.model.with(|ds, _| f(ds))?
    }
    /// Keeps changes for the commit, if they can be made after the earlier ones.
    pub(crate) fn push(&self, new: Vec<Change>) -> Result<(), Failure> {
        // most changes do not need the earlier ones, which would cost time each time
        if self.model.check(&new).is_err() {
            let mut all = self.changes.lock().map_err(|_| ModelError::Broken)?.clone();
            all.extend(new.iter().cloned());
            self.model.check(&all)?;
        }
        self.changes
            .lock()
            .map_err(|_| ModelError::Broken)?
            .extend(new);
        Ok(())
    }
}

// --- results

impl cimhare_str {
    pub(crate) const NONE: Self = Self {
        ptr: std::ptr::null(),
        len: 0,
    };
    pub(crate) fn of(s: &str) -> Self {
        Self {
            ptr: s.as_ptr().cast(),
            len: s.len(),
        }
    }
}
impl cimhare_value {
    pub(crate) const NONE: Self = Self {
        value_type: cimhare_type::None as u32,
        boolean: false,
        object: 0,
        number: 0.0,
        integer: 0,
        text: cimhare_str::NONE,
        language: cimhare_str::NONE,
        class_id: 0,
        part_names: std::ptr::null(),
        part_values: std::ptr::null(),
        part_count: 0,
    };
}

/// Owns what the pointers in a result point to.
#[derive(Default)]
pub(crate) struct Keep {
    texts: Vec<String>,
    strs: Vec<Vec<cimhare_str>>,
    ids: Vec<Vec<u32>>,
    commits: Vec<Vec<crate::journal::cimhare_commit>>,
    changes: Vec<Vec<crate::journal::cimhare_change>>,
    others: Vec<Box<dyn std::any::Any>>,
}
impl Keep {
    pub(crate) fn commits(
        &mut self,
        all: Vec<crate::journal::cimhare_commit>,
    ) -> *const crate::journal::cimhare_commit {
        let p = all.as_ptr();
        self.commits.push(all);
        p
    }
    /// An array of anything else; NULL if empty.
    pub(crate) fn list<T: 'static>(&mut self, all: Vec<T>) -> *const T {
        let p = match all[..] {
            [] => std::ptr::null(),
            _ => all.as_ptr(),
        };
        // moving the vector keeps its elements where they are
        self.others.push(Box::new(all));
        p
    }
    pub(crate) fn changes(
        &mut self,
        all: Vec<crate::journal::cimhare_change>,
    ) -> *const crate::journal::cimhare_change {
        let p = all.as_ptr();
        self.changes.push(all);
        p
    }
    /// A list of texts that live as long as the profile set or the dataset.
    pub(crate) fn strs<'a>(&mut self, all: impl Iterator<Item = &'a str>) -> crate::cimhare_strs {
        let all: Vec<cimhare_str> = all.map(cimhare_str::of).collect();
        let view = crate::cimhare_strs {
            ptr: match all[..] {
                [] => std::ptr::null(),
                _ => all.as_ptr(),
            },
            len: all.len(),
        };
        self.strs.push(all);
        view
    }
    /// A list of texts made for the result.
    pub(crate) fn owned_strs(&mut self, all: Vec<String>) -> crate::cimhare_strs {
        let view = self.strs(all.iter().map(String::as_str));
        // moving the strings keeps their bytes where they are
        self.texts.extend(all);
        view
    }
    pub(crate) fn text(&mut self, s: &str) -> cimhare_str {
        let s = s.to_owned();
        let view = cimhare_str::of(&s);
        self.texts.push(s);
        view
    }
    pub(crate) fn ids(&mut self, ids: Vec<u32>) -> cimhare_ids {
        let view = cimhare_ids {
            ptr: match ids[..] {
                [] => std::ptr::null(),
                _ => ids.as_ptr(),
            },
            len: ids.len(),
        };
        self.ids.push(ids);
        view
    }
    pub(crate) fn value(
        &mut self,
        set: &ProfileSet,
        value: Value<'_>,
    ) -> Result<cimhare_value, Failure> {
        let mut v = cimhare_value::NONE;
        let kind = match value {
            Value::Float(x) => {
                v.number = x;
                cimhare_type::Float
            }
            Value::Integer(x) => {
                v.integer = x;
                cimhare_type::Integer
            }
            Value::Boolean(x) => {
                v.boolean = x;
                cimhare_type::Boolean
            }
            Value::Text(t) => {
                v.text = self.text(t);
                cimhare_type::Text
            }
            Value::LangText { text, language } => {
                v.text = self.text(text);
                v.language = self.text(language);
                cimhare_type::Text
            }
            Value::Literal(l) => {
                v.text = self.text(set.literal(l).local_name());
                v.object = l.index();
                cimhare_type::Enumeration
            }
            Value::Compound(c) => return self.compound(set, c),
            Value::Invalid(t) => {
                v.text = self.text(t);
                cimhare_type::Invalid
            }
            _ => return Err(unsupported()),
        };
        v.value_type = kind as u32;
        Ok(v)
    }
    fn compound(&mut self, set: &ProfileSet, c: Compound<'_>) -> Result<cimhare_value, Failure> {
        let mut parts = vec![];
        for (a, value) in c.values() {
            let name = self.text(cimhare::names::short(set.attribute(a).iri()));
            parts.push((name, self.value(set, value)?));
        }
        for s in c.undeclared() {
            parts.push((self.text(s.predicate), self.undeclared(s.value)?));
        }
        Ok(self.parts(c.class().map_or(NO_ID, |c| c.index()), parts))
    }
    fn parts(&mut self, class_id: u32, parts: Vec<(cimhare_str, cimhare_value)>) -> cimhare_value {
        let (names, values): (Vec<_>, Vec<_>) = parts.into_iter().unzip();
        cimhare_value {
            value_type: cimhare_type::Compound as u32,
            class_id,
            part_count: names.len(),
            part_names: self.list(names),
            part_values: self.list(values),
            ..cimhare_value::NONE
        }
    }
    /// The value of a statement that the profiles do not declare.
    pub(crate) fn undeclared(
        &mut self,
        value: StatementValue<'_>,
    ) -> Result<cimhare_value, Failure> {
        let mut v = cimhare_value::NONE;
        v.value_type = cimhare_type::Text as u32;
        match value {
            StatementValue::Object(o) => {
                v.value_type = cimhare_type::Object as u32;
                v.object = o.index() as u32;
            }
            StatementValue::Iri(i) => {
                v.value_type = cimhare_type::Iri as u32;
                v.text = self.text(i);
            }
            StatementValue::Text { text, language, .. } => {
                v.text = self.text(text);
                v.language = language.map_or(cimhare_str::NONE, |l| self.text(l));
            }
            StatementValue::Nested(all) => {
                let mut parts = vec![];
                for s in all {
                    parts.push((self.text(s.predicate), self.undeclared(s.value)?));
                }
                v = self.parts(NO_ID, parts);
            }
            _ => return Err(unsupported()),
        }
        Ok(v)
    }
}
fn unsupported() -> Failure {
    Failure {
        status: cimhare_status::ErrorInternal,
        message: "this type of value is not supported by the C API".into(),
    }
}

/// A column in the form that C can read.
pub(crate) struct Held {
    rows: usize,
    kind: cimhare_type,
    validity: Vec<u8>,
    invalid: usize,
    data: Data,
}
enum Data {
    Float(Vec<f64>),
    Integer(Vec<i64>),
    Boolean(Vec<bool>),
    Object(Vec<u32>),
    Text(Vec<i64>, Vec<u8>),
}
impl Held {
    pub(crate) fn new(set: &ProfileSet, c: Column, rows: usize) -> Result<Held, Failure> {
        let (kind, data) = match c.values {
            Values::Float(v) => (cimhare_type::Float, Data::Float(v)),
            Values::Integer(v) => (cimhare_type::Integer, Data::Integer(v)),
            Values::Boolean(v) => (cimhare_type::Boolean, Data::Boolean(v)),
            Values::Text { offsets, bytes } => (cimhare_type::Text, Data::Text(offsets, bytes)),
            Values::Object(v) => {
                let id = |o: Option<ObjectId>| o.map_or(NO_ID, |o| o.index() as u32);
                (
                    cimhare_type::Object,
                    Data::Object(v.into_iter().map(id).collect()),
                )
            }
            Values::Literal(v) => {
                let (mut offsets, mut bytes) = (vec![0], vec![]);
                for l in v {
                    if let Some(l) = l {
                        bytes.extend_from_slice(set.literal(l).local_name().as_bytes());
                    }
                    offsets.push(bytes.len() as i64);
                }
                (cimhare_type::Enumeration, Data::Text(offsets, bytes))
            }
            _ => return Err(unsupported()),
        };
        Ok(Held {
            rows,
            kind,
            validity: c.validity,
            invalid: c.invalid,
            data,
        })
    }
    pub(crate) fn view(&self) -> cimhare_column {
        let mut c = cimhare_column {
            value_type: self.kind,
            len: self.rows,
            validity: self.validity.as_ptr(),
            numbers: std::ptr::null(),
            integers: std::ptr::null(),
            booleans: std::ptr::null(),
            objects: std::ptr::null(),
            offsets: std::ptr::null(),
            text: std::ptr::null(),
            invalid_count: self.invalid,
        };
        match &self.data {
            Data::Float(v) => c.numbers = v.as_ptr(),
            Data::Integer(v) => c.integers = v.as_ptr(),
            Data::Boolean(v) => c.booleans = v.as_ptr().cast(),
            Data::Object(v) => c.objects = v.as_ptr(),
            Data::Text(offsets, text) => {
                c.offsets = offsets.as_ptr();
                c.text = text.as_ptr().cast();
            }
        }
        c
    }
}
