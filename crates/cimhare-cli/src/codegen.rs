// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! `cimhare codegen`

use crate::{Common, Failure, Outcome, split};
use cimhare::io::Input;
use cimhare::shacl::Shapes;
use cimhare_codegen::{Lang, Model, java, python};
use clap::Args;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub(crate) struct Options {
    /// Package name, such as cgmes3
    #[arg(long)]
    name: String,
    /// Languages, separated by commas: python, java
    #[arg(long, value_delimiter = ',', default_value = "python")]
    lang: Vec<String>,
    /// Output directory; the package goes in a directory with its name
    #[arg(long, value_name = "DIR")]
    out: PathBuf,
    /// Leave out the text of the RDFS files, for packages to share
    #[arg(long)]
    no_docs: bool,
    /// Leave out the profiles; then reading needs them given
    #[arg(long)]
    no_profiles: bool,
    /// SHACL shapes to put into the package, for `validate` without an argument; join several with +
    #[arg(long, value_name = "PATH")]
    shapes: Option<String>,
    /// Root package of the Java code, such as com.example.grid.cgmes3
    #[arg(long, value_name = "PACKAGE")]
    java_package: Option<String>,
}

pub(crate) fn run(o: &Options, common: &Common, out: &mut dyn Write) -> Result<Outcome, Failure> {
    let sets = common.profile_sets()?;
    let [(set, _)] = &sets[..] else {
        return Err("codegen takes one profile set: give one --profiles".into());
    };
    let sources: Vec<PathBuf> = common.profiles.iter().flat_map(|t| split(t).1).collect();
    // the code names its profiles by file name and its set by package name: no path of this machine
    let files = profile_files(&sources)?;
    let file_names: Vec<String> = files
        .iter()
        .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    let shapes = match &o.shapes {
        Some(s) => Some(pack_shapes(&split(s).1)?),
        None => None,
    };
    for lang in &o.lang {
        match lang.as_str() {
            "python" => {
                let model = Model::new(set, Lang::Python, !o.no_docs)?;
                let mut options = python::Options::new(&o.name, &o.name);
                options.version = env!("CARGO_PKG_VERSION").into();
                options.sources = file_names.clone();
                options.shapes = shapes.is_some();
                let dir = o.out.join("python");
                for (path, text) in python::generate(&model, &options) {
                    let p = dir.join(path);
                    if let Some(parent) = p.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&p, text)?;
                }
                if !o.no_profiles {
                    copy_profiles(&files, &dir.join(&o.name).join("profiles"))?;
                }
                if let Some(zip) = &shapes {
                    std::fs::write(dir.join(&o.name).join("shapes.zip"), zip)?;
                }
                writeln!(
                    out,
                    "python: {} classes, {} enumerations in {}",
                    model.classes.len(),
                    model.enums.len(),
                    dir.join(&o.name).display()
                )?;
            }
            "java" => {
                let Some(package) = &o.java_package else {
                    return Err("java needs --java-package, such as com.example.grid.cgmes3".into());
                };
                let model = Model::new(set, Lang::Java, !o.no_docs)?;
                let dir = o.out.join("java");
                let copied = match o.no_profiles {
                    true => vec![],
                    false => copy_profiles(&files, &dir.join(java::profiles_dir(package)))?,
                };
                let mut options = java::Options::new(package, &o.name, &o.name);
                options.version = env!("CARGO_PKG_VERSION").into();
                options.profile_files = copied;
                options.shapes = shapes.is_some();
                if let Some(zip) = &shapes {
                    let to = dir.join(java::shapes_file(package));
                    if let Some(parent) = to.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(to, zip)?;
                }
                for (path, text) in java::generate(&model, &options)? {
                    let p = dir.join(path);
                    if let Some(parent) = p.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(&p, text)?;
                }
                writeln!(
                    out,
                    "java: {} classes, {} enumerations in {}",
                    model.classes.len(),
                    model.enums.len(),
                    dir.display()
                )?;
            }
            other => return Err(format!("{other}: not generated yet; python and java are").into()),
        }
    }
    Ok(Outcome::Fine)
}

/// A zip with the Turtle files, always the same for the same files. Checks that they can be read.
fn pack_shapes(sources: &[PathBuf]) -> Result<Vec<u8>, Failure> {
    let inputs: Vec<_> = sources.iter().cloned().map(Input::Path).collect();
    Shapes::load(&inputs)?;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    let mut names = std::collections::HashSet::new();
    for (path, data) in cimhare::io::turtle_files(&inputs)? {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path);
        if !names.insert(name.to_owned()) {
            return Err(format!("two shape files are named {name}").into());
        }
        zip.start_file(name, options)?;
        zip.write_all(&data)?;
    }
    Ok(zip.finish()?.into_inner())
}
/// Copies the RDFS files, flattened, so that the package can read alone.
fn copy_profiles(files: &[PathBuf], to: &Path) -> Result<Vec<String>, Failure> {
    std::fs::create_dir_all(to)?;
    let mut names = vec![];
    for (i, f) in files.iter().enumerate() {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = format!("{i:03}-{name}");
        std::fs::copy(f, to.join(&name))?;
        names.push(name);
    }
    Ok(names)
}
/// The files that the profile set was made from, without those that only have constraints.
fn profile_files(sources: &[PathBuf]) -> Result<Vec<PathBuf>, Failure> {
    let mut all = vec![];
    for s in sources {
        collect(s, &mut all)?;
    }
    let mut files = vec![];
    for f in all {
        if !cimhare::meta::is_constraints(&std::fs::read(&f)?) {
            files.push(f);
        }
    }
    Ok(files)
}
fn collect(p: &Path, files: &mut Vec<PathBuf>) -> Result<(), Failure> {
    if p.is_dir() {
        let mut entries: Vec<_> = std::fs::read_dir(p)?
            .map(|e| e.map(|e| e.path()))
            .collect::<Result<_, _>>()?;
        entries.sort();
        for e in entries {
            collect(&e, files)?;
        }
    } else if p.extension().is_some_and(|x| {
        ["rdf", "rdfs", "xml", "ttl"]
            .iter()
            .any(|k| x.eq_ignore_ascii_case(k))
    }) {
        files.push(p.to_owned());
    }
    Ok(())
}
