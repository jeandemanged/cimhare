// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Importing profiles and keeping several profile sets side by side.

use crate::build::build;
use crate::rdfs::{self, File};
use crate::{Diagnostic, Error, ProfileSet, cache};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The profile sets loaded in a program. Conversion, for example, needs two.
#[derive(Debug, Default)]
pub struct Registry {
    sets: Vec<Arc<ProfileSet>>,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Imports profiles from RDFS files as one set, and adds it under `name`.
    ///
    /// The files can come from several publications: CGMES 3.0 alone, or CGMES 3.0 and NC 2.5.0
    /// together if one dataset must hold both. Files with only SHACL constraints are left out. The RDFS dialect is detected per file. Known quirks
    /// are repaired and returned as diagnostics. Nothing is added if this returns an error.
    ///
    /// The result is shared, so datasets can keep it while more sets are loaded.
    ///
    /// # Errors
    /// If a source cannot be read or is not RDF/XML, if `name` is already used, or if two profiles
    /// contradict each other on structure (for example different datatypes for one attribute).
    pub fn load(
        &mut self,
        name: &str,
        sources: &[Source],
    ) -> Result<(Arc<ProfileSet>, Vec<Diagnostic>), Error> {
        self.import(name, sources, None)
    }

    /// Like [`load`](Registry::load), but keeps the result in a directory, and reads it from there if
    /// the same files are loaded again. This also works across programs.
    ///
    /// The entry depends on the content and the names of the files and on this crate, so it is never
    /// outdated. A directory that cannot be used only makes this as slow as `load`. Entries are never
    /// removed; they can be deleted at any time.
    ///
    /// # Errors
    /// As for [`load`](Registry::load).
    pub fn load_cached(
        &mut self,
        name: &str,
        sources: &[Source],
        dir: &Path,
    ) -> Result<(Arc<ProfileSet>, Vec<Diagnostic>), Error> {
        self.import(name, sources, Some(dir))
    }

    fn import(
        &mut self,
        name: &str,
        sources: &[Source],
        cache: Option<&Path>,
    ) -> Result<(Arc<ProfileSet>, Vec<Diagnostic>), Error> {
        if self.get(name).is_some() {
            return Err(Error::DuplicateName(name.into()));
        }
        let mut files = vec![];
        for s in sources {
            s.read(&mut files)?;
        }
        let no_files = || {
            let names: Vec<_> = sources.iter().map(|s| format!("{s:?}")).collect();
            Err(Error::NoFiles(names.join(", ")))
        };
        if files.is_empty() {
            return no_files();
        }
        let entry = cache.map(|dir| cache::entry(dir, &files));
        let (mut set, diagnostics) = match entry.as_deref().and_then(cache::read) {
            Some(known) => known,
            None => {
                let mut files: Vec<File> = files
                    .iter()
                    .map(|(name, data)| rdfs::read(name, data))
                    .collect::<Result<_, _>>()?;
                files.retain(|f| !f.is_constraints());
                if files.is_empty() {
                    return no_files();
                }
                let imported = build(name, &files)?;
                if let Some(entry) = entry {
                    cache::write(&entry, &imported);
                }
                imported
            }
        };
        set.name = name.into(); // not part of the entry
        let set = Arc::new(set);
        self.sets.push(Arc::clone(&set));
        Ok((set, diagnostics))
    }

    /// Adds a set that was imported elsewhere.
    ///
    /// # Errors
    /// If its name is already used.
    pub fn add(&mut self, set: Arc<ProfileSet>) -> Result<(), Error> {
        if self.get(set.name()).is_some() {
            return Err(Error::DuplicateName(set.name().into()));
        }
        self.sets.push(set);
        Ok(())
    }

    /// A loaded set by name.
    pub fn get(&self, name: &str) -> Option<&Arc<ProfileSet>> {
        self.sets.iter().find(|s| s.name() == name)
    }
    /// All loaded sets, in load order.
    pub fn profile_sets(&self) -> impl ExactSizeIterator<Item = &Arc<ProfileSet>> {
        self.sets.iter()
    }

    /// Finds the set to use for a file, from its header profile URIs or, if none of them is known,
    /// from its namespaces.
    /// Returns `None` if nothing matches, or if several sets match equally well, which happens
    /// when the same profile was loaded in two sets.
    pub fn detect(&self, profile_uris: &[&str], namespaces: &[&str]) -> Option<&Arc<ProfileSet>> {
        // the best non-zero score, if a single set reaches it
        let best = |score: &dyn Fn(&ProfileSet) -> usize| {
            let top = self
                .sets
                .iter()
                .map(|s| score(s))
                .max()
                .filter(|n| *n > 0)?;
            let mut hits = self.sets.iter().filter(|s| score(s) == top);
            hits.next().filter(|_| hits.next().is_none())
        };
        let by_uri = |s: &ProfileSet| {
            profile_uris
                .iter()
                .filter(|u| s.profile_by_uri(u).is_some())
                .count()
        };
        if self.sets.iter().any(|s| by_uri(s) > 0) {
            return best(&by_uri);
        }
        best(&|s| usize::from(namespaces.contains(&s.main_namespace.as_str())))
    }
}

/// Whether an RDF/XML file has only SHACL constraints. [`Registry::load`] leaves such files out.
pub fn is_constraints(data: &[u8]) -> bool {
    rdfs::read("", data).is_ok_and(|f| f.is_constraints())
}

/// Where to read RDFS from.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Source {
    /// One RDF/XML file.
    File(PathBuf),
    /// Every `.rdf` file directly in a directory, in name order.
    Dir(PathBuf),
    /// Content already in memory, with a name for diagnostics.
    Bytes {
        /// Name shown in diagnostics.
        name: String,
        /// RDF/XML content.
        data: Vec<u8>,
    },
}
impl Source {
    /// Shorthand for [`Source::File`].
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Source::File(path.into())
    }
    /// Shorthand for [`Source::Dir`].
    pub fn dir(path: impl Into<PathBuf>) -> Self {
        Source::Dir(path.into())
    }

    /// Names and contents of the files.
    fn read(&self, out: &mut Vec<(String, Vec<u8>)>) -> Result<(), Error> {
        let io = |p: &Path, source| Error::Io {
            path: p.display().to_string(),
            source,
        };
        match self {
            Source::File(p) => {
                let data = std::fs::read(p).map_err(|e| io(p, e))?;
                out.push((p.display().to_string(), data));
            }
            Source::Dir(d) => {
                let mut files = vec![];
                for e in std::fs::read_dir(d).map_err(|e| io(d, e))? {
                    let p = e.map_err(|e| io(d, e))?.path();
                    if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("rdf")) {
                        files.push(p);
                    }
                }
                files.sort();
                for p in files {
                    Source::File(p).read(out)?;
                }
            }
            Source::Bytes { name, data } => out.push((name.clone(), data.clone())),
        }
        Ok(())
    }
}
