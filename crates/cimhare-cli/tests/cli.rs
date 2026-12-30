// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Runs the program on small files, and on published models if they are there.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::Value as Json;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PROFILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/rdfs");

/// Exit code, standard output and standard error.
fn run(args: &[&str], cache: &Path) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_cimhare"))
        .args(args)
        .env_remove("CIMHARE_PROFILES")
        .env("XDG_CACHE_HOME", cache)
        .env("HOME", cache)
        .env("LOCALAPPDATA", cache)
        .output()
        .unwrap();
    let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
    (
        out.status.code().unwrap(),
        text(out.stdout),
        text(out.stderr),
    )
}
fn model(dir: &Path, name: &str, body: &str) {
    let data = format!(
        r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
<md:FullModel rdf:about="urn:uuid:8fdc7abd-3746-481a-a65e-3df56acd8b1{name}"><md:Model.version>7</md:Model.version><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>
{body}</rdf:RDF>"##
    );
    std::fs::write(dir.join(format!("{name}.xml")), data).unwrap();
}
/// Two files, and a function that runs a command on them.
fn small() -> (tempfile::TempDir, impl Fn(&str) -> (i32, String, String)) {
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("m");
    std::fs::create_dir(&models).unwrap();
    model(
        &models,
        "1",
        r##"<c:Line rdf:ID="_1"><c:Line.r>1.5</c:Line.r><c:Thing.name>a, "b"</c:Thing.name></c:Line>
<c:Line rdf:ID="_2"><c:Line.r>abc</c:Line.r></c:Line><c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_1"/></c:Pin>"##,
    );
    model(
        &models,
        "2",
        r##"<c:Line rdf:about="#_1"><c:Thing.name>other</c:Thing.name></c:Line>
<c:Pin rdf:ID="_q"><c:Pin.Line rdf:resource="#_gone"/></c:Pin>"##,
    );
    let at = dir.path().to_owned();
    let profiles = format!("test={PROFILES}/new-eq.rdf+{PROFILES}/old-ssh.rdf");
    let f = move |args: &str| {
        let models = models.display().to_string();
        let out = at.join("out").display().to_string();
        let mut all: Vec<String> = args
            .split(' ')
            .map(|a| a.replace("MODELS", &models).replace("OUT", &out))
            .collect();
        all.extend(["--profiles".into(), profiles.clone()]);
        run(&all.iter().map(String::as_str).collect::<Vec<_>>(), &at)
    };
    (dir, f)
}
fn lines(text: &str) -> Vec<Vec<&str>> {
    text.lines()
        .map(|l| l.split_whitespace().collect())
        .collect()
}

#[test]
fn inspect() {
    let (_dir, cli) = small();
    let (code, out, _) = cli("inspect MODELS");
    assert_eq!(code, 0);
    assert!(
        out.starts_with("Profile set   test\nFiles         2\n"),
        "{out}"
    );
    assert!(out.contains("EQ  version 7    3 objects\n"), "{out}");
    assert!(
        out.contains("Objects       4   (1 unresolved, 1 value on which files disagree)"),
        "{out}"
    );
    assert!(
        out.contains("  Line  2\n  Pin   2\nWarnings      1\n"),
        "{out}"
    );
    let (_, out, _) = cli("inspect MODELS --json");
    let v: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(
        (&v["objects"], &v["files"][0]["objects"]),
        (&4.into(), &3.into())
    );
    assert_eq!(v["files"][1]["header"]["version"], "7");
    assert_eq!(v["classes"][0]["name"], "Line");
    assert_eq!(v["warnings"][0]["kind"], "InvalidValue");
    assert_eq!(v["warnings"][0]["line"], 4);
}

#[test]
fn inspect_parts() {
    let (_dir, cli) = small();
    let ok = |args: &str| {
        let (code, out, err) = cli(args);
        assert_eq!(code, 0, "{args}: {err}");
        out
    };
    let out = ok("inspect MODELS --object _1");
    let found = lines(&out);
    assert_eq!(found[0], ["Line", "_1"]);
    assert_eq!(found[2], ["Line.r", "1.5"]);
    assert!(
        out.ends_with("Referred to by 1 object\n  Pin.Line  Pin _p\n"),
        "{out}"
    );
    assert!(ok("inspect MODELS --object _p").contains("Pin.Line  → Line _1\n"));
    let v: Json = serde_json::from_str(&ok("inspect MODELS --object _2 --json")).unwrap();
    assert_eq!(v["files"][0]["values"]["Line.r"]["invalid"], "abc");

    assert_eq!(ok("inspect MODELS --class Line"), "_1  a, \"b\"\n_2\n");
    assert_eq!(
        ok("inspect MODELS --class Pin --columns Line,Line/name,Line/r"),
        "object,Line,Line/name,Line/r\n_p,_1,\"a, \"\"b\"\"\",1.5\n_q,_gone,,\n"
    );
    let v: Json =
        serde_json::from_str(&ok("inspect MODELS --class Line --columns r --json")).unwrap();
    assert_eq!(v["objects"][0]["r"], 1.5);
    assert!(v["objects"][1]["r"].is_null());

    let found = ok("inspect MODELS --unresolved");
    assert_eq!(lines(&found)[1], ["_gone", "1", "reference", "Pin.Line"]);
    let found = ok("inspect MODELS --conflicts");
    let found = lines(&found);
    assert_eq!(found[1], ["Line", "_1", "Thing.name"]);
    assert_eq!(
        (found[2][1..].join(" "), found[3][1]),
        ("a, \"b\"".into(), "other")
    );

    assert!(ok("inspect MODELS --header").contains("  version   7\n"));
    let v: Json = serde_json::from_str(&ok("inspect MODELS --header --json")).unwrap();
    assert_eq!(
        v["files"][0]["header"]["profiles"][0],
        "http://example.org/EQ/1.2"
    );
}

#[test]
fn headers_need_no_profiles() {
    let (dir, _) = small();
    let models = dir.path().join("m").display().to_string();
    let (code, out, _) = run(&["inspect", "--header", &models], dir.path());
    assert_eq!((code, out.matches("profiles").count()), (0, 2));
}

#[test]
fn roundtrip() {
    let (dir, cli) = small();
    let (code, out, err) = cli("roundtrip MODELS");
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "2 files, 17 statements: the same after writing and reading again\n"
    );
    assert!(err.contains("abc"), "{err}");
    let (code, out, _) = cli("roundtrip MODELS --canonical --json --out OUT");
    let v: Json = serde_json::from_str(&out).unwrap();
    assert_eq!((code, v["differences"].as_array().unwrap().len()), (0, 0));
    assert!(dir.path().join("out/2.xml").exists());
    let (code, _, err) = cli("roundtrip MODELS --out OUT");
    assert_eq!(code, 2);
    assert!(err.contains("exists"), "{err}");
}

#[test]
fn profiles() {
    let (_dir, cli) = small();
    let (code, out, _) = cli("profiles");
    assert_eq!(code, 0);
    assert!(out.starts_with("test: "), "{out}");
    assert!(out.contains("  EQ   Equipment"), "{out}");
    let (_, out, _) = cli("profiles --json");
    let v: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(v["profile_sets"][0]["name"], "test");
    assert!(v["profile_sets"][0]["description"].is_object());
}

#[test]
fn errors() {
    let (dir, cli) = small();
    for (args, text) in [
        ("inspect MODELS --class line", "similar: Line"),
        ("inspect MODELS --object _no", "no object _no"),
        ("inspect MODELS/no.xml", "no.xml"),
        ("inspect MODELS --strict", "abc"),
        ("inspect MODELS --columns r", "--class"),
        (
            "inspect MODELS --conflicts --unresolved",
            "cannot be used with",
        ),
        ("inspect", "INPUT"),
        ("nothing", "unrecognized"),
    ] {
        let (code, out, err) = cli(args);
        assert_eq!((code, out.as_str()), (2, ""), "{args}");
        assert!(err.contains(text), "{args}: {err}");
    }
    let models = dir.path().join("m").display().to_string();
    let (code, _, err) = run(&["inspect", &models], dir.path());
    assert!(code == 2 && err.contains("CIMHARE_PROFILES"), "{err}");
}

/// `cimhare inspect … | head` is not an error.
#[test]
fn closed_output() {
    let (dir, _) = small();
    let mut child = Command::new(env!("CARGO_BIN_EXE_cimhare"))
        .args(["profiles", "--json", "--no-cache", "--profiles", PROFILES])
        .current_dir(dir.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
}

/// A published model, if it is there.
#[test]
fn published() {
    let data = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let rdfs = data.join("profiles/cgmes-2.4.15/CGMES/Original/RDFS");
    let model = data.join("conformity/2.4.15/casv2/MicroGrid/BaseCase_BC/CGMES_v2.4.15_MicroGridTestConfiguration_BC_Assembled_v2.zip");
    if !rdfs.is_dir() || !model.is_file() {
        eprintln!("skipped: no test data");
        return;
    }
    let cache = tempfile::tempdir().unwrap();
    let args = [
        "--profiles",
        &rdfs.display().to_string(),
        &model.display().to_string(),
    ];
    for command in [
        &["roundtrip"][..],
        &["roundtrip", "--canonical"],
        &["inspect"],
    ] {
        let (code, out, err) = run(&[command, &args].concat(), cache.path());
        assert_eq!(code, 0, "{out}{err}");
        assert!(out.contains("14"), "{out}");
    }
}

#[test]
fn query() {
    let (dir, cli) = small();
    let file = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        format!("query MODELS --query {}", path.display())
    };
    let q = file(
        "q",
        "SELECT ?l ?r ?n { ?l ex:Line.r ?r OPTIONAL { ?l ex:Thing.name ?n FILTER(?n != 'other') } } ORDER BY ?l",
    );
    let (code, out, err) = cli(&q);
    assert_eq!(code, 0, "{err}");
    let expected = [
        vec!["l", "r", "n"],
        vec!["_1", "1.5", "a,", "\"b\""],
        vec!["_2", "abc"],
        vec!["2", "rows"],
    ];
    assert_eq!(lines(&out), expected);
    let (_, out, _) = cli(&format!("{q} --csv"));
    assert_eq!(out, "l,r,n\n_1,1.5,\"a, \"\"b\"\"\"\n_2,abc,\n");
    let (_, out, _) = cli(&format!("{q} --json"));
    let j: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(j["columns"], serde_json::json!(["l", "r", "n"]));
    let row = serde_json::json!([{ "object": "_1", "class": "Line" }, 1.5, "a, \"b\""]);
    assert_eq!(j["rows"][0], row);
    assert!(j["rows"][1][2].is_null());

    let q = file(
        "graphs",
        "SELECT DISTINCT ?g { GRAPH ?g { ?l ex:Line.r ?r } }",
    );
    let (_, out, _) = cli(&format!("{q} --graphs-of-files --csv"));
    assert!(out.starts_with("g\nfile:"), "{out}");

    let q = file("text", "ASK { ?l ex:Line.r '1.5' }");
    let (code, out, err) = cli(&q);
    assert_eq!((code, out.as_str()), (0, "false\n"));
    assert!(err.contains("query: ") && err.contains("FILTER"), "{err}");
    let (code, out, _) = cli(&format!("{q} --text"));
    assert_eq!((code, out.as_str()), (0, "true\n"));
    assert_eq!(cli("query MODELS -e ASK{}").1, "true\n");

    let (code, _, err) = cli(&file("bad", "SELECT"));
    assert_eq!(code, 2);
    assert!(err.contains("not a valid query"), "{err}");
    assert_eq!(cli("query MODELS --query OUT").0, 2);
    assert_eq!(cli("query MODELS").0, 2);
}

#[test]
fn validate() {
    let (dir, cli) = small();
    let shapes = dir.path().join("s.ttl");
    let write = |severity: &str| {
        let text = format!(
            "@prefix sh: <http://www.w3.org/ns/shacl#> . @prefix c: <http://example.org/cim#> . @prefix s: <http://s#> .
            s:Name a sh:PropertyShape ; sh:targetClass c:Pin , c:Line ; sh:path c:Thing.name ; sh:minCount 1 ;
                sh:severity sh:{severity} ; sh:message 'no name' ; sh:js 'x' ."
        );
        std::fs::write(&shapes, text).unwrap();
    };
    write("Warning");
    let args = format!(
        "validate MODELS --scope together --shapes {}",
        shapes.display()
    );
    let (code, out, err) = cli(&format!("{args} --examples 2"));
    assert_eq!(code, 0, "{err}");
    let expected = [
        "Warning: Name (3)",
        "  no name",
        "  in s.ttl",
        "at least 1 needed, has 0",
        "and 1 more",
        "sh:js is not supported",
        "3 results; 1 of 1 shape files are for these files",
    ];
    for e in expected {
        assert!(out.contains(e), "{e}: {out}");
    }
    let (code, out, _) = cli(&format!("{args} --severity violation --json"));
    let j: Json = serde_json::from_str(&out).unwrap();
    assert_eq!((code, &j["conforms"]), (0, &Json::Bool(true)));
    let (_, out, _) = cli(&format!("{args} --severity warning --limit 2"));
    for e in ["Warning: Name (2)", "stopped at the limit of 2 results"] {
        assert!(out.contains(e), "{e}: {out}");
    }
    assert_eq!(cli(&format!("{args} --limit 0")).0, 2);
    let file = dir.path().join("report.ttl");
    let with_report = format!("{args} --report {}", file.display());
    assert_eq!(cli(&with_report).0, 0);
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("a sh:ValidationResult").count(), 3, "{text}");
    assert_eq!(cli(&with_report).0, 2, "the file exists");
    write("Violation");
    let (code, out, _) = cli(&format!("{args} --json"));
    assert_eq!(code, 1);
    let j: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(j["conforms"], false);
    let first = &j["results"][0];
    assert_eq!(first["constraint"], "MinCount");
    assert_eq!(first["property"], "Thing.name");
    assert_eq!(j["runs"][0]["files"].as_array().unwrap().len(), 2);
    assert_eq!(j["not_run"][0]["shape"], "http://s#Name");
    // each file alone: line 1 has a name in both
    let (_, out, _) = cli(&format!("{} --json", args.replace("together", "instance")));
    let j: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(j["results"].as_array().unwrap().len(), 3);
    let query = "@prefix sh: <http://www.w3.org/ns/shacl#> . @prefix c: <http://example.org/cim#> .
        <http://s#Q> a sh:NodeShape ; sh:targetClass c:Pin ; sh:sparql [ sh:message 'of {$this}' ; sh:select 'SELECT $this { $this a ?c }' ] .";
    std::fs::write(&shapes, query).unwrap();
    let (code, out, err) = cli(&format!("{args} --timeout 60 --json"));
    assert_eq!(code, 1, "{err}");
    let j: Json = serde_json::from_str(&out).unwrap();
    assert_eq!(j["results"][0]["constraint"], "SPARQL");
    assert!(
        j["results"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("of ")
    );
    // each result with its own message
    let (_, out, _) = cli(&args);
    for r in j["results"].as_array().unwrap() {
        let message = r["message"].as_str().unwrap();
        assert_eq!(out.matches(message).count(), 1, "{message}: {out}");
    }
    assert!(j["results"].as_array().unwrap().len() > 1);
    assert_eq!(cli(&format!("{args} --timeout -1")).0, 2);
    assert_eq!(cli("validate MODELS --shapes OUT").0, 2);
    assert_eq!(cli("validate MODELS").0, 2);
}
