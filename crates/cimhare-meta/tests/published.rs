// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Import of the published ENTSO-E profiles. Skipped if they have not been fetched.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use cimhare_meta::*;
use std::path::PathBuf;
use std::sync::Arc;

fn load(dir: &str) -> Option<(Arc<ProfileSet>, Vec<Diagnostic>)> {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let dir = root.join("profiles").join(dir);
    if !dir.is_dir() {
        eprintln!("SKIPPED: {} not found, run ENTSOE/fetch", dir.display());
        return None;
    }
    Some(Registry::new().load("set", &[Source::dir(dir)]).unwrap())
}
/// classes, attributes, association ends, enumerations, profiles; checked against rdflib on 2026-12-17
fn counts(s: &ProfileSet) -> [usize; 5] {
    [
        s.classes().len(),
        s.attributes().len(),
        s.ends().len(),
        s.enumerations().len(),
        s.profiles().len(),
    ]
}

#[test]
fn cgmes_2_4_15() {
    let Some((s, d)) = load("cgmes-2.4.15/CGMES/Original/RDFS") else {
        return;
    };
    assert_eq!(d, []);
    assert_eq!(counts(&s), [401, 3157, 382, 48, 10]);
    // four files, one profile
    let eq = s
        .profile_by_uri("http://entsoe.eu/CIM/EquipmentShortCircuit/3/1")
        .unwrap();
    assert_eq!(
        s.profile_by_uri("http://entsoe.eu/CIM/EquipmentCore/3/1")
            .unwrap()
            .id(),
        eq.id()
    );
    assert_eq!(s.profiles_by_keyword("EQ").count(), 1);
}

#[test]
fn cgmes_3_0() {
    let Some((s, d)) = load("cgmes-3.0/CGMES/RDFS") else {
        return;
    };
    assert_eq!(d, []);
    assert_eq!(counts(&s), [443, 3178, 446, 51, 12]);
    let ssh = s.profiles_by_keyword("SSH").next().unwrap();
    assert!(ssh.dependencies().any(|p| p.keyword() == Some("EQ")));
}

#[test]
fn nc_2_5_0() {
    let Some((s, d)) = load("ncp-2.5.0/NCP/RDFS") else {
        return;
    };
    assert_eq!(counts(&s), [598, 1162, 1094, 86, 18]);
    assert_eq!(d.len(), 6, "{d:#?}");
}

#[test]
fn cgmes_and_nc_together() {
    let (Some((a, _)), Some((b, _))) = (load("cgmes-3.0/CGMES/RDFS"), load("ncp-2.5.0/NCP/RDFS"))
    else {
        return;
    };
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE")).join("profiles");
    let dirs = [
        Source::dir(root.join("cgmes-3.0/CGMES/RDFS")),
        Source::dir(root.join("ncp-2.5.0/NCP/RDFS")),
    ];
    let (s, _) = Registry::new().load("both", &dirs).unwrap();
    assert_eq!(s.profiles().len(), a.profiles().len() + b.profiles().len());
    assert_eq!(s.classes_by_name("Equipment").count(), 2);
}

fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE")).join("profiles")
}

/// The PROF files of NC name the profiles as data does, and list their resources.
#[test]
fn nc_with_prof() {
    let nc = root().join("ncp-2.5.0/NCP");
    if !nc.is_dir() {
        return;
    }
    let dirs = [
        Source::dir(root().join("cgmes-3.0/CGMES/RDFS")),
        Source::dir(nc.join("RDFS")),
        Source::dir(nc.join("PROF")),
    ];
    let (s, d) = Registry::new().load("both", &dirs).unwrap();
    let (alone, _) = Registry::new()
        .load("cgmes", &[Source::dir(root().join("cgmes-3.0/CGMES/RDFS"))])
        .unwrap();
    assert!(
        d.iter()
            .all(|d| d.kind != DiagnosticKind::ConflictingDetail
                || !d.location.source.contains("PROF")),
        "{d:#?}"
    );
    // the 18 NC profiles keep their classes, under the name data uses
    assert_eq!(s.profiles().len(), alone.profiles().len() + 18);
    let co = s
        .profile_by_uri("https://ap.cim4.eu/Contingency/2.3")
        .unwrap();
    // the RDFS's name stays, after PROF's
    let by_voc = s.profile_by_uri("https://ap-voc.cim4.eu/Contingency/2.3");
    assert_eq!(by_voc.map(|p| p.id()), Some(co.id()));
    assert_eq!(co.uris().next(), Some("https://ap.cim4.eu/Contingency/2.3"));
    assert_eq!(co.iri(), "https://ap.cim4.eu/Contingency/2.3");
    assert_eq!(co.keyword(), Some("CO"));
    assert_eq!(co.version(), Some("2.3.2"));
    assert!(co.identifier().is_some() && co.description().is_some());
    assert!(co.prior_version().is_some());
    assert!(
        co.fields()
            .any(|(p, _)| p == "http://purl.org/dc/terms/publisher")
    );
    assert!(co.classes().count() >= 4);
    let voc = co.vocabularies().next().unwrap();
    assert_eq!(voc.iri(), "https://ap-voc.cim4.eu/Contingency/2.3");
    assert_eq!(voc.role(), Role::Vocabulary);
    assert!(
        voc.artifacts()
            .next()
            .unwrap()
            .ends_with("Contingency-AP-Voc-RDFS2020.rdf")
    );
    let roles: Vec<Role> = co.resources().map(|r| r.role()).collect();
    for r in [
        Role::Vocabulary,
        Role::Constraints,
        Role::Validation,
        Role::Specification,
    ] {
        assert!(roles.contains(&r), "{r:?}");
    }
    let shacl = co.resources_with(Role::Constraints).next().unwrap();
    assert_eq!(
        shacl.conforms_to().collect::<Vec<_>>(),
        ["http://www.w3.org/ns/shacl"]
    );
    assert!(shacl.format().unwrap().ends_with("text/turtle") && shacl.label().is_some());
    // shared: the DatasetMetadata constraints are listed by most profiles
    let dm = s
        .resources()
        .find(|r| r.iri() == "https://ap-con.cim4.eu/DatasetMetadata-Simple/3.0")
        .unwrap();
    assert!(dm.profiles().count() > 10);
    assert!(dm.profiles().any(|p| p.id() == co.id()));
    // CGMES 3.0, without PROF: one vocabulary under the profile's own name
    let eq = s
        .profile_by_uri("http://iec.ch/TC57/ns/CIM/CoreEquipment-EU/3.0")
        .unwrap();
    let only: Vec<_> = eq.resources().collect();
    assert_eq!(only.len(), 1);
    assert_eq!(only[0].iri(), eq.iri());
    assert_eq!(eq.vocabularies().next().unwrap().id(), only[0].id());

    // PROF alone: profiles without classes
    let (p, _) = Registry::new()
        .load("prof", &[Source::dir(nc.join("PROF"))])
        .unwrap();
    assert_eq!(p.profiles().len(), 18);
    assert!(
        p.profiles()
            .all(|p| p.vocabularies().len() == 0 && p.classes().count() == 0)
    );
    // RDFS alone: named by the vocabulary, as before
    let (r, _) = Registry::new()
        .load("rdfs", &[Source::dir(nc.join("RDFS"))])
        .unwrap();
    assert!(
        r.profile_by_uri("https://ap-voc.cim4.eu/Contingency/2.3")
            .is_some()
    );
}

/// CGMES 3.0 has PROF files too (CGMES-AP): the profile has the RDFS's name, and its vocabulary its
/// own IRI and a bare file name.
#[test]
fn cgmes_3_0_with_prof() {
    let d = root().join("cgmes-3.0-ap/CGMES");
    if !d.join("PROF").is_dir() {
        return;
    }
    let (rdfs, _) = Registry::new()
        .load("rdfs", &[Source::dir(d.join("RDFS"))])
        .unwrap();
    let (s, diags) = Registry::new()
        .load(
            "both",
            &[Source::dir(d.join("RDFS")), Source::dir(d.join("PROF"))],
        )
        .unwrap();
    // no profile more: each PROF profile found its RDFS
    assert_eq!(s.profiles().len(), rdfs.profiles().len(), "{diags:#?}");
    assert!(s.profiles().all(|p| p.vocabularies().len() == 1));
    let eq = s
        .profile_by_uri("http://iec.ch/TC57/ns/CIM/CoreEquipment-EU/3.0")
        .unwrap();
    assert_eq!(eq.keyword(), Some("EQ"));
    assert!(eq.classes().count() > 100);
    let voc = eq.vocabularies().next().unwrap();
    assert_eq!(
        voc.iri(),
        "http://iec.ch/TC57/ns/CIM/CoreEquipment-EU/3.0/vocabulary"
    );
    // a bare file name, resolved against the xml:base of the PROF file, as RDF wants
    let artifacts: Vec<_> = voc.artifacts().collect();
    assert_eq!(artifacts.len(), 1);
    assert!(artifacts[0].ends_with("/61970-600-2_Equipment-AP-Voc-RDFS2020.rdf"));
    assert!(eq.resources_with(Role::Validation).count() > 0);
    assert!(eq.resources_with(Role::Constraints).count() > 0);
}
