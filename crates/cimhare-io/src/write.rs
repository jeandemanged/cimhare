// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
use crate::header::{DCT, Field, Vocabulary};
use crate::read::parallel;
use crate::{Format, ttl_write, xml_write};
use cimhare_meta::{EndId, ProfileId};
use cimhare_store::{Dataset, InstanceId, ObjectId, Spelling, StatementValue};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

/// How the text looks. The statements are the same in both styles and in all formats.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Style {
    /// Like the source: its prefixes in their order, and identifiers as they were, if the format is
    /// the same. Objects are grouped by class, in source order within a class.
    #[default]
    Source,
    /// The same bytes for the same content and format, whatever the source looked like: prefixes of the
    /// profile set, objects sorted by class and identifier, properties sorted by IRI. The profiles
    /// decide between `rdf:ID` and `rdf:about`.
    Canonical,
}

/// Options of the writers. Use `..WriteOptions::default()` for the rest, as fields may be added.
#[derive(Clone, Default, Debug)]
pub struct WriteOptions {
    /// CIM/XML by default, whatever the format of the source.
    pub format: Format,
    /// Like the source by default.
    pub style: Style,
    /// Instances to write. `None` means all. Not used by [`write_instance`].
    pub instances: Option<Vec<InstanceId>>,
    /// Only instances with one of these profiles. `None` means all. Not used by [`write_instance`].
    pub profiles: Option<Vec<ProfileId>>,
    /// Which instances get a new header. Not used by [`write_instance`].
    pub headers: Headers,
    /// What to do with references that the files written and their dependencies do not define. Not
    /// used by [`write_instance`].
    pub check: Check,
}

/// Which instances get a new header when written.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Headers {
    /// Those that changed since they were read or last written.
    #[default]
    Auto,
    /// All.
    New,
    /// None: headers are written as they are, even if the data changed.
    Keep,
}

/// What to do with a reference that neither the file nor a file it depends on defines.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Check {
    /// Write, and report it.
    #[default]
    Warn,
    /// Write nothing: [`WriteError::Missing`].
    Fail,
    /// Do not check.
    Off,
}

/// What a write did, or would do.
#[derive(Clone, Default, Debug)]
#[non_exhaustive]
pub struct WriteReport {
    /// The files, in the order of the instances.
    pub files: Vec<Written>,
    /// References that neither the file nor a file it depends on defines.
    pub missing: Vec<Missing>,
    /// Model ids that files written depend on, but that no loaded instance has. References that could be
    /// in them are not reported.
    pub not_loaded: Vec<String>,
    /// Instances not written that depend on one that got a new model id: they still name the old one.
    pub stale: Vec<InstanceId>,
}

/// One file written.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Written {
    /// The instance.
    pub instance: InstanceId,
    /// File name.
    pub name: String,
    /// Model id written; `None` if the instance has no header.
    pub id: Option<String>,
    /// The model id it replaces, if it got a new header.
    pub supersedes: Option<String>,
    /// Whether it got a new header.
    pub new_header: bool,
}

/// A reference that neither its file nor a file it depends on defines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Missing {
    /// The file.
    pub instance: InstanceId,
    /// The object that refers.
    pub object: ObjectId,
    /// Its association end.
    pub end: EndId,
    /// The object referred to.
    pub target: ObjectId,
}

/// Writes one instance.
///
/// Floats get the shortest text that reads back as the same number, so `1.50` becomes `1.5`.
/// Everything else is as in the source, including undeclared properties and invalid values, except:
/// - what reading repaired with a warning stays repaired;
/// - a datatype (`rdf:datatype`) on a declared attribute is left out, as the profiles give it;
/// - comments are not kept.
///
/// In CIM/XML, references are written as `#_x`, or as `urn:uuid:x` if the source does so and the style
/// is [`Style::Source`].
///
/// The header is written as it was read, even if the data has been edited: [`write_dir`] and
/// [`write_zip`] renew the headers of edited files.
pub fn write_instance(
    dataset: &Dataset,
    instance: InstanceId,
    out: &mut dyn Write,
    options: &WriteOptions,
) -> Result<(), WriteError> {
    match options.format {
        Format::CimXml => xml_write::write(dataset, instance, out, options.style),
        Format::Turtle => ttl_write::write(dataset, instance, out, options.style, false),
        Format::TriG => ttl_write::write(dataset, instance, out, options.style, true),
        Format::Binary => Err(WriteError::WholeDataset),
    }
}

/// Writes the whole dataset into one file, in a format that holds a whole dataset: the binary
/// format. An existing file is not overwritten.
///
/// Headers are not renewed: the file is a copy of the dataset as it is, not a new model. The
/// journal is not saved. [`WriteOptions::format`] must be [`Format::Binary`]; the other options
/// do not apply.
pub fn write_file(
    dataset: &Dataset,
    file: impl AsRef<Path>,
    options: &WriteOptions,
) -> Result<(), WriteError> {
    if !options.format.is_whole_dataset() {
        return Err(WriteError::OneInstance);
    }
    let path = file.as_ref();
    create(path, |out| write_binary(dataset, out))
}

#[cfg(feature = "arrow")]
fn write_binary(dataset: &Dataset, out: &mut dyn Write) -> Result<(), WriteError> {
    dataset.write_binary(out).map_err(WriteError::Binary)
}
#[cfg(not(feature = "arrow"))]
fn write_binary(_: &Dataset, _: &mut dyn Write) -> Result<(), WriteError> {
    Err(WriteError::Binary(cimhare_store::BinaryError::Unsupported))
}

/// Writes one file per instance into a directory, which is created if needed. The names are those
/// of the sources, without their directories and with the extension of the format.
///
/// Existing files are never overwritten: if one exists, nothing is written.
///
/// Headers are renewed as [`WriteOptions::headers`] says, and kept in the dataset as one commit, so that
/// writing again gives the same ids. If the write fails, the dataset is unchanged.
pub fn write_dir(
    dataset: &mut Dataset,
    dir: impl AsRef<Path>,
    options: &WriteOptions,
) -> Result<WriteReport, WriteError> {
    let dir = dir.as_ref();
    let message = format!("Written to {}", dir.display());
    with_headers(dataset, options, &message, |ds, files| {
        write_files(ds, dir, files, options)
    })
}

fn write_files(
    dataset: &Dataset,
    dir: &Path,
    files: &[(InstanceId, String)],
    options: &WriteOptions,
) -> Result<(), WriteError> {
    let files: Vec<(InstanceId, PathBuf)> = files.iter().map(|(i, n)| (*i, dir.join(n))).collect();
    if let Some((_, p)) = files.iter().find(|(_, p)| p.symlink_metadata().is_ok()) {
        return Err(WriteError::Exists(p.display().to_string()));
    }
    std::fs::create_dir_all(dir).map_err(io_error(dir))?;
    let results = parallel(&files, 0, |(i, p)| {
        create(p, |out| write_instance(dataset, *i, out, options))
    });
    let failed = results.iter().any(Result::is_err);
    for ((_, p), _) in files
        .iter()
        .zip(&results)
        .filter(|(_, r)| failed && r.is_ok())
    {
        // all or nothing; the first error matters more than one from here
        let _ = std::fs::remove_file(p);
    }
    results.into_iter().collect()
}

/// Writes one zip file with a file per instance, named as in [`write_dir`]. In canonical style the
/// zip is also the same byte for byte. An existing file is not overwritten.
pub fn write_zip(
    dataset: &mut Dataset,
    file: impl AsRef<Path>,
    options: &WriteOptions,
) -> Result<WriteReport, WriteError> {
    let file = file.as_ref();
    let message = format!("Written to {}", file.display());
    with_headers(dataset, options, &message, |ds, files| {
        zip_files(ds, file, files, options)
    })
}

fn zip_files(
    dataset: &Dataset,
    file: &Path,
    files: &[(InstanceId, String)],
    options: &WriteOptions,
) -> Result<(), WriteError> {
    let mut files = files.to_vec();
    if options.style == Style::Canonical {
        files.sort_by(|a, b| a.1.cmp(&b.1));
    }
    create(file, |out| {
        let error = |e: zip::result::ZipError| io_error(file)(e.into());
        let mut zip = zip::ZipWriter::new_stream(out);
        for (i, name) in files {
            // without a time, so that the same content gives the same bytes
            let entry = zip::write::SimpleFileOptions::default()
                .last_modified_time(zip::DateTime::default());
            zip.start_file(name, entry).map_err(error)?;
            write_instance(dataset, i, &mut zip, options)?;
        }
        zip.finish().map_err(error)?;
        Ok(())
    })
}

pub(crate) fn io_error(path: &Path) -> impl Fn(io::Error) -> WriteError + '_ {
    |source| WriteError::Io {
        path: path.display().to_string(),
        source,
    }
}

/// Writes a new file. If that fails, no file is left.
///
/// # Errors
/// If the file exists, or cannot be written.
pub fn create(
    path: &Path,
    write: impl FnOnce(&mut dyn Write) -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    let file = File::create_new(path).map_err(|e| match e.kind() {
        io::ErrorKind::AlreadyExists => WriteError::Exists(path.display().to_string()),
        _ => io_error(path)(e),
    })?;
    let mut out = BufWriter::new(file);
    let result = write(&mut out).and_then(|()| out.flush().map_err(io_error(path)));
    if result.is_err() {
        drop(out);
        let _ = std::fs::remove_file(path);
    }
    result
}

/// The instances to write and their file names.
pub(crate) fn names(
    dataset: &Dataset,
    options: &WriteOptions,
) -> Result<Vec<(InstanceId, String)>, WriteError> {
    let mut seen = HashSet::new();
    let mut used = HashSet::new();
    let all = || dataset.instances().map(|i| i.id()).collect();
    let mut out = vec![];
    for i in options.instances.clone().unwrap_or_else(all) {
        if !seen.insert(i) {
            continue;
        }
        if dataset.is_removed(i) {
            return Err(WriteError::Removed(dataset.instance(i).info().name.clone()));
        }
        if let Some(p) = &options.profiles
            && !dataset
                .instance(i)
                .info()
                .profiles
                .iter()
                .any(|x| p.contains(x))
        {
            continue;
        }
        let name = file_name(&dataset.instance(i).info().name, i.index(), options.format);
        // many file systems do not distinguish case
        if !used.insert(name.to_lowercase()) {
            return Err(WriteError::SameName(name));
        }
        out.push((i, name));
    }
    Ok(out)
}
fn file_name(source: &str, index: usize, format: Format) -> String {
    let name = source.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let known = |x: &str| {
        let is = |e: &&str| e.eq_ignore_ascii_case(x);
        Format::all().iter().flat_map(|f| f.extensions()).any(is)
    };
    let stem = match name.rsplit_once('.') {
        Some((stem, x)) if known(x) => stem,
        _ => name,
    };
    let stem = if stem.trim_matches('.').is_empty() {
        format!("instance-{}", index + 1)
    } else {
        portable(stem)
    };
    format!("{stem}.{}", format.extensions()[0])
}

/// A name that all systems can have, so that files can go from one to another. Windows is the strictest: there,
/// `a:b` is a hidden part of the file `a`, and `NUL` is no file, also with an extension.
fn portable(name: &str) -> String {
    let bad = |c: char| c.is_control() || r#"<>:"|?*"#.contains(c);
    let name = name.replace(bad, "_");
    let first = name.split('.').next().unwrap_or("").trim_end();
    let first = first.to_ascii_uppercase();
    let numbered = |p: &str| {
        let n = first.strip_prefix(p).map(|n| n.chars().collect::<Vec<_>>());
        matches!(n.as_deref(), Some(['0'..='9' | '¹' | '²' | '³']))
    };
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&first.as_str());
    match device || numbered("COM") || numbered("LPT") {
        true => format!("_{name}"),
        false => name,
    }
}

/// What a write would do, without writing: which files, their headers, and the reference check. The new
/// model ids are drawn again by the write.
pub fn plan(dataset: &Dataset, options: &WriteOptions) -> Result<WriteReport, WriteError> {
    Ok(Plan::new(dataset, options)?.report)
}

/// Header statements that do not borrow the dataset.
pub(crate) type Statements = Vec<(String, OwnedValue)>;

/// The files to write, their new headers and the report.
pub(crate) struct Plan {
    pub files: Vec<(InstanceId, String)>,
    /// New headers: instance, model id, statements.
    pub headers: Vec<(InstanceId, Option<String>, Statements)>,
    pub report: WriteReport,
}

/// A header value that does not borrow the dataset.
#[derive(Clone)]
pub(crate) enum OwnedValue {
    Text(String, Option<String>, Option<String>),
    Iri(String),
    Object(ObjectId),
    Nested(Vec<(String, OwnedValue)>),
}
impl OwnedValue {
    /// `None` for a kind of value this writer does not know.
    pub(crate) fn of(v: &StatementValue<'_>) -> Option<OwnedValue> {
        Some(match v {
            StatementValue::Iri(m) => OwnedValue::Iri((*m).to_owned()),
            StatementValue::Object(o) => OwnedValue::Object(*o),
            StatementValue::Text {
                text,
                datatype,
                language,
            } => OwnedValue::Text(
                (*text).to_owned(),
                datatype.map(str::to_owned),
                language.map(str::to_owned),
            ),
            StatementValue::Nested(all) => OwnedValue::Nested(
                all.iter()
                    .map(|s| Some((s.predicate.to_owned(), OwnedValue::of(&s.value)?)))
                    .collect::<Option<_>>()?,
            ),
            _ => return None,
        })
    }
    pub(crate) fn get(&self) -> StatementValue<'_> {
        match self {
            OwnedValue::Text(text, datatype, language) => StatementValue::Text {
                text,
                datatype: datatype.as_deref(),
                language: language.as_deref(),
            },
            OwnedValue::Iri(m) => StatementValue::Iri(m),
            OwnedValue::Object(o) => StatementValue::Object(*o),
            OwnedValue::Nested(all) => StatementValue::Nested(
                all.iter()
                    .map(|(p, v)| cimhare_store::Statement {
                        predicate: p,
                        value: v.get(),
                    })
                    .collect(),
            ),
        }
    }
}

/// What a file gets when it is written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Renew {
    Nothing,
    /// A new header with the same model id.
    Header,
    /// A new header with a new model id.
    Model,
}

impl Plan {
    fn new(ds: &Dataset, options: &WriteOptions) -> Result<Plan, WriteError> {
        if options.format.is_whole_dataset() {
            return Err(WriteError::WholeDataset);
        }
        let files = names(ds, options)?;
        let renew = |i: InstanceId| {
            let inst = ds.instance(i);
            match options.headers {
                Headers::Auto if !inst.is_changed() && inst.is_published() => Renew::Nothing,
                Headers::Keep => Renew::Nothing,
                // a model id that nobody has yet stays
                _ if !inst.is_published() => Renew::Header,
                _ => Renew::Model,
            }
        };
        Plan::of(ds, files, options.check, &renew)
    }
    /// For these files. `renew` tells what each one gets, if it has a model id.
    pub fn of(
        ds: &Dataset,
        files: Vec<(InstanceId, String)>,
        checked: Check,
        renew: &dyn Fn(InstanceId) -> Renew,
    ) -> Result<Plan, WriteError> {
        let written: HashSet<InstanceId> = files.iter().map(|f| f.0).collect();
        let renew = |i: InstanceId| match ds.instance(i).info().model {
            Some(_) if written.contains(&i) => renew(i),
            _ => Renew::Nothing,
        };
        // the model id of each instance after the write; new ids first, as dependencies refer to them
        let mut after: HashMap<InstanceId, String> = HashMap::new();
        for inst in ds.instances() {
            if let Some(m) = &inst.info().model {
                let id = match renew(inst.id()) == Renew::Model {
                    true => {
                        cimhare_store::new_uuid().map_err(|e| WriteError::Edit(e.to_string()))?
                    }
                    false => m.clone(),
                };
                after.insert(inst.id(), id);
            }
        }
        let models = Models::new(ds, &after);
        let mut headers = vec![];
        let mut report = WriteReport::default();
        for (i, name) in &files {
            let inst = ds.instance(*i);
            let new_header = renew(*i) != Renew::Nothing;
            let id = after.get(i).cloned();
            let supersedes = match (new_header && inst.is_published(), &inst.info().model) {
                (true, Some(old)) => Some(old.clone()),
                _ => None,
            };
            if new_header {
                let statements = new_statements(ds, *i, supersedes.as_deref(), &models)?;
                headers.push((*i, id.clone(), statements));
            }
            report.files.push(Written {
                instance: *i,
                name: name.clone(),
                id,
                supersedes,
                new_header,
            });
        }
        // files not written that name a model by an id it will not have
        for inst in ds.instances().filter(|i| !written.contains(&i.id())) {
            let stale = models.depends(inst.id()).iter().any(|m| {
                let now = models.find(m).and_then(|j| after.get(&j));
                now.is_some_and(|now| now != m)
            });
            if stale {
                report.stale.push(inst.id());
            }
        }
        if checked != Check::Off {
            check(ds, &files, &models, &mut report);
        }
        Ok(Plan {
            files,
            headers,
            report,
        })
    }
}

/// Which loaded instance a model id names: its own, one that it had, or one that it superseded.
struct Models {
    by_id: HashMap<String, InstanceId>,
    after: HashMap<InstanceId, String>,
    depends: HashMap<InstanceId, Vec<String>>,
}
impl Models {
    fn new(ds: &Dataset, after: &HashMap<InstanceId, String>) -> Models {
        let mut by_id = HashMap::new();
        let mut depends = HashMap::new();
        for inst in ds.instances() {
            if let Some(m) = &inst.info().model {
                by_id.insert(m.clone(), inst.id());
            }
        }
        for inst in ds.instances() {
            for m in &inst.info().earlier {
                by_id.entry(m.clone()).or_insert(inst.id());
            }
        }
        for inst in ds.instances() {
            let mut d = vec![];
            for s in inst.header() {
                if let StatementValue::Iri(m) = s.value {
                    match Vocabulary::field(s.predicate) {
                        Some(Field::Supersedes) => {
                            by_id.entry(m.to_owned()).or_insert(inst.id());
                        }
                        Some(Field::DependentOn) => d.push(m.to_owned()),
                        _ => {}
                    }
                }
            }
            depends.insert(inst.id(), d);
        }
        Models {
            by_id,
            after: after.clone(),
            depends,
        }
    }
    fn find(&self, id: &str) -> Option<InstanceId> {
        self.by_id.get(id).copied()
    }
    /// The id to write for a dependency: that of the instance after the write, if loaded.
    fn current(&self, id: &str) -> String {
        let now = self.find(id).and_then(|i| self.after.get(&i));
        now.cloned().unwrap_or_else(|| id.to_owned())
    }
    fn depends(&self, i: InstanceId) -> &[String] {
        self.depends.get(&i).map_or(&[], Vec::as_slice)
    }
}

/// The header of an instance with a new creation time, version, `Supersedes` and dependencies.
fn new_statements(
    ds: &Dataset,
    instance: InstanceId,
    supersedes: Option<&str>,
    models: &Models,
) -> Result<Vec<(String, OwnedValue)>, WriteError> {
    let inst = ds.instance(instance);
    let vocabulary = Vocabulary::of_instance(inst);
    let identifier = format!("{DCT}identifier");
    let text = |t: String| OwnedValue::Text(t, None, None);
    let mut out = vec![];
    let mut created = false;
    for s in inst.header() {
        let value = match (Vocabulary::field(s.predicate), s.value) {
            (Some(Field::Created), StatementValue::Text { datatype, .. }) => {
                created = true;
                OwnedValue::Text(crate::header::now(), datatype.map(str::to_owned), None)
            }
            (Some(Field::Supersedes), _) if supersedes.is_some() => continue,
            (
                Some(Field::Version),
                StatementValue::Text {
                    text: t,
                    datatype,
                    language,
                },
            ) if supersedes.is_some() => {
                let owned = |o: Option<&str>| o.map(str::to_owned);
                OwnedValue::Text(next_version(t), owned(datatype), owned(language))
            }
            (Some(Field::DependentOn), StatementValue::Iri(m)) => {
                OwnedValue::Iri(models.current(m))
            }
            // the identifier of a DCAT header is the model id without `urn:uuid:`
            (None, StatementValue::Text { .. }) if s.predicate == identifier => {
                let id = models.after.get(&instance).or(inst.info().model.as_ref());
                let id = id.map_or("", |m| m.strip_prefix("urn:uuid:").unwrap_or(m));
                text(id.to_owned())
            }
            (_, v) => OwnedValue::of(&v).ok_or_else(|| {
                WriteError::Edit(format!(
                    "{}: a header value of an unknown kind",
                    s.predicate
                ))
            })?,
        };
        out.push((s.predicate.to_owned(), value));
    }
    if !created {
        let p = vocabulary.predicate(Field::Created);
        out.insert(0, (p, text(crate::header::now())));
    }
    if let Some(old) = supersedes {
        let p = vocabulary.predicate(Field::Supersedes);
        out.push((p, OwnedValue::Iri(old.to_owned())));
    }
    Ok(out)
}

/// `001` gives `002`; text that is not a whole number stays.
pub(crate) fn next_version(v: &str) -> String {
    let t = v.trim();
    match t.parse::<u64>() {
        Ok(n) if t.bytes().all(|b| b.is_ascii_digit()) => format!("{:0w$}", n + 1, w = t.len()),
        _ => v.to_owned(),
    }
}

/// Finds the references of the files written that neither they nor their dependencies define.
fn check(ds: &Dataset, files: &[(InstanceId, String)], models: &Models, report: &mut WriteReport) {
    let mut defined: HashMap<ObjectId, Vec<InstanceId>> = HashMap::new();
    let mut not_loaded: Vec<String> = vec![];
    for (i, _) in files {
        // the file and what it depends on, directly or not; without a header, the files written with it
        let mut allowed = vec![*i];
        if ds.instance(*i).info().model.is_none() {
            allowed.extend(files.iter().map(|f| f.0).filter(|f| f != i));
        }
        let mut open = false;
        let mut k = 0;
        while k < allowed.len() {
            for m in models.depends(allowed[k]) {
                match models.find(m) {
                    Some(d) if !allowed.contains(&d) => allowed.push(d),
                    Some(_) => {}
                    None => {
                        open = true;
                        if !not_loaded.contains(m) {
                            not_loaded.push(m.clone());
                        }
                    }
                }
            }
            k += 1;
        }
        for f in ds.instance(*i).fragments() {
            for (end, target) in f.references() {
                let by = defined.entry(target).or_insert_with(|| {
                    let o = ds.object_by_id(target);
                    let defines = |f: &cimhare_store::Fragment<'_>| {
                        let class = f.class().map(|c| c.id());
                        let by_profile = |c| f.instance().profiles().any(|p| p.defines(c));
                        f.spelling() == Spelling::Id || class.is_some_and(by_profile)
                    };
                    o.fragments()
                        .filter(defines)
                        .map(|f| f.instance().id())
                        .collect()
                });
                let found = by.iter().any(|d| allowed.contains(d));
                // with a dependency not loaded, only what is defined elsewhere is known to be missing
                if !found && !(open && by.is_empty()) {
                    report.missing.push(Missing {
                        instance: *i,
                        object: f.object().id(),
                        end,
                        target,
                    });
                }
            }
        }
    }
    report.not_loaded = not_loaded;
}

/// Plans, renews the headers in the dataset, writes, and commits; undoes the headers if writing fails.
fn with_headers(
    ds: &mut Dataset,
    options: &WriteOptions,
    message: &str,
    write: impl FnOnce(&Dataset, &[(InstanceId, String)]) -> Result<(), WriteError>,
) -> Result<WriteReport, WriteError> {
    let plan = Plan::new(ds, options)?;
    if options.check == Check::Fail && !plan.report.missing.is_empty() {
        return Err(WriteError::Missing(plan.report.missing));
    }
    let mut t = ds.edit();
    for (i, id, statements) in &plan.headers {
        let header: Vec<(&str, StatementValue<'_>)> = statements
            .iter()
            .map(|(p, v)| (p.as_str(), v.get()))
            .collect();
        t.set_header(*i, id.as_deref(), &header);
    }
    for (i, _) in &plan.files {
        t.written(*i);
    }
    write(t.dataset(), &plan.files)?;
    t.commit_with(message)
        .map_err(|e| WriteError::Edit(e.to_string()))?;
    Ok(plan.report)
}

/// Why nothing could be written.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WriteError {
    /// The output cannot be written.
    #[error("{path}: {source}")]
    Io {
        /// The path, or the name of the instance.
        path: String,
        /// The cause.
        source: std::io::Error,
    },
    /// The output file exists.
    #[error("{0} exists")]
    Exists(String),
    /// Two instances have the same file name.
    #[error("two instances are named {0}")]
    SameName(String),
    /// The instance is no longer in the dataset.
    #[error("the file {0} was removed from the dataset")]
    Removed(String),
    /// [`write_differences`](crate::write_differences) cannot use the checkpoint, the base or an option.
    #[error("{0}")]
    Unsuitable(String),
    /// A difference model has no model to start from, or cannot say what changed.
    #[error("{file}: {message}")]
    Difference {
        /// Name of the file.
        file: String,
        /// Why.
        message: String,
    },
    /// References that neither their file nor a file it depends on defines, with [`Check::Fail`].
    #[error("{} references that the files written and their dependencies do not define", .0.len())]
    Missing(Vec<Missing>),
    /// The new headers could not be kept in the dataset.
    #[error("cannot keep the new headers: {0}")]
    Edit(String),
    /// [`write_dir`], [`write_zip`] and [`write_instance`] write one file per instance, which a format
    /// for whole datasets cannot do: use [`write_file`].
    #[error("this format holds a whole dataset: write it with write_file")]
    WholeDataset,
    /// [`write_file`] needs a format that holds a whole dataset.
    #[error("this format holds one instance per file: write it with write_dir or write_zip")]
    OneInstance,
    /// The binary file cannot be written.
    #[error("{0}")]
    Binary(cimhare_store::BinaryError),
    /// Something the format cannot express, such as a control character in XML.
    #[error("{object}: {message}")]
    NotRepresentable {
        /// IRI of the object.
        object: String,
        /// What it is, with the property.
        message: String,
    },
}
