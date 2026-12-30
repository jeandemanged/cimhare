// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Names of the graphs of files.

use cimhare_store::{Dataset, Instance, InstanceId};
use hashbrown::HashMap;
use std::fmt::Write;

/// What the named graphs of a query are.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Graphs {
    /// One for each model, with the IRI of the model. Files with the same model id are one graph. A file without an id
    /// has the name that [`Graphs::Files`] gives.
    #[default]
    Models,
    /// One for each file, with the name of the file as an IRI, such as `file:EQ.xml` or `file:/data/grid.zip/EQ.xml`.
    /// Of files with the same name, the later ones have a number: `file:EQ.xml#2`.
    Files,
}

/// The name of the graph that a file is in: the IRI that `GRAPH ?g { … }` gives.
///
/// # Panics
/// If the id comes from another dataset and is out of range.
pub fn graph_name(ds: &Dataset, instance: InstanceId, graphs: Graphs) -> String {
    let i = ds.instance(instance);
    if graphs == Graphs::Models
        && let Some(id) = model(i)
    {
        // the first file with this model gives the spelling
        let mut same = ds.instances().filter_map(model);
        let first = same.find(|m| crate::view::key(m) == crate::view::key(id));
        return first.unwrap_or(id).to_owned();
    }
    names(ds).swap_remove(instance.index())
}
pub(crate) fn model(i: Instance<'_>) -> Option<&str> {
    i.info().model.as_deref().filter(|m| !m.is_empty())
}

/// Those of all files by their id, also of removed ones: the names of the others stay the same.
pub(crate) fn names(ds: &Dataset) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let all = (0..ds.next_instance().index() as u32).map(InstanceId::from_index);
    all.map(|i| {
        let mut name = file_iri(&ds.instance(i).info().name);
        let n = seen.entry(name.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            name += &format!("#{n}");
        }
        name
    })
    .collect()
}
fn file_iri(name: &str) -> String {
    let name = name.replace('\\', "/");
    let mut out = "file:".to_owned();
    // C:/grid/EQ.xml
    if matches!(name.as_bytes(), [d, b':', b'/', ..] if d.is_ascii_alphabetic()) {
        out.push('/');
    }
    for c in name.chars() {
        if c.is_ascii_alphanumeric()
            || "/-._~!$&'()*+,;=:@".contains(c)
            || !c.is_ascii() && !c.is_control() && !c.is_whitespace()
        {
            out.push(c);
        } else {
            let mut bytes = [0; 4];
            for b in c.encode_utf8(&mut bytes).bytes() {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::file_iri;

    #[test]
    fn iris() {
        for (name, iri) in [
            ("EQ.xml", "file:EQ.xml"),
            (
                "/data/a b/grid.zip/EQ.xml",
                "file:/data/a%20b/grid.zip/EQ.xml",
            ),
            (r"C:\data\EQ.xml", "file:/C:/data/EQ.xml"),
            ("contexts:net_EQ.xml", "file:contexts:net_EQ.xml"),
            ("a#1%?<x>.xml", "file:a%231%25%3F%3Cx%3E.xml"),
            ("Réseau.xml", "file:Réseau.xml"),
            ("//x/EQ.xml", "file://x/EQ.xml"),
            ("", "file:"),
        ] {
            assert_eq!(file_iri(name), iri);
            assert!(oxrdf::NamedNode::new(iri).is_ok(), "{iri}");
        }
    }
}
