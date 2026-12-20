// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Loads a directory of RDFS files and prints it as JSON, with diagnostics on stderr.
//! Usage: `cargo run --example dump -- <dir>`
use cimhare_meta::{Registry, Source};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dirs: Vec<Source> = std::env::args().skip(1).map(Source::dir).collect();
    if dirs.is_empty() {
        return Err("usage: dump <dir>...".into());
    }
    let t = std::time::Instant::now();
    let mut registry = Registry::new();
    let (set, diagnostics) = registry.load("set", &dirs)?;
    eprintln!("loaded in {:?}", t.elapsed());
    for d in &diagnostics {
        eprintln!("{:?} {d}", d.kind);
    }
    set.write_json(&mut std::io::stdout().lock())?;
    Ok(())
}
