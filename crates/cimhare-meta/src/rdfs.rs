// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Reads one RDFS file into raw facts, without interpreting references to other files.

use crate::html::clean;
use crate::{Error, Multiplicity, SourceLocation};
use oxrdf::{NamedOrBlankNode, Term};
use oxrdfxml::RdfXmlParser;
use std::collections::{BTreeMap, HashMap};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const CIMS: &str = "http://iec.ch/TC57/1999/rdf-schema-extensions-19990926#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";
const DCAT: &str = "http://www.w3.org/ns/dcat#";
const DCTERMS: &str = "http://purl.org/dc/terms/";
const SCHEMA: [&str; 2] = ["http://schema.org/", "https://schema.org/"];
const PROF: &str = "http://www.w3.org/ns/dx/prof/";
const SHACL: &str = "http://www.w3.org/ns/shacl#";
/// Namespaces whose statements describe a document (a vocabulary, a profile or one of its resources).
const DESCRIPTIVE: [&str; 4] = [DCAT, DCTERMS, OWL, PROF];

/// Everything one file says about one subject.
#[derive(Debug, Default)]
pub(crate) struct Subject {
    /// Order of first mention in the file.
    pub order: usize,
    pub line: u32,
    pub types: Vec<String>,
    /// Local names: `concrete`, `enumeration`, `Primitive`, `European`, ...
    pub stereotypes: Vec<String>,
    pub label: Option<String>,
    pub comment: Option<String>,
    pub supers: Vec<String>,
    pub domains: Vec<String>,
    pub datatype: Option<String>,
    pub range: Option<String>,
    pub inverse: Option<String>,
    pub used: Option<bool>,
    pub multiplicity: Option<Multiplicity>,
    pub fixed: Option<String>,
    pub default: Option<String>,
}

impl Subject {
    pub fn is(&self, stereotype: &str) -> bool {
        self.stereotypes.iter().any(|s| s == stereotype)
    }
    pub fn is_class(&self) -> bool {
        self.types.iter().any(|t| t == RDFS_CLASS)
    }
    pub fn is_property(&self) -> bool {
        self.types.iter().any(|t| t == RDF_PROPERTY)
    }
}
const RDFS_CLASS: &str = "http://www.w3.org/2000/01/rdf-schema#Class";
const RDF_PROPERTY: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#Property";

/// What the file says about the profile itself.
#[derive(Debug, Default, Clone)]
pub(crate) struct Header {
    pub keyword: Option<String>,
    pub title: Option<String>,
    pub version: Option<String>,
    pub uris: Vec<String>,
    pub identifier: Option<String>,
    pub description: Option<String>,
    pub prior_version: Option<String>,
    /// Other descriptive statements: (predicate IRI, value).
    pub fields: Vec<(String, String)>,
}

/// A `prof:Profile` of a PROF file.
#[derive(Debug)]
pub(crate) struct ProfProfile {
    pub header: Header,
    /// IRIs of its `prof:hasResource`, in file order.
    pub resources: Vec<String>,
}
/// A `prof:ResourceDescriptor` of a PROF file.
#[derive(Debug, Default, Clone)]
pub(crate) struct ProfResource {
    pub iri: String,
    pub role: Option<String>,
    pub artifacts: Vec<String>,
    pub format: Option<String>,
    pub conforms_to: Vec<String>,
    pub label: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug)]
pub(crate) struct File {
    pub name: String,
    pub header: Header,
    /// Profiles described with PROF; when there are any, the file is a PROF file and not a vocabulary.
    pub prof: Vec<ProfProfile>,
    pub resources: Vec<ProfResource>,
    pub subjects: BTreeMap<String, Subject>,
    /// (prefix, namespace)
    pub prefixes: Vec<(String, String)>,
}

impl File {
    /// A file of SHACL shapes. It has the header and keyword of its profile, but defines nothing: CGMES 3.0
    /// has such files next to the RDFS.
    pub fn is_constraints(&self) -> bool {
        self.prof.is_empty()
            && !self
                .subjects
                .values()
                .any(|s| s.is_class() || s.is_property())
            && self
                .subjects
                .values()
                .any(|s| s.types.iter().any(|t| t.starts_with(SHACL)))
    }
    pub fn at(&self, s: &Subject) -> SourceLocation {
        SourceLocation {
            source: self.name.clone(),
            line: s.line,
        }
    }
}

pub(crate) fn local_name(iri: &str) -> &str {
    iri.rfind(['#', '/']).map_or(iri, |i| &iri[i + 1..])
}

pub(crate) fn read(name: &str, data: &[u8]) -> Result<File, Error> {
    let lines = LineIndex::new(data);
    let syntax = |pos: u64, message: String| Error::Syntax {
        location: SourceLocation {
            source: name.into(),
            line: lines.line(pos),
        },
        message,
    };
    let mut subjects: BTreeMap<String, Subject> = BTreeMap::new();
    let mut ontology = Header::default();
    // descriptive statements per subject, in file order
    let mut described: HashMap<String, Vec<(String, String)>> = HashMap::new();
    let mut parser = RdfXmlParser::new().for_slice(data);
    // the parser drops both at the end of the root element, so read them with the first triple
    let mut base = None;
    let mut prefixes = vec![];
    while let Some(t) = parser.next() {
        let t = t.map_err(|e| syntax(parser.buffer_position(), e.to_string()))?;
        if base.is_none() {
            base = Some(parser.base_iri().unwrap_or("").to_owned());
            prefixes = parser
                .prefixes()
                .map(|(p, n)| (p.to_owned(), n.to_owned()))
                .collect();
        }
        // blank nodes only occur inside descriptive metadata
        let NamedOrBlankNode::NamedNode(s) = t.subject else {
            continue;
        };
        let p = t.predicate.as_str();
        let (iri, text) = match t.object {
            Term::NamedNode(n) => (Some(n.into_string()), None),
            Term::Literal(l) => {
                let xml = l.datatype().as_str().strip_prefix(RDF) == Some("XMLLiteral");
                let v = l.value().trim();
                let text = if xml { unescape(v) } else { v.to_owned() };
                let is_description = p.strip_prefix(RDFS) == Some("comment");
                let text = if is_description { clean(&text) } else { text };
                (None, Some(text))
            }
            _ => continue,
        };
        if DESCRIPTIVE.iter().any(|ns| p.starts_with(ns))
            && let Some(v) = iri.as_ref().or(text.as_ref())
        {
            let all = described.entry(s.as_str().to_owned()).or_default();
            all.push((p.to_owned(), v.clone()));
        }
        let order = subjects.len();
        let e = subjects.entry(s.into_string()).or_insert_with(|| Subject {
            order,
            ..Subject::default()
        });
        if let Some(l) = p.strip_prefix(RDF) {
            if l == "type" {
                e.types.extend(iri);
            }
        } else if let Some(l) = p.strip_prefix(RDFS) {
            match l {
                "label" => e.label = text,
                "comment" => e.comment = e.comment.take().or(text),
                "subClassOf" => e.supers.extend(iri),
                "domain" => e.domains.extend(iri),
                "range" => e.range = iri,
                _ => {}
            }
        } else if let Some(l) = p.strip_prefix(CIMS) {
            match l {
                "stereotype" => {
                    let v = iri
                        .as_deref()
                        .map(local_name)
                        .or(text.as_deref())
                        .unwrap_or("");
                    if !v.is_empty() && !e.is(v) {
                        e.stereotypes.push(v.to_owned());
                    }
                }
                "dataType" => e.datatype = iri,
                "inverseRoleName" => e.inverse = iri,
                "AssociationUsed" => e.used = text.map(|t| t == "Yes"),
                "multiplicity" => {
                    e.multiplicity = iri.as_deref().and_then(|i| multiplicity(local_name(i)));
                }
                "isFixed" => e.fixed = text,
                "isDefault" => e.default = text,
                _ => {}
            }
        } else if SCHEMA
            .iter()
            .any(|ns| p.strip_prefix(ns) == Some("domainIncludes"))
        {
            e.domains.extend(iri);
        } else {
            // ontology header; only kept for subjects that turn out to be an owl:Ontology
            let v = iri.or(text);
            match p {
                _ if p == format!("{DCAT}keyword") => ontology.keyword = v,
                _ if p == format!("{DCTERMS}title") => ontology.title = v,
                _ if p == format!("{OWL}versionInfo") => ontology.version = v,
                _ if p == format!("{OWL}versionIRI") => ontology.uris.extend(v),
                _ => {}
            }
        }
    }
    let at = element_lines(data, base.as_deref().unwrap_or(""));
    for (iri, s) in &mut subjects {
        s.line = at.get(iri.as_str()).copied().unwrap_or(1);
        s.domains.sort();
        s.domains.dedup();
        s.supers.sort();
        s.supers.dedup();
    }
    let typed = |t: &str| {
        let mut all: Vec<_> = subjects
            .iter()
            .filter(|(_, s)| s.types.iter().any(|x| x == t))
            .collect();
        all.sort_by_key(|(_, s)| s.order);
        all.into_iter()
            .map(|(i, s)| (i.clone(), s))
            .collect::<Vec<_>>()
    };
    let none = vec![];
    let statements = |iri: &str| described.get(iri).unwrap_or(&none);
    let prof: Vec<ProfProfile> = typed(&format!("{PROF}Profile"))
        .into_iter()
        .map(|(iri, _)| {
            let all = statements(&iri);
            let resources = all
                .iter()
                .filter(|(p, _)| *p == format!("{PROF}hasResource"))
                .map(|(_, v)| v.clone())
                .collect();
            ProfProfile {
                header: described_header(all, &[format!("{PROF}hasResource")]),
                resources,
            }
        })
        .collect();
    let resources = typed(&format!("{PROF}ResourceDescriptor"))
        .into_iter()
        .map(|(iri, s)| {
            let all = statements(&iri);
            let one = |p: &str| all.iter().find(|(q, _)| q == p).map(|(_, v)| v.clone());
            let many = |p: &str| {
                all.iter()
                    .filter(|(q, _)| q == p)
                    .map(|(_, v)| v.clone())
                    .collect()
            };
            ProfResource {
                role: one(&format!("{PROF}hasRole")),
                artifacts: many(&format!("{PROF}hasArtifact")),
                format: one(&format!("{DCTERMS}format")),
                conforms_to: many(&format!("{DCTERMS}conformsTo")),
                label: s.label.clone().or_else(|| one(&format!("{DCTERMS}title"))),
                description: one(&format!("{DCTERMS}description")),
                iri,
            }
        })
        .collect();
    let header = if let Some((iri, _)) = typed(&format!("{OWL}Ontology")).first() {
        let mut h = described_header(statements(iri), &[]);
        if h.uris.is_empty() {
            h.uris = ontology.uris;
        }
        h
    } else if ontology.uris.is_empty() {
        version_class_header(&subjects)
    } else {
        ontology
    };
    Ok(File {
        name: name.into(),
        header,
        prof,
        resources,
        subjects,
        prefixes,
    })
}

/// The header of an ontology or a PROF profile, from its descriptive statements. `skip` are
/// predicates that are not fields.
fn described_header(all: &[(String, String)], skip: &[String]) -> Header {
    let mut h = Header::default();
    for (p, v) in all {
        let slot = match p.as_str() {
            x if x == format!("{DCAT}keyword") || x == format!("{PROF}hasToken") => &mut h.keyword,
            x if x == format!("{DCTERMS}title") => &mut h.title,
            x if x == format!("{OWL}versionInfo") => &mut h.version,
            x if x == format!("{DCTERMS}identifier") => &mut h.identifier,
            x if x == format!("{DCTERMS}description") => &mut h.description,
            x if x == format!("{OWL}priorVersion") => &mut h.prior_version,
            x if x == format!("{OWL}versionIRI") => {
                if !h.uris.contains(v) {
                    h.uris.push(v.clone());
                }
                continue;
            }
            x if skip.iter().any(|s| s == x) => continue,
            _ => {
                h.fields.push((p.clone(), v.clone()));
                continue;
            }
        };
        if slot.is_none() {
            *slot = Some(v.clone());
        } else {
            h.fields.push((p.clone(), v.clone()));
        }
    }
    h
}

/// CGMES 2.4 dialect: the profile is described by the fixed values of a class `...Version`, in
/// attributes `shortName`, `entsoeURI*` and `baseURI*`.
fn version_class_header(subjects: &BTreeMap<String, Subject>) -> Header {
    let mut h = Header::default();
    let mut base = vec![];
    for (iri, s) in subjects {
        let (Some(v), Some((class, attr))) = (&s.fixed, local_name(iri).split_once('.')) else {
            continue;
        };
        if !class.ends_with("Version") {
            continue;
        }
        if attr == "shortName" {
            h.keyword = Some(v.clone());
        } else if attr.starts_with("entsoeURI") {
            h.uris.push(v.clone());
        } else if attr.starts_with("baseURI") {
            base.push(v.clone());
        }
    }
    h.uris.append(&mut base);
    h.title = subjects
        .values()
        .filter(|s| {
            s.types
                .iter()
                .any(|t| t.strip_prefix(CIMS) == Some("ClassCategory"))
        })
        .min_by_key(|s| s.order)
        .and_then(|s| s.label.clone());
    h
}

/// `M:0..n`, `M:1..1`, `M:1`, ...
fn multiplicity(s: &str) -> Option<Multiplicity> {
    let s = s.strip_prefix("M:")?;
    let (a, b) = s.split_once("..").unwrap_or((s, s));
    let bound = |x: &str| {
        if x == "n" {
            Some(None)
        } else {
            x.parse().ok().map(Some)
        }
    };
    Some(Multiplicity {
        min: bound(a)?.unwrap_or(0),
        max: bound(b)?,
    })
}

/// Entities left in an XML literal. Markup, if any, is kept.
fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

struct LineIndex(Vec<usize>);
impl LineIndex {
    fn new(data: &[u8]) -> Self {
        LineIndex(
            data.iter()
                .enumerate()
                .filter(|(_, b)| **b == b'\n')
                .map(|(i, _)| i)
                .collect(),
        )
    }
    fn line(&self, pos: u64) -> u32 {
        let pos = usize::try_from(pos).unwrap_or(usize::MAX);
        u32::try_from(self.0.partition_point(|&n| n < pos))
            .unwrap_or(u32::MAX)
            .saturating_add(1)
    }
}

/// First line of each `rdf:about` or `rdf:ID`. The RDF parser does not report positions of subjects.
fn element_lines(data: &[u8], base: &str) -> HashMap<String, u32> {
    let mut out = HashMap::new();
    for (n, line) in String::from_utf8_lossy(data).lines().enumerate() {
        for (key, hash) in [("rdf:about", ""), ("rdf:ID", "#")] {
            let Some((_, rest)) = line.split_once(key) else {
                continue;
            };
            let Some(rest) = rest.trim_start().strip_prefix('=').map(str::trim_start) else {
                continue;
            };
            let Some(q) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
                continue;
            };
            let Some(v) = rest[1..].split(q).next() else {
                continue;
            };
            let iri = if v.starts_with('#') || !hash.is_empty() {
                format!("{}{hash}{v}", base.split('#').next().unwrap_or(""))
            } else {
                v.to_owned()
            };
            out.entry(iri)
                .or_insert(u32::try_from(n + 1).unwrap_or(u32::MAX));
        }
    }
    out
}
