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
/// So many without mRID, and these.
fn and(n: usize, more: &[(&str, usize)]) -> BTreeMap<String, usize> {
    let all = more.iter().copied().chain([(MRID, n)]);
    all.map(|(name, n)| (name.to_owned(), n)).collect()
}

/// No SSH has the mRID that its shapes ask for. The rest is from rules in SPARQL, and correct.
#[test]
fn cgmes3() {
    let Some(root) = root() else { return };
    let s = set(&root, &["cgmes-3.0/CGMES/RDFS"], "cgmes-3.0-ap/CGMES/SHACL");
    assert_eq!(s.shapes.files().len(), 74);
    let at = |p: &str| vec![format!("{V3}/{p}")];
    let (found, scopes) = s.check(&at("MicroGrid/MicroGid-BaseCase/MicroGrid-BaseCase-Merged"));
    let micro = [
        ("C:456:SSH:NA:singleActivePowerSlack", 1),
        ("C:600:ALL:NA:GENC4", 6),
        ("C:600:EQ:Substation:count", 1),
    ];
    assert_eq!(found, and(27, &micro));
    assert!(scopes["instance"] > 0 && scopes["merged"] > 0, "{scopes:?}");
    // each SSH of an operator, and the one that supersedes it in the merged model
    let mut type3 = at("MicroGrid/MicroGrid-Type3/IGMs");
    type3.extend(at("MicroGrid/MicroGrid-Type3/CGMs"));
    let expected = [
        ("C:456:SSH:NA:singleActivePowerSlack", 48),
        ("C:456:SV:SvPowerFlow.p:synchronousMachine", 1),
        // the TP of the Netherlands uses seven nodes that only the one of Belgium has, each hour
        ("C:600:ALL:NA:FBOD4", 7 * 24),
        ("C:600:ALL:NA:GENC4", 6),
        ("C:600:EQ:Substation:count", 1),
    ];
    assert_eq!(s.check(&type3).0, and(1056, &expected));
    let full = [
        ("C:301:EQ:ACLineSegment:baseVoltage", 5),
        ("C:301:SSH:CsConverter.targetAlpha:applicability", 1),
        ("C:301:SSH:CsConverter.targetGamma:applicability", 1),
    ];
    assert_eq!(s.check(&at("FullGrid/FullGrid-Merged")).0, and(61, &full));
    let svedala = [
        ("C:452:EQ:SynchronousMachine.type:condenser", 1),
        ("C:600:ALL:NA:FBOD4", 1),
    ];
    assert_eq!(s.check(&at("Svedala/Svedala-Merged")).0, and(271, &svedala));
    // its EQ does not depend on the boundary
    let real = [("C:600:ALL:NA:PROF10", 1)];
    assert_eq!(s.check(&at("RealGrid/RealGrid-Merged")).0, and(9070, &real));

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
        let (mut found, _) = s.check(&[path]);
        // Espheim: two references to a remedial action name a file instead. And references to the grid, which is not loaded, and how many objects each class has
        let missing = found.remove("C:600:ALL:NA:FBOD4").unwrap_or(0);
        assert!(found.remove("ClassCount").is_some());
        (missing, found.values().sum::<usize>())
    };
    assert_eq!(
        ["Belgovia", "Espheim", "Galia", "Svedala"].map(sum),
        [(138, 2), (490, 5), (56, 0), (355, 8)]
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

/// How headers put files together.
#[test]
fn headers() {
    let Some(root) = root() else { return };
    let s = set(&root, &["cgmes-3.0/CGMES/RDFS"], "cgmes-3.0-ap/CGMES/SHACL");
    let micro = root.join(V3).join("MicroGrid/MicroGid-BaseCase");
    let mut files = vec![];
    for dir in ["MicroGrid-BE-MAS", "MicroGrid-BD-MAS"] {
        for f in std::fs::read_dir(micro.join(dir)).unwrap() {
            let p = f.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            files.push((name, std::fs::read_to_string(p).unwrap()));
        }
    }
    let get = |part: &str| files.iter().find(|f| f.0.contains(part)).unwrap().clone();
    let check = |files: &[(String, String)]| {
        let input = |(name, data): &(String, String)| Input::Bytes {
            name: name.clone(),
            data: data.clone().into_bytes(),
        };
        let inputs: Vec<_> = files.iter().map(input).collect();
        let ds = read(&s.registry, &inputs, &ReadOptions::default())
            .unwrap()
            .dataset;
        let r = validate(&ds, &s.shapes, &ValidateOptions::default());
        let of_models = r.runs().iter().filter(|r| r.scope() == Scope::Model);
        let mut models: Vec<_> = of_models.map(|r| r.instances().to_vec()).collect();
        models.sort();
        models.dedup();
        let no_model = r.not_run().filter(|n| n.1.instance().is_some());
        let mut no_model: Vec<_> = no_model.map(|n| n.1.reason().to_owned()).collect();
        no_model.sort();
        no_model.dedup();
        (models, no_model)
    };
    let (models, not) = check(&files);
    assert_eq!((models.len(), &not[..]), (1, &[][..]));

    // ids in upper case where they are referred to
    let upper = files.iter().map(|(name, data)| {
        let tag = "Model.DependentOn rdf:resource=\"";
        let mut parts = data.split(tag);
        let mut out = parts.next().unwrap().to_owned();
        for p in parts {
            let (id, rest) = p.split_once('"').unwrap();
            let id = id.replace("urn:uuid:", "").to_uppercase();
            out += &format!("{tag}urn:uuid:{id}\"{rest}");
        }
        (name.clone(), out)
    });
    assert_eq!(check(&upper.collect::<Vec<_>>()), (models, vec![]));

    // an SSH that supersedes another one, without an SV
    let (name, ssh) = get("_SSH_");
    let start = ssh.find("FullModel rdf:about=\"").unwrap() + 21;
    let id = ssh[start..].split('"').next().unwrap();
    let new = ssh
        .replacen(id, "urn:uuid:00000000-0000-4000-8000-000000000001", 1)
        .replacen(
            "</md:FullModel>",
            &format!("<md:Model.Supersedes rdf:resource=\"{id}\"/></md:FullModel>"),
            1,
        );
    let mut both: Vec<_> = files
        .iter()
        .filter(|f| !f.0.contains("_SV_"))
        .cloned()
        .collect();
    both.push((name.replace("_SSH_", "_SSH_new_"), new));
    let (models, not) = check(&both);
    assert_eq!((models.len(), not), (2, vec![]));

    // without the EQ, what refers to it is reported
    let (models, not) = check(&[get("_DL_")]);
    assert!(models.is_empty());
    assert!(
        not.len() == 1 && not[0].contains("no EQ that is loaded"),
        "{not:?}"
    );
}

/// Which files make a model, for several states of one operator and for merged models.
#[test]
fn states() {
    let Some(root) = root() else { return };
    let mut registry = Registry::new();
    let rdfs = Source::dir(root.join("profiles/cgmes-3.0/CGMES/RDFS"));
    registry.load("set", &[rdfs]).unwrap();
    let ttl = "@prefix sh: <http://www.w3.org/ns/shacl#> . @prefix rdf: <http://www.w3.org/1999/02/22-rdf-syntax-ns#> .
        <http://s#P> a sh:PropertyShape ; sh:targetSubjectsOf rdf:type ; sh:path rdf:type ; sh:minCount 1 .";
    let shapes = Input::Bytes {
        name: "x-CrossProfile.ttl".into(),
        data: ttl.into(),
    };
    let shapes = Arc::new(Shapes::load(&[shapes]).unwrap());
    // name, what it depends on, what it supersedes, time
    type File<'a> = (&'a str, &'a [&'a str], &'a [&'a str], &'a str);
    let models = |files: &[File<'_>]| {
        let input = |(name, on, old, time): &File<'_>| {
            let kind = name.split('_').next().unwrap();
            let iri = match kind {
                "EQ" => "CoreEquipment-EU/3.0",
                "SSH" => "SteadyStateHypothesis-EU/3.0",
                "TP" => "Topology-EU/3.0",
                _ => "StateVariables-EU/3.0",
            };
            let refer = |tag: &str, all: &[&str]| -> String {
                let one = |x: &&str| format!(r#"<md:Model.{tag} rdf:resource="urn:x:{x}"/>"#);
                all.iter().map(one).collect()
            };
            let data = format!(
                r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cim="http://iec.ch/TC57/CIM100#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
                <md:FullModel rdf:about="urn:x:{name}"><md:Model.scenarioTime>{time}</md:Model.scenarioTime><md:Model.profile>http://iec.ch/TC57/ns/CIM/{iri}</md:Model.profile>{}{}</md:FullModel>
                <cim:Terminal rdf:about="#_{name}"/></rdf:RDF>"##,
                refer("DependentOn", on),
                refer("Supersedes", old),
            );
            Input::Bytes {
                name: format!("{name}.xml"),
                data: data.into_bytes(),
            }
        };
        let inputs: Vec<_> = files.iter().map(input).collect();
        let ds = read(&registry, &inputs, &ReadOptions::default())
            .unwrap()
            .dataset;
        let r = validate(&ds, &shapes, &ValidateOptions::default());
        let name = |i: &cimhare_store::InstanceId| {
            let place = ds.instances().position(|x| x.id() == *i).unwrap();
            files[place].0
        };
        let run = |r: &Run| {
            let mut all: Vec<_> = r.instances().iter().map(name).collect();
            all.sort_unstable();
            format!("{}: {}", r.scope().name(), all.join(" "))
        };
        let mut all: Vec<_> = r.runs().iter().map(run).collect();
        all.sort();
        all
    };
    const T: &str = "2030-01-01T15:30:00Z";
    // the TP is of the first SSH, and the SV of the one that supersedes it
    let one: [File<'_>; 5] = [
        ("EQ_a", &[], &[], T),
        ("SSH_1", &["EQ_a"], &[], T),
        ("SSH_2", &["EQ_a"], &["SSH_1"], T),
        ("TP_1", &["EQ_a", "SSH_1"], &[], T),
        ("SV_2", &["TP_1", "SSH_2"], &[], T),
    ];
    let expected = ["model: EQ_a SSH_1 TP_1", "model: EQ_a SSH_2 SV_2 TP_1"];
    assert_eq!(models(&one), expected);
    // the solution is of the first one
    let mut first = one;
    first[4].1 = &["TP_1", "SSH_1"];
    let expected = ["model: EQ_a SSH_1 SV_2 TP_1", "model: EQ_a SSH_2 TP_1"];
    assert_eq!(models(&first), expected);

    // two merged models that both supersede the SSH of an operator
    let two: [File<'_>; 10] = [
        ("EQ_a", &[], &[], T),
        ("EQ_b", &[], &[], T),
        ("SSH_a", &["EQ_a"], &[], T),
        ("SSH_b", &["EQ_b"], &[], T),
        ("SSH_a1", &["EQ_a"], &["SSH_a"], T),
        ("SSH_a2", &["EQ_a"], &["SSH_a"], T),
        ("TP_a", &["EQ_a", "SSH_a"], &[], T),
        ("TP_b", &["EQ_b", "SSH_b"], &[], T),
        ("SV_1", &["TP_a", "TP_b", "SSH_a1", "SSH_b"], &[], T),
        ("SV_2", &["TP_a", "TP_b", "SSH_a2", "SSH_b"], &[], T),
    ];
    let merged = |files: &[File<'_>]| -> Vec<String> {
        let all = models(files).into_iter();
        all.filter(|m| m.starts_with("merged")).collect()
    };
    let expected = [
        "merged: EQ_a EQ_b SSH_a1 SSH_b SV_1 TP_a TP_b",
        "merged: EQ_a EQ_b SSH_a2 SSH_b SV_2 TP_a TP_b",
    ];
    assert_eq!(merged(&two), expected);
    // the second one is of the original SSH
    let mut original = two;
    original[9].1 = &["TP_a", "TP_b", "SSH_b"];
    let expected = [
        "merged: EQ_a EQ_b SSH_a1 SSH_b SV_1 TP_a TP_b",
        "merged: EQ_a EQ_b SSH_a2 SSH_b SV_2 TP_a TP_b",
    ];
    assert_eq!(merged(&original), expected);
    let mut without: Vec<_> = original.to_vec();
    without.remove(5);
    let expected = [
        "merged: EQ_a EQ_b SSH_a SSH_b SV_2 TP_a TP_b",
        "merged: EQ_a EQ_b SSH_a1 SSH_b SV_1 TP_a TP_b",
    ];
    assert_eq!(merged(&without), expected);

    // two hours whose TP only depend on the EQ, with times written in other ways
    let hours: [File<'_>; 5] = [
        ("EQ_a", &[], &[], T),
        ("SSH_1", &["EQ_a"], &[], T),
        ("SSH_2", &["EQ_a"], &[], "2030-01-01T16:30:00Z"),
        ("TP_1", &["EQ_a"], &[], "2030-01-01T15:30:00.000Z"),
        ("TP_2", &["EQ_a"], &[], "2030-01-01T17:30:00+01:00"),
    ];
    let expected = ["model: EQ_a SSH_1 TP_1", "model: EQ_a SSH_2 TP_2"];
    assert_eq!(models(&hours), expected);
}
