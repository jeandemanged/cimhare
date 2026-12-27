// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! `cimhare codegen`: the small profiles here, and the published ones with Python if they are there.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

const PROFILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/rdfs");

fn codegen(profiles: &Path, name: &str, out: &Path, cache: &Path) -> String {
    let package = format!("org.example.{name}");
    let run = Command::new(env!("CARGO_BIN_EXE_cimhare"))
        .args([
            "--profiles",
            profiles.to_str().unwrap(),
            "codegen",
            "--name",
            name,
            "--lang",
            "python,java",
            "--java-package",
            &package,
            "--out",
        ])
        .arg(out)
        .env_remove("CIMHARE_PROFILES")
        .env("XDG_CACHE_HOME", cache)
        .env("HOME", cache)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{err}");
    String::from_utf8(run.stdout).unwrap()
}

#[test]
fn small() {
    let dir = tempfile::tempdir().unwrap();
    let said = codegen(
        Path::new(PROFILES),
        "small",
        &dir.path().join("out"),
        dir.path(),
    );
    assert!(
        said.starts_with("python: ") && said.contains("\njava: "),
        "{said}"
    );
    let pkg = dir.path().join("out/python/small");
    // one module per class, re-exported by the package
    let read = |f: &str| std::fs::read_to_string(pkg.join(f)).unwrap();
    let text = read("__init__.py");
    assert!(
        text.contains("from .classes.line import Line as Line")
            && text.contains("from .classes.pin import Pin as Pin"),
        "{text}"
    );
    assert!(read("classes/line.py").contains("class Line("));
    assert!(read("dataset.py").contains("def lines(self) -> cimhare.Objects[Line]:"));
    assert!(pkg.join("py.typed").exists());
    assert_eq!(std::fs::read_dir(pkg.join("profiles")).unwrap().count(), 2);
    // java needs its package
    let run = Command::new(env!("CARGO_BIN_EXE_cimhare"))
        .args([
            "--profiles",
            PROFILES,
            "codegen",
            "--name",
            "x",
            "--lang",
            "java",
            "--out",
        ])
        .arg(dir.path())
        .env("XDG_CACHE_HOME", dir.path())
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&run.stderr).contains("--java-package"));
}

/// The shapes go into the packages, and a class cannot take the names of the methods for them.
#[test]
fn shapes() {
    let dir = tempfile::tempdir().unwrap();
    let (rdfs, out) = (dir.path().join("rdfs"), dir.path().join("out"));
    std::fs::create_dir(&rdfs).unwrap();
    for f in std::fs::read_dir(PROFILES).unwrap() {
        let f = f.unwrap();
        if f.path().is_file() {
            let text = std::fs::read_to_string(f.path()).unwrap();
            std::fs::write(rdfs.join(f.file_name()), text.replace("Pin", "Shape")).unwrap();
        }
    }
    let ttl = dir.path().join("s.ttl");
    std::fs::write(&ttl, "").unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_cimhare"))
        .arg("--profiles")
        .arg(&rdfs)
        .args(["codegen", "--name", "t", "--lang", "python,java"])
        .args(["--java-package", "org.example.t", "--shapes"])
        .arg(&ttl)
        .arg("--out")
        .arg(&out)
        .env("XDG_CACHE_HOME", dir.path())
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    let java = out.join("java/src/main");
    assert!(java.join("resources/org/example/t/shapes.zip").exists());
    assert!(out.join("python/t/shapes.zip").exists());
    let text = std::fs::read_to_string(java.join("java/org/example/t/TDataset.java")).unwrap();
    assert_eq!(text.matches(" shapes() {").count(), 1, "{text}");
    assert!(text.contains("CimObjects<Shape> shapes_()"), "{text}");
}

/// CGMES 2.4.15, 3.0 and NC generate; with the Python of `bindings/python/.venv`, they pass
/// `mypy --strict`, and typed and dynamic access agree on MicroGrid.
#[test]
fn published() {
    let data = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../ENTSOE"));
    let sets = [
        ("cgmes2", "profiles/cgmes-2.4.15/CGMES/Original/RDFS"),
        ("cgmes3", "profiles/cgmes-3.0/CGMES/RDFS"),
        ("ncp", "profiles/ncp-2.5.0/NCP/RDFS"),
    ];
    if !data.join(sets[1].1).is_dir() {
        eprintln!("skipped: no test data");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    for (name, rdfs) in sets {
        codegen(&data.join(rdfs), name, &out.join(name), dir.path());
    }
    // the Java code compiles with the core, every warning an error, if a JDK 25 or newer is there
    if let Some(javac) = javac_25() {
        let core = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../bindings/java/cimhare/src/main/java/io/github/jeandemanged/cimhare"
        ));
        let sources: Vec<PathBuf> = std::fs::read_dir(core)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        for (name, _) in sets {
            let mut all = sources.clone();
            collect_java(&out.join(name).join("java"), &mut all);
            // hundreds of files: in an argument file, as Windows limits the command line; quoted,
            // with forward slashes, as javac reads backslashes there as escapes
            let list: String = all
                .iter()
                .map(|p| format!("\"{}\"\n", p.display().to_string().replace('\\', "/")))
                .collect();
            let argfile = dir.path().join(format!("{name}-sources.txt"));
            std::fs::write(&argfile, list).unwrap();
            let run = Command::new(&javac)
                .args(["-Xlint:all,-restricted", "-Werror", "-d"])
                .arg(dir.path().join("classes").join(name))
                .arg(format!("@{}", argfile.display()))
                .output()
                .unwrap();
            assert!(
                run.status.success(),
                "{name}: {}",
                String::from_utf8_lossy(&run.stderr)
            );
        }
    }
    let python = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../bindings/python/.venv/bin/python"
    ));
    if !python.exists() {
        eprintln!("skipped: no bindings/python/.venv");
        return;
    }
    let packages = out.join("cgmes3/python");
    for (name, _) in sets {
        if name != "cgmes3" {
            std::fs::rename(
                out.join(name).join("python").join(name),
                packages.join(name),
            )
            .unwrap();
        }
    }
    for (name, _) in sets {
        let run = Command::new(python)
            .args(["-m", "mypy", "--strict", "--no-incremental", name])
            .current_dir(&packages)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success(), "{name}: {said}");
    }
    let be = data.join("conformity/3.0/casv3/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3/v3.0/MicroGrid/MicroGid-BaseCase/MicroGrid-BE-MAS");
    let script = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/codegen/use_cgmes3.py"
    ));
    let run = Command::new(python)
        .arg(script)
        .arg(&be)
        .arg(dir.path())
        .env("PYTHONPATH", &packages)
        .env("XDG_CACHE_HOME", dir.path())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&run.stderr);
    assert_eq!(String::from_utf8_lossy(&run.stdout), "ok\n", "{said}");
}

/// `javac` of `JAVA_HOME`, if it is there and of Java 25 or newer: the binding needs the foreign
/// function API. CI runners set `JAVA_HOME` to an older JDK of their own.
fn javac_25() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("JAVA_HOME")?);
    let javac = home.join(format!("bin/javac{}", std::env::consts::EXE_SUFFIX));
    let out = Command::new(&javac).arg("-version").output().ok()?;
    // "javac 25.0.1", on stdout or stderr depending on the version
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let major: u32 = said
        .split_whitespace()
        .nth(1)?
        .split(['.', '-', '+'])
        .next()?
        .parse()
        .ok()?;
    if major < 25 {
        eprintln!("skipped Java: {} is older than 25", said.trim());
        return None;
    }
    Some(javac)
}

fn collect_java(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            collect_java(&p, out);
        } else if p.extension().is_some_and(|x| x == "java") {
            out.push(p);
        }
    }
}
