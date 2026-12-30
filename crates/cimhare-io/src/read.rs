// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
use crate::fill::{Fill, Head, Id};
use crate::input::{self, Source};
use crate::{DifferenceConflict, DifferenceOptions, Format, cimxml, difference, ttl};
use cimhare_meta::{ProfileSet, Registry, SourceLocation};
use cimhare_store::{
    BinaryError, Dataset, InstanceBuilder, InstanceId, InstanceInfo, Loader, Misfit, Problem,
};
use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Where to read from.
#[derive(Clone, Debug)]
pub enum Input {
    /// - A model file, in any [`Format`].
    /// - A `.zip` file: all model files in it, also in zip files inside it.
    /// - A directory: the model and `.zip` files directly in it, by name.
    ///
    /// In zip files and directories, only files with the extension of a format are read. The formats
    /// can be mixed.
    Path(PathBuf),
    /// A file in memory: a model or a zip.
    Bytes {
        /// Name for messages. Its extension, if any, helps to find the format.
        name: String,
        /// Content.
        data: Vec<u8>,
    },
}

impl Input {
    /// An [`Input::Path`].
    pub fn path(path: impl Into<PathBuf>) -> Self {
        Self::Path(path.into())
    }
}

/// What to do with files that break the rules.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Mode {
    /// Repair what can be repaired, and give a [`Warning`] for each repair.
    #[default]
    Tolerant,
    /// The first thing that would be a warning is an error.
    Strict,
}

/// Options of [`read`]. Use `..ReadOptions::default()` for the rest, as fields may be added.
#[derive(Clone, Default, Debug)]
pub struct ReadOptions {
    /// Tolerant by default.
    pub mode: Mode,
    /// Name of the profile set. By default it is found from the profile URIs in the headers, or
    /// from the namespaces if there are none.
    pub profile_set: Option<String>,
    /// Format of all files. By default it is found for each file, see [`Format::detect`].
    pub format: Option<Format>,
    /// Namespaces to replace: as written, as in the profile set. Each file that uses one gives a
    /// warning, and is written again with the namespace it used. Besides these, a profile set that
    /// defines `http://iec.ch/TC57/CIM100#` reads `https://cim.ucaiug.io/ns#` as it (and the same for
    /// `CIM100-European`), unless it defines that namespace itself.
    pub namespace_aliases: Vec<(String, String)>,
    /// Number of threads; 0 means one per core. Never changes the result.
    pub threads: usize,
    /// For [`read_more`]: the new files are one commit of the journal, which undo removes, if a
    /// checkpoint is held. See [`Dataset::record_load`].
    pub record: bool,
    /// How to apply the difference models among the inputs.
    pub difference: DifferenceOptions,
}

/// Result of [`read`].
#[derive(Debug)]
pub struct Loaded {
    /// The model. Each file is one instance, in input order.
    pub dataset: Dataset,
    /// What was odd in single files, in input order.
    pub warnings: Vec<Warning>,
    /// What was odd once the files were put together.
    pub problems: Vec<Problem>,
    /// Where difference models did not fit, with [`OnConflict::Ignore`](crate::OnConflict::Ignore).
    pub conflicts: Vec<DifferenceConflict>,
}

/// Reads files into a new dataset, in parallel.
///
/// All files must belong to one profile set of the registry. If one file fails, the whole call
/// fails.
///
/// Difference models among the files are applied to the others once those are loaded, see
/// [`apply`](crate::apply). They are no instances themselves. Their order, and the models they change, are
/// decided from the headers, before any object is read.
///
/// The name of an instance is its path. For a file in a zip it is `grid.zip/EQ.xml`.
pub fn read(
    registry: &Registry,
    inputs: &[Input],
    options: &ReadOptions,
) -> Result<Loaded, ReadError> {
    let mut sources = input::collect(inputs, options.format)?;
    if let Some(at) = sources.iter().position(|s| s.format.is_whole_dataset()) {
        let whole = sources.remove(at);
        if let Some(other) = sources.iter().find(|s| s.format.is_whole_dataset()) {
            return Err(ReadError::WholeDataset(other.name.clone()));
        }
        let dataset = read_whole(registry, &whole, options)?;
        if sources.is_empty() {
            return Ok(Loaded {
                dataset,
                warnings: vec![],
                problems: vec![],
                conflicts: vec![],
            });
        }
        return more(dataset, &sources, options).map_err(|b| b.1);
    }
    let (heads, differences) = difference::split(heads(&sources, options)?);
    let set = match &options.profile_set {
        Some(n) => registry
            .get(n)
            .ok_or_else(|| ReadError::UnknownProfileSet(n.clone()))?,
        // a single set is used whatever the headers say; they only choose between several
        None if registry.profile_sets().len() == 1 => {
            registry.profile_sets().next().ok_or(ReadError::NoModel)?
        }
        None => find_set(
            registry,
            &sources,
            heads.iter().chain(&differences),
            options,
        )?,
    };
    let first = InstanceId::from_index(0);
    let steps = plan(vec![], first, &sources, &heads, &differences, set, options)?;
    let differences = difference::read(&sources, differences, set, options)?;
    let same = same_models(&[], &sources, &heads, options)?;
    let (parts, mut warnings) = fill_all(&sources, heads, set, options)?;
    warnings.extend(same);
    let mut loaded = finish(Loader::new(Arc::clone(set)), parts, warnings);
    apply_differences(&mut loaded, differences, steps, options)?;
    Ok(loaded)
}

/// Plans the differences read with models, which come after those already `loaded` and get ids from `first`.
fn plan(
    mut loaded: Vec<difference::Model>,
    first: InstanceId,
    sources: &[Source<'_>],
    heads: &[(usize, Head)],
    differences: &[(usize, Head)],
    set: &ProfileSet,
    options: &ReadOptions,
) -> Result<Vec<difference::Step>, ReadError> {
    let new = |(at, (i, h)): (usize, &(usize, Head))| {
        let id = InstanceId::from_index((first.index() + at) as u32);
        difference::Model::new(id, &sources[*i], h, set)
    };
    loaded.extend(heads.iter().enumerate().map(new));
    difference::plan(loaded, sources, differences, set, options)
}

/// Applies the differences that were read with the models.
fn apply_differences(
    loaded: &mut Loaded,
    differences: Vec<difference::Difference>,
    steps: Vec<difference::Step>,
    options: &ReadOptions,
) -> Result<(), ReadError> {
    if !differences.is_empty() {
        let done = difference::apply_all(&mut loaded.dataset, differences, steps, options)?;
        loaded.warnings.extend(done.warnings);
        loaded.conflicts = done.conflicts;
    }
    Ok(())
}

/// Adds files to a dataset, for example SV to a loaded grid. Object ids stay valid.
///
/// Difference models among the files are applied to the whole dataset, as a commit of their own.
///
/// The profile set is that of the dataset. [`ReadOptions::profile_set`] is ignored. If it fails,
/// the dataset is returned unchanged with the error.
pub fn read_more(
    dataset: Dataset,
    inputs: &[Input],
    options: &ReadOptions,
) -> Result<Loaded, Box<(Dataset, ReadError)>> {
    let sources = match input::collect(inputs, options.format) {
        Ok(s) => s,
        Err(e) => return Err(Box::new((dataset, e))),
    };
    if let Some(s) = sources.iter().find(|s| s.format.is_whole_dataset()) {
        let e = ReadError::WholeDataset(s.name.clone());
        return Err(Box::new((dataset, e)));
    }
    more(dataset, &sources, options)
}

fn more(
    dataset: Dataset,
    sources: &[Source<'_>],
    options: &ReadOptions,
) -> Result<Loaded, Box<(Dataset, ReadError)>> {
    let first = dataset.next_instance();
    let parts = || {
        let (heads, differences) = difference::split(heads(sources, options)?);
        let set = dataset.profile_set();
        let loaded = dataset.instances().map(|i| difference::Model::loaded(&i));
        let steps = plan(
            loaded.collect(),
            first,
            sources,
            &heads,
            &differences,
            set,
            options,
        )?;
        let differences = difference::read(sources, differences, set, options)?;
        let known: Vec<_> = dataset.instances().map(|i| i.info()).collect();
        let same = same_models(&known, sources, &heads, options)?;
        let (parts, mut warnings) = fill_all(sources, heads, set, options)?;
        warnings.extend(same);
        Ok((parts, warnings, differences, steps))
    };
    let ids = dataset.id_count();
    match parts() {
        Ok((parts, warnings, differences, steps)) => {
            let any = !parts.is_empty();
            let mut loaded = finish(Loader::extend(dataset), parts, warnings);
            let record = options.record && any;
            if record {
                loaded
                    .dataset
                    .prepare_load(first, options.difference.message.as_deref());
            }
            if let Err(e) = apply_differences(&mut loaded, differences, steps, options) {
                loaded.dataset.unload(first, ids);
                return Err(Box::new((loaded.dataset, e)));
            }
            if record {
                loaded.dataset.confirm_load();
            }
            Ok(loaded)
        }
        Err(e) => Err(Box::new((dataset, e))),
    }
}

/// Reads a binary file, with the profile set of the options or the one it was written with.
fn read_whole(
    registry: &Registry,
    source: &Source<'_>,
    options: &ReadOptions,
) -> Result<Dataset, ReadError> {
    let bytes = source.bytes()?;
    let sets: Vec<&Arc<ProfileSet>> = match &options.profile_set {
        Some(n) => vec![
            registry
                .get(n)
                .ok_or_else(|| ReadError::UnknownProfileSet(n.clone()))?,
        ],
        None => registry.profile_sets().collect(),
    };
    let mut last = BinaryError::Profiles("any profile set loaded".into());
    for set in sets {
        match read_binary(set, &bytes) {
            Err(BinaryError::Profiles(_)) if options.profile_set.is_none() => {}
            Err(e) => {
                last = e;
                break;
            }
            Ok(d) => return Ok(d),
        }
    }
    Err(ReadError::Binary {
        path: source.name.clone(),
        source: last,
    })
}

#[cfg(feature = "arrow")]
fn read_binary(set: &Arc<ProfileSet>, bytes: &[u8]) -> Result<Dataset, BinaryError> {
    Dataset::read_binary(Arc::clone(set), bytes)
}
#[cfg(not(feature = "arrow"))]
fn read_binary(_: &Arc<ProfileSet>, _: &[u8]) -> Result<Dataset, BinaryError> {
    Err(BinaryError::Unsupported)
}

fn finish(mut loader: Loader, parts: Vec<InstanceBuilder>, warnings: Vec<Warning>) -> Loaded {
    for p in parts {
        loader.add(p);
    }
    let (dataset, problems) = loader.finish();
    Loaded {
        dataset,
        warnings,
        problems,
        conflicts: vec![],
    }
}

/// The heads of all instances, with the index of their source: a TriG file can hold several.
pub(crate) fn heads(
    sources: &[Source<'_>],
    options: &ReadOptions,
) -> Result<Vec<(usize, Head)>, ReadError> {
    let head = |s: &Source<'_>| {
        // the header uses no namespace of the profiles, and prefixes are kept as written
        let heads = read_head(s, &[])?;
        if s.format != Format::CimXml && heads.iter().any(|h| h.is_difference) {
            return Err(ReadError::DifferenceFormat(s.name.clone()));
        }
        Ok(heads)
    };
    let mut out = vec![];
    for (i, h) in parallel(sources, options.threads, head)
        .into_iter()
        .enumerate()
    {
        out.extend(h?.into_iter().map(|h| (i, h)));
    }
    Ok(out)
}

/// The heads of the instances of one source.
pub(crate) fn read_head(
    s: &Source<'_>,
    aliases: &[(String, String)],
) -> Result<Vec<Head>, ReadError> {
    match s.format {
        Format::CimXml => Ok(vec![s.open(|r| cimxml::head(&s.name, r, aliases))?]),
        Format::Turtle | Format::TriG => s.open(|r| ttl::head(&s.name, r)),
        Format::Binary => Err(ReadError::WholeDataset(s.name.clone())),
    }
}

/// Files that have the model id of an earlier one. They are read, but are the same model for all that refers to it.
fn same_models(
    loaded: &[&InstanceInfo],
    sources: &[Source<'_>],
    heads: &[(usize, Head)],
    options: &ReadOptions,
) -> Result<Vec<Warning>, ReadError> {
    let mut known: HashMap<&str, &str> = HashMap::new();
    for i in loaded {
        if let Some(id) = i.model.as_deref().filter(|m| !m.is_empty()) {
            known.entry(difference::key(id)).or_insert(&i.name);
        }
    }
    let mut out = vec![];
    for (i, h) in heads {
        let name = h.name.as_deref().unwrap_or(&sources[*i].name);
        let Some(header) = &h.header else { continue };
        let Id::Iri(id, _) = &header.id else { continue };
        let Some(other) = known.get(difference::key(id)) else {
            known.insert(difference::key(id), name);
            continue;
        };
        let w = Warning {
            kind: WarningKind::SameModel,
            location: SourceLocation {
                source: name.into(),
                line: header.line,
            },
            message: format!("{other} has the same model id, {id}"),
            count: 1,
        };
        if options.mode == Mode::Strict {
            return Err(ReadError::Strict(w));
        }
        out.push(w);
    }
    Ok(out)
}

fn fill_all(
    sources: &[Source<'_>],
    heads: Vec<(usize, Head)>,
    set: &Arc<ProfileSet>,
    options: &ReadOptions,
) -> Result<(Vec<InstanceBuilder>, Vec<Warning>), ReadError> {
    let jobs: Vec<_> = heads
        .into_iter()
        .map(|(i, h)| (&sources[i], Mutex::new(Some(h))))
        .collect();
    let aliases = aliases(set, options);
    let fill = |(s, h): &(&Source<'_>, Mutex<Option<Head>>)| {
        let head = h.lock().ok().and_then(|mut h| h.take()).unwrap_or_default();
        let name = head.name.clone().unwrap_or_else(|| s.name.clone());
        let graph = head.graph.clone();
        let base = head.base.clone();
        let header = match head.header.as_ref().map(|h| &h.id) {
            Some(Id::Iri(i, _)) => Some(i.clone()),
            _ => None,
        };
        let mut fill = Fill::new(&name, head, set, options, &aliases)?;
        match s.format {
            Format::CimXml => s.open(|r| cimxml::objects(&s.name, r, &aliases, &mut fill))?,
            Format::Turtle | Format::TriG => s.open(|r| {
                let (g, h, b) = (graph.as_deref(), header.as_deref(), base.as_deref());
                ttl::objects(&s.name, r, g, h, b, &aliases, &mut fill)
            })?,
            Format::Binary => return Err(ReadError::WholeDataset(s.name.clone())),
        }
        Ok(fill.finish())
    };
    let (mut parts, mut warnings) = (vec![], vec![]);
    for r in parallel(&jobs, options.threads, fill) {
        let (p, w) = r?;
        parts.push(p);
        warnings.extend(w);
    }
    Ok((parts, warnings))
}

/// Namespaces that stand for one of a profile set, which every profile set takes unless it defines
/// the first itself: the namespaces of CIM 100 as the CIM user group publishes them, which the CGMES
/// 3.0 data of ENTSO-E uses outside CIM/XML.
const KNOWN_ALIASES: [(&str, &str); 2] = [
    ("https://cim.ucaiug.io/ns#", "http://iec.ch/TC57/CIM100#"),
    (
        "https://cim.ucaiug.io/ns/eu#",
        "http://iec.ch/TC57/CIM100-European#",
    ),
];

/// Namespaces to replace when reading for `set`: those of the options, then the known ones whose
/// target the set defines and whose alias it does not.
pub(crate) fn aliases(set: &ProfileSet, options: &ReadOptions) -> Vec<(String, String)> {
    let defines = |ns: &str| set.namespaces().any(|(_, n)| n == ns);
    let mut all = options.namespace_aliases.clone();
    for (alias, target) in KNOWN_ALIASES {
        if defines(target) && !defines(alias) && all.iter().all(|a| a.0 != alias) {
            all.push((alias.into(), target.into()));
        }
    }
    all
}

fn find_set<'r, 'h>(
    registry: &'r Registry,
    sources: &'h [Source<'_>],
    heads: impl Iterator<Item = &'h (usize, Head)>,
    options: &ReadOptions,
) -> Result<&'r Arc<ProfileSet>, ReadError> {
    let mut found: Option<(&str, &Arc<ProfileSet>)> = None;
    let mut unknown = None;
    for (s, h) in heads.map(|(i, h)| (&sources[*i], h)) {
        let profiles = h.profiles();
        let mut namespaces: Vec<_> = h.prefixes.iter().map(|p| p.1.as_str()).collect();
        let mapped = known_aliases(options).filter(|a| namespaces.contains(&a.0));
        let mapped: Vec<_> = mapped.map(|a| a.1).collect();
        namespaces.extend(mapped);
        match (registry.detect(&profiles, &namespaces), found) {
            (Some(set), None) => found = Some((&s.name, set)),
            (Some(set), Some((first, other))) if !Arc::ptr_eq(set, other) => {
                return Err(ReadError::MixedProfileSets {
                    first: first.into(),
                    first_set: other.name().into(),
                    second: s.name.clone(),
                    second_set: set.name().into(),
                });
            }
            (Some(_), _) => {}
            (None, _) => {
                let profiles: Vec<String> = profiles.into_iter().map(str::to_owned).collect();
                let error = ReadError::ProfileSet {
                    file: s.name.clone(),
                    profiles,
                };
                // a file that says nothing follows the others
                if h.profiles().is_empty() {
                    unknown.get_or_insert(error);
                } else {
                    return Err(error);
                }
            }
        }
    }
    match (found, unknown) {
        (Some((_, set)), _) => Ok(set),
        (None, e) => Err(e.unwrap_or(ReadError::NoModel)),
    }
}

/// All aliases that may apply, before the profile set is known.
fn known_aliases(options: &ReadOptions) -> impl Iterator<Item = (&str, &str)> {
    let given = options.namespace_aliases.iter();
    let given = given.map(|a| (a.0.as_str(), a.1.as_str()));
    given.chain(KNOWN_ALIASES)
}

/// Runs `f` on all items and returns the results in order.
pub(crate) fn parallel<T: Sync, R: Send>(
    items: &[T],
    threads: usize,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let cores = || std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = if threads == 0 { cores() } else { threads }.min(items.len());
    if threads <= 1 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let work = || {
        let mut done = vec![];
        while let Some(i) = Some(next.fetch_add(1, Ordering::Relaxed)).filter(|i| *i < items.len())
        {
            done.push((i, f(&items[i])));
        }
        done
    };
    let mut all = std::thread::scope(|s| {
        let running: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        let join = |t: std::thread::ScopedJoinHandle<'_, Vec<(usize, R)>>| {
            t.join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        };
        running.into_iter().flat_map(join).collect::<Vec<_>>()
    });
    all.sort_by_key(|r| r.0);
    all.into_iter().map(|r| r.1).collect()
}

/// Something that was repaired or looks wrong. The data is kept in every case.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Warning {
    /// What it is.
    pub kind: WarningKind,
    /// File and line. For a file in a zip, the source is `grid.zip/EQ.xml`.
    pub location: SourceLocation,
    /// Explanation for the user.
    pub message: String,
    /// How often it occurs in the file. Kinds that usually repeat, such as an undeclared property,
    /// are reported once per file and name, at the first place.
    pub count: usize,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {}",
            self.location.source, self.location.line, self.message
        )?;
        if self.count > 1 {
            write!(f, " ({} times)", self.count)?;
        }
        Ok(())
    }
}

/// Kinds of [`Warning`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum WarningKind {
    /// No model header.
    NoHeader,
    /// The header names a profile that the profile set does not have.
    UnknownProfile,
    /// The header names a profile that the profile set knows from its PROF description, but whose
    /// vocabulary (RDFS) is not loaded.
    ProfileNotLoaded,
    /// A namespace was replaced, see [`ReadOptions::namespace_aliases`].
    NamespaceAlias,
    /// The profile set does not declare this class. The objects are kept.
    UnknownClass,
    /// The profile set does not declare this property. The values are kept.
    UndeclaredProperty,
    /// The property is declared, but not for this class.
    WrongClass,
    /// The text is not valid for the datatype, or text stands for a reference or the reverse.
    InvalidValue,
    /// The identifier is not written as the standard says, for example `urn:uuid:_x` or `#x`, or the
    /// file mixes `#_x` and `urn:uuid:x` in references. It may be written back differently.
    OddIdentifier,
    /// Several references are joined in one, as in `#_a#_b`. They are read as separate references.
    JoinedReferences,
    /// An object has no identifier, and got a new one. It is derived from the file name and the
    /// position, so reading the file again gives the same.
    NoIdentifier,
    /// The file writes the end of an association that should not be exchanged.
    WrongEnd,
    /// A property has more values than the profiles of the file allow. All are kept.
    TooManyValues,
    /// The dataset has another file with the same model id.
    SameModel,
}

fn first(all: &[Misfit]) -> String {
    let first = all.first().map(Misfit::to_string).unwrap_or_default();
    match all.len() {
        0 | 1 => first,
        n => format!("{first} (and {} more)", n - 1),
    }
}

/// Why nothing could be read.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ReadError {
    /// A file cannot be opened or read.
    #[error("{path}: {source}")]
    Io {
        /// The path.
        path: String,
        /// The cause.
        source: std::io::Error,
    },
    /// A damaged or encrypted zip file, or one that expands to an implausible size.
    #[error("{path}: {message}")]
    Zip {
        /// The path.
        path: String,
        /// What is wrong.
        message: String,
    },
    /// The file does not follow the syntax of its format.
    #[error("{}:{}: {message}", location.source, location.line)]
    Syntax {
        /// File and line.
        location: SourceLocation,
        /// What is wrong.
        message: String,
    },
    /// The format of a file named in the inputs cannot be found.
    #[error("{0}: unknown file format")]
    UnknownFormat(String),
    /// The inputs contain no model.
    #[error("no model in the inputs")]
    NoModel,
    /// An input that is not a Turtle file, nor a directory or zip with one, where only these are expected.
    #[error("{0}: no Turtle file (.ttl)")]
    NoTurtle(String),
    /// The registry has no set with the name in [`ReadOptions::profile_set`].
    #[error("no profile set named {0}")]
    UnknownProfileSet(String),
    /// No profile set of the registry fits, or several do.
    #[error("{file}: cannot find the profile set; the header has {profiles:?}")]
    ProfileSet {
        /// The file.
        file: String,
        /// Profile URIs in its header.
        profiles: Vec<String>,
    },
    /// Two files need different profile sets.
    #[error("{first} uses {first_set}, but {second} uses {second_set}")]
    MixedProfileSets {
        /// A file.
        first: String,
        /// Its profile set.
        first_set: String,
        /// Another file.
        second: String,
        /// Its profile set.
        second_set: String,
    },
    /// A difference model in another format than CIM/XML.
    #[error("{0} is a difference model, which can only be read from CIM/XML")]
    DifferenceFormat(String),
    /// A model given where only difference models are expected.
    #[error("{0} is not a difference model")]
    NotDifference(String),
    /// The model that a difference changes cannot be found.
    #[error("{file}: {message}")]
    DifferenceBase {
        /// The difference.
        file: String,
        /// Why.
        message: String,
    },
    /// Differences that supersede or depend on each other in a circle.
    #[error("no order to apply these differences, as each needs another one: {0:?}")]
    DifferenceCycle(Vec<String>),
    /// A difference does not fit the model it changes.
    #[error("{file} does not fit the model: {}", first(conflicts))]
    Conflicts {
        /// The difference.
        file: String,
        /// All that does not fit.
        conflicts: Vec<Misfit>,
    },
    /// The changes of the differences were refused.
    #[error("{0}")]
    Edit(String),
    /// Strict mode found something that would be a warning.
    #[error("{0}")]
    Strict(Warning),
    /// A binary file cannot be read.
    #[error("{path}: {source}")]
    Binary {
        /// The path.
        path: String,
        /// The cause.
        source: cimhare_store::BinaryError,
    },
    /// A file that holds a whole dataset, given with another one, or to [`read_more`]. Read it with
    /// [`read`], as the only such file.
    #[error("{0} holds a whole dataset: read it with `read`, as the only such file")]
    WholeDataset(String),
}
