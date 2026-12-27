// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The command `cimhare`. `docs/cli.md` describes it.

mod codegen;
mod inspect;
mod profiles;
mod query;
mod roundtrip;
mod show;
mod validate;

use cimhare::binding;
use cimhare::io::{self, Input, Loaded, Mode, ReadOptions};
use cimhare::meta::{Diagnostic, ProfileSet, Registry};
use clap::{Args, Parser, Subcommand};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

/// Inspect and check IEC CIM models (CGMES, NC and other profiles).
#[derive(Parser)]
#[command(
    name = "cimhare",
    version,
    after_help = "Exit code: 0 success, 1 a difference or a violation was found, 2 the command could not run."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    #[command(flatten)]
    common: Common,
}

#[derive(Subcommand)]
enum Command {
    /// Show what is in a model
    Inspect(inspect::Options),
    /// Check that a model can be read and written back without loss
    Roundtrip(roundtrip::Options),
    /// Run a SPARQL query on a model
    Query(query::Options),
    /// Check a model with SHACL shapes
    Validate(validate::Options),
    /// Show the profiles imported from RDFS files
    Profiles,
    /// Generate typed classes for one profile set
    Codegen(codegen::Options),
}

/// Options of all commands.
#[derive(Args)]
struct Common {
    /// RDFS file or directory; repeat it for several profile sets, join paths of one set with +
    #[arg(
        long,
        global = true,
        value_name = "[NAME=]PATH",
        env = "CIMHARE_PROFILES",
        value_delimiter = ';'
    )]
    profiles: Vec<String>,
    /// Do not use the cache of imported profiles
    #[arg(long, global = true)]
    no_cache: bool,
    /// Stop at the first mistake in a file
    #[arg(long, global = true)]
    strict: bool,
    /// Number of threads; 0 means one per core
    #[arg(long, global = true, value_name = "N", default_value_t = 0)]
    threads: usize,
    /// Print one JSON document
    #[arg(long, global = true)]
    json: bool,
}

type Failure = Box<dyn std::error::Error>;
/// What a command found.
enum Outcome {
    Fine,
    Difference,
}

/// A profile set with what was odd in its files.
type Imported = (Arc<ProfileSet>, Vec<Diagnostic>);

impl Common {
    fn profile_sets(&self) -> Result<Vec<Imported>, Failure> {
        if self.profiles.is_empty() {
            return Err("no profiles: give their RDFS files with --profiles, or in the variable CIMHARE_PROFILES".into());
        }
        let sets = self.profiles.iter().map(|text| {
            let (name, paths) = split(text);
            Ok(binding::load_profiles(name, &paths, !self.no_cache)?)
        });
        sets.collect()
    }
    fn registry(&self) -> Result<Registry, Failure> {
        let mut registry = Registry::new();
        for (set, _) in self.profile_sets()? {
            registry.add(set)?;
        }
        Ok(registry)
    }
    fn options(&self) -> ReadOptions {
        ReadOptions {
            mode: match self.strict {
                true => Mode::Strict,
                false => Mode::Tolerant,
            },
            threads: self.threads,
            ..ReadOptions::default()
        }
    }
    fn read(&self, inputs: &[PathBuf]) -> Result<Loaded, Failure> {
        let inputs: Vec<_> = inputs.iter().map(Input::path).collect();
        Ok(io::read(&self.registry()?, &inputs, &self.options())?)
    }
}

/// Name and paths of `NAME=PATH+PATH`. An existing path is taken as it is.
fn split(text: &str) -> (Option<&str>, Vec<PathBuf>) {
    let (name, paths) = match text.split_once('=') {
        Some((name, paths)) if !Path::new(text).exists() && !name.contains(['/', '\\']) => {
            (Some(name), paths)
        }
        _ => (None, text),
    };
    let paths = match Path::new(paths).exists() {
        true => vec![paths.into()],
        false => paths.split('+').map(PathBuf::from).collect(),
    };
    (name, paths)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let result = match &cli.command {
        Command::Inspect(o) => inspect::run(o, &cli.common, &mut out),
        Command::Roundtrip(o) => roundtrip::run(o, &cli.common, &mut out),
        Command::Query(o) => query::run(o, &cli.common, &mut out),
        Command::Validate(o) => validate::run(o, &cli.common, &mut out),
        Command::Profiles => profiles::run(&cli.common, &mut out),
        Command::Codegen(o) => codegen::run(o, &cli.common, &mut out),
    };
    let result = result.and_then(|r| out.flush().map(|()| r).map_err(Failure::from));
    match result {
        Ok(Outcome::Fine) => ExitCode::SUCCESS,
        Ok(Outcome::Difference) => ExitCode::from(1),
        Err(e) => {
            // for example `| head`: the reader has seen enough
            let closed = |e: &std::io::Error| e.kind() == std::io::ErrorKind::BrokenPipe;
            if e.downcast_ref::<std::io::Error>().is_some_and(closed) {
                return ExitCode::SUCCESS;
            }
            eprintln!("cimhare: {}", show::error(&*e));
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
        let paths = |p: &[&str]| p.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(split("a/b"), (None, paths(&["a/b"])));
        assert_eq!(split("x=a/b+c"), (Some("x"), paths(&["a/b", "c"])));
        assert_eq!(split("a/x=b"), (None, paths(&["a/x=b"])));
    }
}
