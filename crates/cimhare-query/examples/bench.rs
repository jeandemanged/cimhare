// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Times queries as programs run them that convert a model: many, most of them small.
//!
//! `cargo run --release -p cimhare-query --example bench -- PROFILES FILE...`: the folder of the RDFS files, and the model.
//! The last column changes only if the rows do, in whatever order they are.
#![allow(clippy::unwrap_used, clippy::print_stdout)]

use cimhare_io::{Input, ReadOptions, read};
use cimhare_meta::{Registry, Source};
use cimhare_query::{Answer, QueryOptions, Values, query};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

const QUERIES: &[(&str, &str)] = &[
    ("nothing", "SELECT * { ?s a cim:Nothing }"),
    (
        "models",
        "SELECT ?m ?t { ?m a md:FullModel OPTIONAL { ?m md:Model.scenarioTime ?t } }",
    ),
    (
        "dependencies",
        "SELECT ?m (GROUP_CONCAT(STR(?d)) AS ?all) { ?m md:Model.DependentOn ?d } GROUP BY ?m",
    ),
    ("files", "SELECT DISTINCT ?g { GRAPH ?g { ?s ?p ?o } }"),
    (
        "one of a class",
        "SELECT * { ?s a cim:ControlArea OPTIONAL { ?s cim:IdentifiedObject.name ?n } }",
    ),
    (
        "voltage levels",
        "SELECT * { ?v a cim:VoltageLevel ; cim:IdentifiedObject.name ?n ; cim:VoltageLevel.Substation ?s ; \
        cim:VoltageLevel.BaseVoltage ?b . ?b cim:BaseVoltage.nominalVoltage ?u OPTIONAL { ?v cim:VoltageLevel.highVoltageLimit ?h } }",
    ),
    (
        "substations",
        "SELECT * { { SELECT ?s (MIN(?x) AS ?r) { ?s a cim:Substation ; cim:Substation.Region ?x } GROUP BY ?s } \
        ?s cim:IdentifiedObject.name ?n . ?r cim:IdentifiedObject.name ?rn ; cim:SubGeographicalRegion.Region ?g . \
        ?g cim:IdentifiedObject.name ?gn }",
    ),
    (
        "lines",
        "SELECT * { GRAPH ?g { ?l a cim:ACLineSegment ; cim:ACLineSegment.r ?r ; cim:ACLineSegment.x ?x . \
        ?t1 a cim:Terminal ; cim:Terminal.ConductingEquipment ?l ; cim:ACDCTerminal.sequenceNumber 1 . \
        ?t2 a cim:Terminal ; cim:Terminal.ConductingEquipment ?l ; cim:ACDCTerminal.sequenceNumber 2 } }",
    ),
    (
        "switches",
        "SELECT * { GRAPH ?g { ?s a ?c . ?c rdfs:subClassOf* cim:Switch . \
        ?t1 a cim:Terminal ; cim:Terminal.ConductingEquipment ?s . ?t2 a cim:Terminal ; cim:Terminal.ConductingEquipment ?s . \
        OPTIONAL { ?s cim:Switch.normalOpen ?o } OPTIONAL { ?s cim:Equipment.EquipmentContainer ?e } } \
        OPTIONAL { GRAPH ?ssh { ?s cim:Switch.open ?open } } }",
    ),
    (
        "terminals",
        "SELECT * { GRAPH ?g { ?t a cim:Terminal ; cim:Terminal.ConductingEquipment ?e } \
        OPTIONAL { GRAPH ?ssh { ?t cim:ACDCTerminal.connected ?c } } \
        OPTIONAL { GRAPH ?tp { ?t cim:Terminal.TopologicalNode ?n } } \
        OPTIONAL { GRAPH ?h { ?n cim:IdentifiedObject.name ?name } } }",
    ),
    (
        "nodes",
        "SELECT * { ?c a cim:ConnectivityNode ; cim:IdentifiedObject.name ?n \
        OPTIONAL { { SELECT ?c (MIN(?x) AS ?t) { ?c cim:ConnectivityNode.TopologicalNode ?x } GROUP BY ?c } \
        ?v cim:SvVoltage.TopologicalNode ?t ; cim:SvVoltage.v ?u } }",
    ),
    (
        "loads",
        "SELECT * { ?l a/rdfs:subClassOf* cim:EnergyConsumer ; cim:IdentifiedObject.name ?n \
        OPTIONAL { ?l cim:EnergyConsumer.p ?p ; cim:EnergyConsumer.q ?q } }",
    ),
    (
        "generators",
        "SELECT * { ?m a cim:SynchronousMachine ; cim:RotatingMachine.GeneratingUnit ?u . ?u a ?c ; \
        cim:GeneratingUnit.minOperatingP ?min ; cim:GeneratingUnit.maxOperatingP ?max \
        OPTIONAL { ?m cim:RegulatingCondEq.RegulatingControl ?k OPTIONAL { ?k cim:RegulatingControl.targetValue ?v } } }",
    ),
    (
        "limits",
        "SELECT * { ?s a cim:OperationalLimitSet OPTIONAL { ?s cim:OperationalLimitSet.Terminal ?t } \
        ?l cim:OperationalLimit.OperationalLimitSet ?s ; cim:OperationalLimit.OperationalLimitType ?k ; a ?c \
        OPTIONAL { ?k cim:IdentifiedObject.name ?n } }",
    ),
    (
        "after optional",
        "SELECT * { GRAPH ?g { ?l a ?type ; cim:Equipment.EquipmentContainer ?v OPTIONAL { ?l cim:IdentifiedObject.name ?n } \
        OPTIONAL { ?l cim:EnergyConsumer.p ?p } VALUES ?type { cim:EnergyConsumer cim:ConformLoad cim:NonConformLoad } \
        ?t a cim:Terminal ; cim:Terminal.ConductingEquipment ?l } }",
    ),
    (
        "between optionals",
        "SELECT * { GRAPH ?g { ?s a ?type ; cim:Equipment.EquipmentContainer ?v \
        VALUES ?type { cim:Switch cim:Breaker cim:Disconnector cim:LoadBreakSwitch cim:GroundDisconnector } \
        OPTIONAL { ?s cim:IdentifiedObject.name ?n } OPTIONAL { ?s cim:Switch.retained ?r } \
        ?t1 a cim:Terminal ; cim:Terminal.ConductingEquipment ?s OPTIONAL { ?t1 cim:ACDCTerminal.sequenceNumber ?n1 } \
        ?t2 a cim:Terminal ; cim:Terminal.ConductingEquipment ?s OPTIONAL { ?t2 cim:ACDCTerminal.sequenceNumber ?n2 } \
        FILTER(STR(?n1) = '1' && STR(?n2) = '2') } }",
    ),
    (
        "without",
        "SELECT * { ?t a cim:Terminal FILTER NOT EXISTS { ?t cim:Terminal.ConnectivityNode ?n } }",
    ),
    (
        "minus",
        "SELECT * { ?e a cim:Breaker MINUS { ?e cim:Switch.open true } }",
    ),
    (
        "counts",
        "SELECT ?c (COUNT(?s) AS ?n) { ?s a ?c } GROUP BY ?c",
    ),
];

fn main() {
    let mut args = std::env::args().skip(1);
    let profiles = args.next().unwrap();
    let mut sources = vec![];
    for f in std::fs::read_dir(profiles).unwrap() {
        let p = f.unwrap().path();
        if p.extension().is_some_and(|x| x == "rdf") {
            let data = std::fs::read(&p).unwrap();
            let name = p.display().to_string();
            sources.push(Source::Bytes { name, data });
        }
    }
    let mut r = Registry::new();
    r.load("bench", &sources).unwrap();
    let files: Vec<_> = args.map(Input::path).collect();
    let options = ReadOptions {
        profile_set: Some("bench".into()),
        ..Default::default()
    };
    let ds = read(&r, &files, &options).unwrap().dataset;
    let mut total = 0.0;
    for values in [Values::Typed, Values::Text] {
        println!("{values:?}");
        for (name, q) in QUERIES {
            let options = QueryOptions {
                values,
                ..Default::default()
            };
            let (mut times, mut sum, mut count) = (vec![], 0_u64, 0);
            let start = Instant::now();
            while times.len() < 3 || times.len() < 25 && start.elapsed().as_secs_f64() < 0.4 {
                let before = Instant::now();
                let out = query(&ds, q, &options).unwrap();
                times.push(before.elapsed().as_secs_f64() * 1e3);
                let Answer::Rows(rows) = out.answer else {
                    continue;
                };
                (sum, count) = (0, rows.iter().count());
                for row in rows.iter() {
                    let mut h = DefaultHasher::new();
                    format!("{row:?}").hash(&mut h);
                    sum = sum.wrapping_add(h.finish());
                }
            }
            times.sort_by(f64::total_cmp);
            let median = times[times.len() / 2];
            total += median;
            println!("{name:16} {median:10.3} ms {count:8} rows  {sum:016x}");
        }
    }
    println!("{:16} {total:10.3} ms", "all");
}
