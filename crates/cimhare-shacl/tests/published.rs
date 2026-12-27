// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! ENTSO-E's shapes on ENTSO-E's models, if they are there.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_io::{Input, ReadOptions, read};
use cimhare_meta::{Registry, Source};
use cimhare_shacl::*;
use cimhare_store::Dataset;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const V3: &str =
    "conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0";

fn root() -> Option<PathBuf> {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let found = root.join("profiles/cgmes-3.0-ap").is_dir();
    if !found {
        eprintln!("skipped: no test data");
    }
    found.then_some(root)
}
struct Set {
    root: PathBuf,
    registry: Registry,
    shapes: Arc<Shapes>,
}
fn set(root: &Path, profiles: &[&str], shapes: &str) -> Set {
    let path = |p: &str| root.join("profiles").join(p);
    let mut registry = Registry::new();
    let sources: Vec<_> = profiles.iter().map(|p| Source::dir(path(p))).collect();
    registry.load("set", &sources).unwrap();
    Set {
        root: root.to_owned(),
        registry,
        shapes: Arc::new(Shapes::load(&[Input::path(path(shapes))]).unwrap()),
    }
}
impl Set {
    fn read(&self, paths: &[String]) -> Dataset {
        let inputs: Vec<_> = paths
            .iter()
            .map(|p| Input::path(self.root.join(p)))
            .collect();
        read(&self.registry, &inputs, &ReadOptions::default())
            .unwrap()
            .dataset
    }
    /// How often each shape has a result, and in what scopes shapes ran.
    fn check(&self, paths: &[String]) -> (BTreeMap<String, usize>, BTreeMap<&'static str, usize>) {
        let ds = self.read(paths);
        let r = validate(&ds, &self.shapes, &ValidateOptions::default());
        let mut found = BTreeMap::new();
        for x in r.results() {
            *found.entry(x.shape().name().to_owned()).or_default() += 1;
        }
        let mut scopes = BTreeMap::new();
        for run in r.runs() {
            *scopes.entry(run.scope().name()).or_default() += 1;
        }
        (found, scopes)
    }
}
const MRID: &str = "IdentifiedObject.mRID-cardinality";
fn only(n: usize) -> BTreeMap<String, usize> {
    BTreeMap::from([(MRID.to_owned(), n)])
}

/// The models conform, except that no SSH has the mRID that its shapes ask for.
#[test]
fn cgmes3() {
    let Some(root) = root() else { return };
    let s = set(&root, &["cgmes-3.0/CGMES/RDFS"], "cgmes-3.0-ap/CGMES/SHACL");
    assert_eq!(s.shapes.files().len(), 74);
    let at = |p: &str| vec![format!("{V3}/{p}")];
    let (found, scopes) = s.check(&at("MicroGrid/MicroGid-BaseCase/MicroGrid-BaseCase-Merged"));
    assert_eq!(found, only(27));
    assert!(scopes["instance"] > 0 && scopes["merged"] > 0, "{scopes:?}");
    // each SSH of an operator, and the one that supersedes it in the merged model
    let mut type3 = at("MicroGrid/MicroGrid-Type3/IGMs");
    type3.extend(at("MicroGrid/MicroGrid-Type3/CGMs"));
    assert_eq!(s.check(&type3).0, only(1056));
    assert_eq!(s.check(&at("FullGrid/FullGrid-Merged")).0, only(61));
    assert_eq!(s.check(&at("Svedala/Svedala-Merged")).0, only(271));
    assert_eq!(s.check(&at("RealGrid/RealGrid-Merged")).0, only(9070));

    // all operators share one EQ with common data, which makes none of them a merged model
    let grid = "models/relicapgrid/Instance";
    let galia = ["Galia", "boundaryData", "commonData"].map(|d| format!("{grid}/{d}/Grid/cimxml"));
    let (found, scopes) = s.check(&galia);
    assert_eq!(found[MRID], 15);
    assert!(
        scopes["model"] > 0 && !scopes.contains_key("merged"),
        "{scopes:?}"
    );
}

#[test]
fn cgmes24_and_network_codes() {
    let Some(root) = root() else { return };
    let s = set(
        &root,
        &["cgmes-2.4.15/CGMES/Original/RDFS"],
        "cgmes-2.4.15/CGMES/Enchanced/SHACL",
    );
    let (found, _) = s.check(&["conformity/2.4.15/casv2/RealGrid".into()]);
    // a model of buses and branches has no connectivity nodes
    assert_eq!(found["Terminal.ConnectivityNode-cardinality"], 26488);
    assert_eq!(found.len(), 2, "{found:?}");

    let s = set(
        &root,
        &["ncp-2.5.0/NCP/RDFS", "ncp-2.5.0/NCP/PROF"],
        "ncp-2.5.0/NCP/SHACL",
    );
    let sum = |operator: &str| {
        let path = format!("models/relicapgrid/Instance/{operator}/NetworkCode/cimxml");
        s.check(&[path]).0.values().sum::<usize>()
    };
    assert_eq!(
        ["Belgovia", "Espheim", "Galia", "Svedala"].map(sum),
        [2, 3, 0, 8]
    );
}

/// Mistakes in a model are found, each by its shape.
#[test]
fn mistakes() {
    let Some(root) = root() else { return };
    let s = set(&root, &["cgmes-3.0/CGMES/RDFS"], "cgmes-3.0-ap/CGMES/SHACL");
    let dir = root
        .join(V3)
        .join("MicroGrid/MicroGid-BaseCase/MicroGrid-BE-MAS");
    let mut eq = None;
    for f in std::fs::read_dir(dir).unwrap() {
        let p = f.unwrap().path();
        if p.to_string_lossy().contains("_EQ_") {
            eq = Some(std::fs::read_to_string(p).unwrap());
        }
    }
    let eq = eq.unwrap();
    let check = |from: &str, to: &str| {
        // the start and the end of the first element
        let data = eq.replacen(from, to, if from.starts_with('<') { 1 } else { 2 });
        assert_ne!(data, eq, "{from}");
        let input = Input::Bytes {
            name: "EQ.xml".into(),
            data: data.into_bytes(),
        };
        let ds = read(&s.registry, &[input], &ReadOptions::default())
            .unwrap()
            .dataset;
        let r = validate(&ds, &s.shapes, &ValidateOptions::default());
        r.results()
            .map(|x| format!("{} {}", x.shape().name(), x.constraint()))
            .collect::<Vec<_>>()
    };
    let before = check("</rdf:RDF>", "\n</rdf:RDF>");
    let new = |from, to| {
        let mut all = check(from, to);
        all.retain(|x| !before.contains(x));
        all.sort();
        all.dedup();
        all.join(", ")
    };
    let r = new("<cim:ACLineSegment.r>", "<cim:ACLineSegment.r>x");
    assert_eq!(
        r,
        "ACLineSegment.r-datatype Datatype, C:452:EQ:ACLineSegment.r:valueRange MinInclusive"
    );
    let r = new("cim:ACLineSegment.x>", "cim:ACLineSegment.y>");
    assert!(r.contains("ACLineSegment.x-cardinality MinCount"), "{r}");
}
