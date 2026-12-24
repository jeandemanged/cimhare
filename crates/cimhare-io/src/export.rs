// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Writes difference models.

use crate::difference::key;
use crate::header::{Field, Header, Vocabulary};
use crate::write::{OwnedValue, Plan, Renew, Statements, create, io_error, names, next_version};
use crate::{Check, Format, Headers, Style, WriteError, WriteOptions, WriteReport, xml_write};
use cimhare_store::{
    Checkpoint, Dataset, Difference, EditError, Instance, InstanceId, Statement, StatementValue,
    Unsayable,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Where the difference models of [`write_differences`] start.
#[derive(Clone, Copy, Debug)]
pub enum Base<'d> {
    /// The state at a checkpoint.
    Since(Checkpoint),
    /// The files of another dataset with the same profile set. Files are paired by their profiles and
    /// modeling authority set. For files chosen with [`WriteOptions::instances`], the same profiles are
    /// enough if only one file of the base has them.
    Dataset(&'d Dataset),
}

/// The model that a difference starts from.
struct Start {
    id: String,
    earlier: Vec<String>,
    version: Option<String>,
}

fn refuse(file: &str, message: impl Into<String>) -> WriteError {
    WriteError::Difference {
        file: file.to_owned(),
        message: message.into(),
    }
}
/// A header without an identifier has an empty one.
fn model(id: Option<&str>) -> Option<&str> {
    id.filter(|id| !id.is_empty())
}
fn edit(e: EditError) -> WriteError {
    WriteError::Unsuitable(e.to_string())
}

/// Writes a CIM/XML difference model for each file that is not the same as in the base:
/// `dm:DifferenceModel`, or `dcatcim:DifferenceSet` for a file with a DCAT header. They go into a new zip
/// if the path ends in `.zip`, otherwise into a directory, which is created if needed. `EQ.xml` gives
/// `EQ_diff.xml`. Existing files are never overwritten.
///
/// - A difference supersedes the model of the base, which must be one that others can have: as read, or
///   as last written.
/// - It has the model id and header of the file. If the file changed since it was read or written, both
///   are renewed first as [`write_dir`](crate::write_dir) does, and kept in the dataset as one commit.
///   They are also renewed if the id is one that the base has or had.
///   Writing the way back after an undo is such a commit too, so that the undone ones cannot be redone.
/// - A file without counterpart is an error, unless [`WriteOptions::instances`] or
///   [`WriteOptions::profiles`] leave it out.
///
/// Files that say the same are left out, also if their headers differ; if there are no others, nothing is
/// written. Of the options, `format` and `headers` must have their defaults; `check` is for the whole files, not only for what changed.
///
/// A difference cannot say everything that a file can: new or removed objects without a class, and further
/// classes for an object that has one, or a second value where one is allowed, are errors.
///
/// If it fails, nothing is written and the dataset is unchanged.
pub fn write_differences(
    dataset: &mut Dataset,
    base: Base<'_>,
    path: impl AsRef<Path>,
    options: &WriteOptions,
) -> Result<WriteReport, WriteError> {
    let path = path.as_ref();
    let ds = &*dataset;
    if options.format != Format::CimXml || options.headers != Headers::Auto {
        let message = "difference models are CIM/XML, and get a new header only if they need one";
        return Err(WriteError::Unsuitable(message.into()));
    }
    let mut files = names(ds, options)?;
    let mut all = match base {
        Base::Since(checkpoint) => since(ds, checkpoint, &files, options)?,
        Base::Dataset(old) => between(ds, old, &files, options)?,
    };
    files.retain(|f| all.contains_key(&f.0));
    for (i, name) in &mut files {
        if let Some((object, why)) = all.get(i).and_then(|(_, d)| d.unsayable.first()) {
            let why = match why {
                Unsayable::NoClass => "a new or removed object without a class",
                Unsayable::Classes => "an object with several classes that gets another one",
                Unsayable::Values => "a second value of a property that can have only one",
            };
            let message = format!("{}: {why}, which a difference cannot say", object.iri());
            return Err(refuse(name, message));
        }
        if model(ds.instance(*i).info().model.as_deref()).is_none() {
            let message = "it has no model id, which a difference needs";
            return Err(refuse(name, message));
        }
        let stem = name.strip_suffix(".xml").unwrap_or(name);
        *name = format!("{stem}_diff.xml");
    }
    let renew = |i: InstanceId| {
        let inst = ds.instance(i);
        let known = |s: &Start, id: &String| {
            let mut ids = s.earlier.iter().chain([&s.id]);
            ids.any(|x| key(x) == key(id))
        };
        let id = inst.info().model.as_ref();
        let taken = all.get(&i).zip(id).is_some_and(|(s, id)| known(&s.0, id));
        match inst.is_published() {
            _ if taken => Renew::Model,
            false => Renew::Header,
            true if inst.is_changed() => Renew::Model,
            true => Renew::Nothing,
        }
    };
    let mut plan = Plan::of(ds, files, options.check, &renew)?;
    if options.check == Check::Fail && !plan.report.missing.is_empty() {
        return Err(WriteError::Missing(plan.report.missing));
    }
    for (i, _, header) in &mut plan.headers {
        if let Some(v) = all.get(i).and_then(|(s, _)| s.version.as_deref()) {
            raise_version(header, v);
        }
    }
    let new: HashMap<InstanceId, &Statements> = plan.headers.iter().map(|h| (h.0, &h.2)).collect();
    let mut documents = vec![];
    for f in &mut plan.report.files {
        let Some((start, difference)) = all.remove(&f.instance) else {
            continue;
        };
        let header = match new.get(&f.instance) {
            Some(h) => (*h).clone(),
            None => {
                let own = ds.instance(f.instance).header();
                let own = own.map(|s| Some((s.predicate.to_owned(), OwnedValue::of(&s.value)?)));
                let own: Option<Statements> = own.collect();
                own.ok_or_else(|| refuse(&f.name, "a header value of an unknown kind"))?
            }
        };
        let header = superseding(header, &start.id);
        f.supersedes = Some(start.id);
        let id = f.id.clone().unwrap_or_default();
        documents.push((f.instance, f.name.clone(), id, header, difference));
    }
    let write = |d: &(InstanceId, String, String, Statements, Difference<'_>),
                 out: &mut dyn std::io::Write| {
        let document = xml_write::Document {
            instance: ds.instance(d.0),
            id: &d.2,
            header: &d.3,
            difference: &d.4,
        };
        xml_write::write_difference(&document, out, options.style)
    };
    if documents.is_empty() {
        return Ok(plan.report);
    }
    let mut made: Vec<PathBuf> = vec![];
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
    {
        let mut order: Vec<_> = documents.iter().collect();
        if options.style == Style::Canonical {
            order.sort_by(|a, b| a.1.cmp(&b.1));
        }
        create(path, |out| {
            let error = |e: zip::result::ZipError| io_error(path)(e.into());
            let mut zip = zip::ZipWriter::new_stream(out);
            for d in order {
                // without a time, so that the same content gives the same bytes
                let entry = zip::write::SimpleFileOptions::default()
                    .last_modified_time(zip::DateTime::default());
                zip.start_file(d.1.as_str(), entry).map_err(error)?;
                write(d, &mut zip)?;
            }
            zip.finish().map_err(error)?.flush().map_err(io_error(path))
        })?;
        made.push(path.to_owned());
    } else {
        let paths: Vec<_> = documents.iter().map(|d| path.join(&d.1)).collect();
        if let Some(p) = paths.iter().find(|p| p.symlink_metadata().is_ok()) {
            return Err(WriteError::Exists(p.display().to_string()));
        }
        std::fs::create_dir_all(path).map_err(io_error(path))?;
        for (d, p) in documents.iter().zip(paths) {
            if let Err(e) = create(&p, |out| write(d, out)) {
                remove(&made);
                return Err(e);
            }
            made.push(p);
        }
    }
    drop(documents);
    let Plan {
        headers, report, ..
    } = plan;
    if !headers.is_empty() {
        let mut t = dataset.edit();
        for (i, id, statements) in &headers {
            let header: Vec<_> = statements
                .iter()
                .map(|(p, v)| (p.as_str(), v.get()))
                .collect();
            t.set_header(*i, id.as_deref(), &header);
            t.written(*i);
        }
        let message = format!("Differences written to {}", path.display());
        if let Err(e) = t.commit_with(&message) {
            remove(&made);
            return Err(WriteError::Edit(e.to_string()));
        }
    }
    Ok(report)
}

/// All or nothing; the error that led here matters more than one from this.
fn remove(files: &[PathBuf]) {
    for f in files {
        let _ = std::fs::remove_file(f);
    }
}

fn version<'s>(mut header: impl Iterator<Item = Statement<'s>>) -> Option<String> {
    header.find_map(|s| match s.value {
        StatementValue::Text { text, .. }
            if Vocabulary::field(s.predicate) == Some(Field::Version) =>
        {
            Some(text.to_owned())
        }
        _ => None,
    })
}
/// Makes the version of a new header higher than that of the model it supersedes. After an undo it is not.
fn raise_version(header: &mut Statements, start: &str) {
    let number = |v: &str| v.trim().parse::<u64>().ok();
    for (p, value) in header {
        if let OwnedValue::Text(own, ..) = value
            && Vocabulary::field(p) == Some(Field::Version)
            && let (Some(a), Some(b)) = (number(own), number(start))
            && a <= b
        {
            *own = next_version(start);
        }
    }
}

/// The header with only this model as the one it supersedes.
fn superseding(mut header: Statements, id: &str) -> Statements {
    let is = |s: &(String, OwnedValue)| Vocabulary::field(&s.0) == Some(Field::Supersedes);
    let vocabulary = Vocabulary::of(header.iter().map(|s| s.0.as_str()));
    // DCAT has two words for it
    let predicate = header.iter().find(|s| is(s)).map(|s| s.0.clone());
    let predicate = predicate.unwrap_or_else(|| vocabulary.predicate(Field::Supersedes));
    header.retain(|s| !is(s));
    header.push((predicate, OwnedValue::Iri(id.to_owned())));
    header
}

type Found<'d> = BTreeMap<InstanceId, (Start, Difference<'d>)>;

/// Whether the caller asks for a file with these profiles, if it names no files.
fn is_asked(instance: Instance<'_>, options: &WriteOptions) -> bool {
    let own = &instance.info().profiles;
    let asked = options.profiles.as_ref();
    options.instances.is_none() && asked.is_none_or(|p| own.iter().any(|x| p.contains(x)))
}

fn since<'d>(
    ds: &'d Dataset,
    checkpoint: Checkpoint,
    files: &[(InstanceId, String)],
    options: &WriteOptions,
) -> Result<Found<'d>, WriteError> {
    let (added, removed) = ds.instances_since(checkpoint).map_err(edit)?;
    if let Some((_, name)) = files.iter().find(|f| added.contains(&f.0)) {
        let message = "it was added after the checkpoint, which a difference cannot say; \
                       write it as a file, and choose the others here";
        return Err(refuse(name, message));
    }
    for i in removed {
        // reading it was undone: it is not known any more
        let known = i < ds.next_instance();
        if known && !is_asked(ds.instance(i), options)
            || !known && (options.instances.is_some() || options.profiles.is_some())
        {
            continue;
        }
        let name = if known {
            ds.instance(i).info().name.as_str()
        } else {
            "a file"
        };
        let message = "it was removed after the checkpoint, which a difference cannot say; \
                       choose the other files";
        return Err(refuse(name, message));
    }
    let mut out = Found::new();
    let mut all = ds.differences_since(checkpoint).map_err(edit)?;
    for (i, _) in files {
        let Some(d) = all.remove(i) else { continue };
        let start = ds.start_of(checkpoint, *i).map_err(edit)?;
        let name = &ds.instance(*i).info().name;
        let from = model(start.model).ok_or_else(|| {
            refuse(
                name,
                "it had no model id at the checkpoint, which a difference needs",
            )
        })?;
        if start.is_changed || !start.is_published {
            let message = "it was already changed at the checkpoint, so that nobody has the model to start \
                           from; write it before the checkpoint";
            return Err(refuse(name, message));
        }
        let start = Start {
            id: from.to_owned(),
            earlier: start.earlier.to_vec(),
            version: version(start.header.into_iter()),
        };
        out.insert(*i, (start, d));
    }
    Ok(out)
}

fn between<'d>(
    ds: &'d Dataset,
    old: &'d Dataset,
    files: &[(InstanceId, String)],
    options: &WriteOptions,
) -> Result<Found<'d>, WriteError> {
    if !ds.has_profiles_of(old) {
        let message = "the base has other profiles, or another version of them";
        return Err(refuse(ds.profile_set().name(), message));
    }
    struct Kind<'d> {
        instance: Instance<'d>,
        profiles: Vec<cimhare_meta::ProfileId>,
        /// URIs in the header that the profile set does not know.
        unknown: Vec<&'d str>,
        authority: Option<&'d str>,
    }
    let kind = |instance: Instance<'d>| {
        let mut profiles = instance.info().profiles.clone();
        profiles.sort_unstable();
        profiles.dedup();
        let header = Header::of(instance).unwrap_or_default();
        let mut unknown = header.profiles;
        unknown.retain(|u| ds.profile_set().profile_by_uri(u).is_none());
        unknown.sort_unstable();
        unknown.dedup();
        Kind {
            instance,
            profiles,
            unknown,
            authority: header.modeling_authority_set,
        }
    };
    let all: Vec<_> = old.instances().map(kind).collect();
    let mut taken: HashSet<InstanceId> = HashSet::new();
    let mut out = Found::new();
    for (i, _) in files {
        let new = kind(ds.instance(*i));
        let name = &new.instance.info().name;
        if options.instances.is_none() && new.profiles.is_empty() && new.unknown.is_empty() {
            let message = "its header names no profile, so there is no telling which file of the base it \
                           goes with; choose the files to compare";
            return Err(refuse(name, message));
        }
        let same = |k: &&Kind<'_>| k.profiles == new.profiles && k.unknown == new.unknown;
        let mut found: Vec<_> = all.iter().filter(same).collect();
        // one that does not say its authority can be of any, and so can one that the caller chose
        found.retain(|k| {
            options.instances.is_some()
                || k.authority == new.authority
                || k.authority.xor(new.authority).is_some()
        });
        if found.iter().any(|k| k.authority == new.authority) {
            found.retain(|k| k.authority == new.authority);
        }
        let [one] = found[..] else {
            let message = if found.is_empty() {
                "no file of the base has the same profiles and modeling authority set; choose the files \
                 to compare, or write it as a file"
                    .to_owned()
            } else {
                let names = found.iter().map(|k| k.instance.info().name.as_str());
                format!(
                    "several files of the base have the same profiles and modeling authority set: {}; \
                     read only one of them",
                    names.collect::<Vec<_>>().join(", ")
                )
            };
            return Err(refuse(name, message));
        };
        let from = one.instance;
        let base = &from.info().name;
        if !taken.insert(from.id()) {
            let message = format!(
                "another file has the same profiles and modeling authority set, so that both start \
                 from {base}; choose one of them"
            );
            return Err(refuse(name, message));
        }
        let d = new.instance.difference_from(from);
        if d.is_empty() {
            continue;
        }
        if from.is_changed() || !from.is_published() {
            let message = "it was changed since it was read or written, so that nobody has the model to \
                           start from; write it before";
            return Err(refuse(base, message));
        }
        let id = model(from.info().model.as_deref()).map(str::to_owned);
        let id = id.ok_or_else(|| refuse(base, "it has no model id, which a difference needs"))?;
        let start = Start {
            id,
            earlier: from.info().earlier.clone(),
            version: version(from.header()),
        };
        out.insert(*i, (start, d));
    }
    let left = all.iter().map(|k| k.instance);
    let mut left = left.filter(|i| !taken.contains(&i.id()) && is_asked(*i, options));
    if let Some(i) = left.next() {
        let message =
            "only the base has such a file, which a difference cannot say; choose the others";
        return Err(refuse(&i.info().name, message));
    }
    Ok(out)
}
