// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Reading shape files, and telling what each is for.

use crate::graph::{Graph, OWL, SH, iri, literal};
use crate::shape::{Compiled, Severity, Target, compile, local, targeted};
use cimhare_io::{Input, ReadError, turtle_files};
use hashbrown::HashSet;
use oxrdf::Term;

/// Why shapes could not be loaded.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ShapesError {
    /// There is no Turtle file.
    #[error("no shape files (.ttl) in the inputs")]
    NoFiles,
    /// An input cannot be read.
    #[error(transparent)]
    Read(ReadError),
}

/// What the shapes of a file are about, by the names of ENTSO-E.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// One instance at a time.
    Instance,
    /// A model of one operator before the power flow: `NotSolvedMAS`.
    NotSolved,
    /// A model with its solution: `SolvedMAS`.
    Solved,
    /// Files of a model that go together: `CrossProfile`, `InverseAssociation`.
    CrossProfile,
}

/// The shapes of one file, with those it imports.
#[derive(Debug)]
pub struct ShapeFile {
    pub(crate) name: String,
    pub(crate) iri: Option<String>,
    pub(crate) kind: Kind,
    /// Keywords of the profile it is for, in the ways that profile sets have them. `None` for all.
    pub(crate) keywords: Option<Vec<String>>,
    pub(crate) compiled: Compiled,
}
impl ShapeFile {
    /// File name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The IRI of its version (`owl:versionIRI`).
    pub fn iri(&self) -> Option<&str> {
        self.iri.as_deref()
    }
    /// What it is about.
    pub fn kind(&self) -> Kind {
        self.kind
    }
    /// The keyword of the profile it is for, such as `SSH`. `None` if it is for all.
    pub fn keyword(&self) -> Option<&str> {
        self.keywords.as_ref()?.first().map(String::as_str)
    }
    /// Whether it is for all profiles of one publication: `ALL` in the Network Codes.
    pub(crate) fn is_for_siblings(&self) -> bool {
        self.keyword() == Some("ALL")
    }
    /// Whether the shapes of two files complement each other: those of one profile in one publication.
    pub(crate) fn goes_with(&self, other: &ShapeFile) -> bool {
        std::ptr::eq(self, other)
            || self.authority().is_some()
                && self.authority() == other.authority()
                && self.keywords == other.keywords
    }
    /// Its target classes.
    pub(crate) fn classes(&self) -> impl Iterator<Item = &Term> {
        let all = self.compiled.roots.iter().flat_map(|r| &r.1);
        all.filter_map(|t| match t {
            Target::Class(c) => Some(c),
            _ => None,
        })
    }
    /// Whether its target classes stand for all their subclasses. Of the files of ENTSO-E for cross-profile references,
    /// `Explicit` lists all classes, and `Implicit` leaves them to the class hierarchy.
    pub(crate) fn is_implicit(&self) -> bool {
        self.name.contains("-Implicit-")
    }
    /// Scheme and host of its IRI, the same for all files of one publication.
    pub(crate) fn authority(&self) -> Option<&str> {
        let iri = self.iri()?;
        let start = iri.find("://")? + 3;
        Some(&iri[..iri[start..].find('/').map_or(iri.len(), |n| start + n)])
    }
    /// Whether it also holds for the merged model of all operators. ENTSO-E's constraint repository says so for
    /// the rules of this file only.
    pub(crate) fn is_for_merged(&self) -> bool {
        self.kind == Kind::CrossProfile
            || self
                .iri()
                .is_some_and(|i| i.contains("/SolvedMAS/constraints/IEC61970-600/"))
    }
    /// The shapes that have targets.
    pub fn shapes(&self) -> impl Iterator<Item = ShapeInfo<'_>> {
        let all = &self.compiled;
        all.roots.iter().map(|(id, _)| ShapeInfo {
            shape: &all.shapes[*id as usize],
        })
    }
}

/// What a shape says about itself.
#[derive(Clone, Copy, Debug)]
pub struct ShapeInfo<'s> {
    pub(crate) shape: &'s crate::shape::Shape,
}
impl<'s> ShapeInfo<'s> {
    /// Its IRI, or the label of a blank node.
    pub fn iri(self) -> &'s str {
        &self.shape.label
    }
    /// `sh:name`, or the last part of the IRI.
    pub fn name(self) -> &'s str {
        let name = self.shape.name.as_deref();
        name.unwrap_or_else(|| local(&self.shape.label))
    }
    /// `sh:description`.
    pub fn description(self) -> Option<&'s str> {
        self.shape.description.as_deref()
    }
    /// `sh:message`.
    pub fn message(self) -> Option<&'s str> {
        self.shape.message.as_deref()
    }
    /// `sh:severity`.
    pub fn severity(self) -> &'s Severity {
        &self.shape.severity
    }
}

/// Something of a shape file that cannot be checked.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ShapeProblem {
    /// Name of the file.
    pub file: String,
    /// IRI of the shape. `None` for the whole file.
    pub shape: Option<String>,
    /// What is wrong.
    pub reason: String,
}

/// Shape files, ready to check datasets with any profile set.
#[derive(Debug, Default)]
pub struct Shapes {
    pub(crate) files: Vec<ShapeFile>,
    pub(crate) problems: Vec<ShapeProblem>,
}

struct Read {
    name: String,
    data: Vec<u8>,
    graph: Graph,
}
/// The file that an import means: by its IRI, else by its name, and of several the one next to the importing file.
fn find(read: &[Read], by: usize, import: &str) -> Result<usize, &'static str> {
    let named = |g: &Graph| {
        let ontology = g.subjects().filter(|s| g.has_type(s, OWL, "Ontology"));
        let mut all = ontology.chain(ontology_values(g, "versionIRI"));
        all.any(|t| iri(t).is_some_and(|n| n.as_str() == import))
    };
    let directory = |n: usize| read[n].name.strip_suffix(file_name(&read[n].name));
    let all = 0..read.len();
    let mut fits: Vec<usize> = all.clone().filter(|n| named(&read[*n].graph)).collect();
    if fits.is_empty() {
        let same = |n: &usize| file_name(&read[*n].name) == file_name(import);
        fits = all.filter(same).collect();
    }
    if fits.iter().any(|n| directory(*n) == directory(by)) {
        fits.retain(|n| directory(*n) == directory(by));
    }
    match fits[..] {
        [] => Err("which is not loaded"),
        [one, ref more @ ..] if more.iter().all(|n| read[*n].data == read[one].data) => Ok(one),
        _ => Err("which could be several of the files"),
    }
}

impl Shapes {
    /// Reads SHACL files in Turtle, also from directories and zips.
    ///
    /// Each file is a set of shapes of its own, with the files that it imports (`owl:imports`), which are found by
    /// their IRIs or file names among the others. Files that others import are not checked again by themselves. What
    /// cannot be used, down to a whole file that is not valid Turtle, is in [`problems`](Shapes::problems).
    ///
    /// # Errors
    /// If an input cannot be read, or there is no Turtle file.
    pub fn load(inputs: &[Input]) -> Result<Shapes, ShapesError> {
        let files = turtle_files(inputs).map_err(|e| match e {
            ReadError::NoModel => ShapesError::NoFiles,
            e => ShapesError::Read(e),
        })?;
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let graphs = in_parallel(files.len(), threads, |n| Graph::read(&files[n].1, n));
        let mut out = Shapes::default();
        let mut read = vec![];
        for ((name, data), graph) in files.into_iter().zip(graphs) {
            match graph {
                Ok(graph) => read.push(Read { name, data, graph }),
                Err(e) => out.problem(&name, None, format!("not valid Turtle: {e}")),
            }
        }
        let mut imported = HashSet::new();
        let mut parts = vec![];
        for (n, r) in read.iter().enumerate() {
            let (mut all, mut open) = (vec![], vec![n]);
            while let Some(at) = open.pop() {
                if all.contains(&at) {
                    continue;
                }
                all.push(at);
                for import in imports(&read[at].graph) {
                    match find(&read, at, &import) {
                        Ok(m) => {
                            imported.insert((n, m));
                            open.push(m);
                        }
                        Err(e) if at == n => {
                            out.problem(&r.name, None, format!("imports {import}, {e}"));
                        }
                        Err(_) => {}
                    }
                }
            }
            parts.push(all);
        }
        // not those that import each other
        let by_others = |n: &usize| {
            imported
                .iter()
                .any(|(by, m)| m == n && !imported.contains(&(*n, *by)))
        };
        let alone: Vec<usize> = (0..read.len()).filter(|n| !by_others(n)).collect();
        let compiled = in_parallel(alone.len(), threads, |i| {
            let n = alone[i];
            let parts = &parts[n];
            if parts.len() == 1 {
                return compile(&read[n].graph, &HashSet::new());
            }
            let mut all = Graph::default();
            for p in parts {
                all.merge(&read[*p].graph);
            }
            // files that import each other all have the same shapes: each runs its own, and the first one also those
            // that they import from others
            let circle = |p: &usize| *p == n || imported.contains(&(*p, n));
            let first = parts.iter().filter(|p| circle(p)).min() == Some(&n);
            let own: HashSet<&Term> = targeted(&read[n].graph).collect();
            let mut elsewhere = HashSet::new();
            for p in parts.iter().filter(|p| **p != n) {
                for s in targeted(&read[*p].graph) {
                    let theirs = match circle(p) {
                        true => *p < n || !own.contains(s),
                        false => !first && !own.contains(s),
                    };
                    if theirs {
                        elsewhere.insert(s.clone());
                    }
                }
            }
            compile(&all, &elsewhere)
        });
        for (n, compiled) in alone.into_iter().zip(compiled) {
            let r = &read[n];
            let name = file_name(&r.name).to_owned();
            for s in &compiled.skipped {
                out.problem(&name, Some(s.shape.clone()), s.reason.clone());
            }
            let iri = ontology_values(&r.graph, "versionIRI").next().and_then(iri);
            let iri = iri.map(|n| n.as_str().to_owned());
            let keyword = keyword(&r.graph);
            out.files.push(ShapeFile {
                kind: kind(&name, iri.as_deref()),
                keywords: keywords(&name, keyword.as_deref()),
                name,
                iri,
                compiled,
            });
        }
        Ok(out)
    }
    fn problem(&mut self, file: &str, shape: Option<String>, reason: String) {
        self.problems.push(ShapeProblem {
            file: file_name(file).to_owned(),
            shape,
            reason,
        });
    }
    /// The files, without those that others import.
    pub fn files(&self) -> &[ShapeFile] {
        &self.files
    }
    /// What cannot be checked, because it is wrong or not supported.
    pub fn problems(&self) -> &[ShapeProblem] {
        &self.problems
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Values that the ontology of a file has.
fn ontology_values<'g>(g: &'g Graph, name: &'g str) -> impl Iterator<Item = &'g Term> {
    let all = g.subjects().filter(|s| g.has_type(s, OWL, "Ontology"));
    all.flat_map(move |s| g.values(s, OWL, name))
}
fn imports(g: &Graph) -> Vec<String> {
    // ENTSO-E gives them to another node than the ontology
    let all = g.subjects().flat_map(|s| g.values(s, OWL, "imports"));
    let all = all.filter_map(iri).map(|n| n.as_str());
    // some import the vocabulary of SHACL itself, which has no shapes for data
    let all = all.filter(|n| n.trim_end_matches('#') != SH.trim_end_matches('#'));
    all.map(str::to_owned).collect()
}
fn keyword(g: &Graph) -> Option<String> {
    let all = g.subjects().filter(|s| g.has_type(s, OWL, "Ontology"));
    let mut all = all.flat_map(|s| g.values(s, "http://www.w3.org/ns/dcat#", "keyword"));
    Some(literal(all.next()?)?.value().to_owned())
}

fn kind(name: &str, iri: Option<&str>) -> Kind {
    let has = |in_name: &str, in_iri: &str| {
        name.contains(in_name) || iri.is_some_and(|i| i.contains(in_iri))
    };
    if has("NotSolvedMAS", "/notSolved/") {
        Kind::NotSolved
    } else if has("SolvedMAS", "/solved/") {
        Kind::Solved
    } else if has("CrossProfile", "CrossProfile")
        || has("InverseAssociation", "/inverseAssociations/")
    {
        Kind::CrossProfile
    } else {
        Kind::Instance
    }
}

/// Names of profiles in the names of ENTSO-E's files, with the keywords of CGMES 3.0 and 2.4.15.
const PROFILES: [(&str, &[&str]); 11] = [
    ("DiagramLayout", &["DL"]),
    ("Dynamics", &["DY"]),
    ("Equipment", &["EQ"]),
    ("EquipmentBoundary", &["EQBD", "EQ_BD"]),
    ("GeographicalLocation", &["GL"]),
    ("Operation", &["OP"]),
    ("ShortCircuit", &["SC"]),
    ("StateVariables", &["SV"]),
    ("SteadyStateHypothesis", &["SSH"]),
    ("Topology", &["TP"]),
    ("TopologyBoundary", &["TPBD", "TP_BD"]),
];
/// The keyword that the file gives, or that of the profile in its name: `61970-452_Equipment-AP-Con-…` or
/// `EquipmentProfile.ttl`. Headers are in all files.
fn keywords(name: &str, given: Option<&str>) -> Option<Vec<String>> {
    if let Some(k) = given {
        if matches!(k, "FH" | "DM") {
            return None;
        }
        let known = PROFILES.iter().find(|p| p.1.contains(&k));
        let all = known.map_or(vec![k], |p| p.1.to_vec());
        return Some(all.into_iter().map(str::to_owned).collect());
    }
    let stem = match name.split_once("-AP-Con") {
        Some((before, _)) => before.rsplit('_').next()?,
        None => name.strip_suffix(".ttl")?.strip_suffix("Profile")?,
    };
    let known = PROFILES.iter().find(|p| p.0 == stem)?;
    Some(known.1.iter().map(|k| (*k).to_owned()).collect())
}

/// Runs `f` for all numbers below `n`, and gives the results in order.
pub(crate) fn in_parallel<R: Send>(
    n: usize,
    threads: usize,
    f: impl Fn(usize) -> R + Sync,
) -> Vec<R> {
    in_parallel_with(n, threads, || (), |(), n| f(n))
}
/// The same with something that each thread has for itself.
pub(crate) fn in_parallel_with<S, R: Send>(
    n: usize,
    threads: usize,
    start: impl Fn() -> S + Sync,
    f: impl Fn(&mut S, usize) -> R + Sync,
) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let (mut own, mut out) = (start(), vec![]);
        loop {
            let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if at >= n {
                return out;
            }
            out.push((at, f(&mut own, at)));
        }
    };
    let mut all = std::thread::scope(|s| {
        let others: Vec<_> = (1..threads.clamp(1, n.max(1)))
            .map(|_| s.spawn(work))
            .collect();
        let mut all = work();
        for t in others {
            match t.join() {
                Ok(r) => all.extend(r),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        all
    });
    all.sort_by_key(|r| r.0);
    all.into_iter().map(|r| r.1).collect()
}
