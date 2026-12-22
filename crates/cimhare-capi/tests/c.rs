// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Compiles `test.c` against the header and the library, and runs it. Compiles the example too. Skipped without a C compiler.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Builds the library, as `cargo test` does not, and returns its directory.
fn library() -> PathBuf {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).parent().unwrap();
    let built = Command::new(env!("CARGO"))
        .args([
            "build",
            "--quiet",
            "--package",
            "cimhare-capi",
            "--target-dir",
        ])
        .arg(target)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .status()
        .unwrap();
    assert!(built.success());
    target.join("debug")
}

#[test]
fn every_function_from_c() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let data = here.join("../../tests/data");
    let temp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("capi");
    if temp.exists() {
        std::fs::remove_dir_all(&temp).unwrap();
    }
    std::fs::create_dir_all(&temp).unwrap();
    let library = library();
    // the example of the user guide must compile as well
    for source in ["tests/test.c", "examples/tour.c"] {
        let name = Path::new(source).file_stem().unwrap();
        let program = temp.join(name);
        let mut cc = Command::new("cc");
        cc.args([
            "-std=c11",
            "-D_GNU_SOURCE",
            "-g",
            "-Wall",
            "-Wextra",
            "-Werror",
        ])
        .arg("-I")
        .arg(here.join("include"))
        .arg(here.join(source))
        .arg("-o")
        .arg(&program)
        .arg("-L")
        .arg(&library)
        .args(["-lcimhare_c", "-lm", "-lpthread"])
        .arg(format!("-Wl,-rpath,{}", library.display()));
        // finds wrong memory accesses, and what is never freed
        if std::env::var_os("CIMHARE_SANITIZE").is_some() {
            cc.arg("-fsanitize=address,undefined");
        }
        let Ok(built) = cc.status() else {
            eprintln!("SKIPPED: no C compiler");
            return;
        };
        assert!(built.success(), "{source} does not compile");
    }
    let program = temp.join("test");
    let run = Command::new(&program)
        .arg(data.join("rdfs"))
        .arg(data.join("cimxml/forms.xml"))
        .arg(temp.join("out"))
        // cargo puts its own target directory first on these, which would beat the rpath
        .env("LD_LIBRARY_PATH", &library)
        .env("DYLD_LIBRARY_PATH", &library)
        .env("XDG_CACHE_HOME", temp.join("cache"))
        .env("HOME", &temp)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{text}");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "ok\n");
}

/// The header is part of the repository, so that users need no Rust tools.
#[test]
fn header_has_every_function() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(here.join("src/lib.rs")).unwrap();
    let header = std::fs::read_to_string(here.join("include/cimhare.h")).unwrap();
    let names = source.split("extern \"C\" fn ").skip(1);
    let names: Vec<_> = names.map(|s| s.split('(').next().unwrap()).collect();
    assert!(names.len() > 30);
    for n in names {
        assert!(
            header.contains(&format!("{n}(")),
            "{n} is missing: run cbindgen"
        );
    }
}
