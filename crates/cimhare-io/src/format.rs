// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
/// A file format.
///
/// The rest of the API does not depend on it: every format gives the same [`Dataset`], typed
/// [`Header`], warnings and errors, and a model read in one format can be written in another.
/// More formats can be added without breaking callers.
///
/// Zip is not a format but a container, and can hold files of any format.
///
/// [`Dataset`]: cimhare_store::Dataset
/// [`Header`]: crate::Header
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
#[non_exhaustive]
pub enum Format {
    /// CIM/XML, IEC 61970-552. Extension `xml`.
    #[default]
    CimXml,
    /// Turtle: one file is one instance. Extensions `ttl`, and `nt` for N-Triples, which Turtle reads.
    Turtle,
    /// TriG: each named graph is one instance, named by its model id; statements in the default
    /// graph are one more, if there are any. Extension `trig`.
    TriG,
    /// The binary format of cimhare: a whole dataset in one Arrow IPC file, for caching and moving
    /// data between programs that use cimhare, never for exchange. Extension `chb`. It opens only
    /// with the same profiles, and only in a cimhare that reads its
    /// [version](cimhare_store::BINARY_VERSION). Read it with [`read`](crate::read), alone or with
    /// files to add to it, and write it with [`write_file`](crate::write_file). Needs the feature
    /// `arrow`.
    Binary,
}

impl Format {
    /// All formats of this version.
    pub fn all() -> &'static [Format] {
        &[Format::CimXml, Format::Turtle, Format::TriG, Format::Binary]
    }
    /// Usual file extensions, without dot. The first one is used for writing.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Format::CimXml => &["xml"],
            Format::Turtle => &["ttl", "nt"],
            Format::TriG => &["trig"],
            Format::Binary => &["chb"],
        }
    }
    /// Whether a file holds a whole dataset, not one instance.
    pub fn is_whole_dataset(self) -> bool {
        self == Format::Binary
    }
    /// Finds the format from the extension of a file name and, if that does not decide, from the
    /// first bytes of the file.
    pub fn detect(name: &str, start: &[u8]) -> Option<Format> {
        let extension = name.rsplit_once('.').map(|(_, e)| e);
        let by_name = extension.and_then(|x| {
            let known = |f: &&Format| f.extensions().iter().any(|e| e.eq_ignore_ascii_case(x));
            Format::all().iter().find(known).copied()
        });
        by_name.or_else(|| {
            if start.starts_with(b"ARROW1") {
                return Some(Format::Binary);
            }
            let start = start.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(start);
            // zeros and the two others come from UTF-16
            let skip = |b: &&u8| b.is_ascii_whitespace() || matches!(b, 0 | 0xFE | 0xFF);
            let at = start.iter().position(|b| !skip(&b))?;
            let text = &start[at..];
            let starts = |w: &str| {
                text.len() >= w.len() && text[..w.len()].eq_ignore_ascii_case(w.as_bytes())
            };
            if text.starts_with(b"@")
                || text.starts_with(b"#")
                || ["prefix", "base", "graph"].iter().any(|w| starts(w))
            {
                return Some(Format::TriG);
            }
            if !text.starts_with(b"<") {
                return None;
            }
            // `<urn:…>` or `<http://…>` is an IRI, `<rdf:RDF …>` or `<?xml` an element
            let tag = &text[1..];
            let end = tag
                .iter()
                .position(|b| *b == b'>' || b.is_ascii_whitespace());
            let tag = &tag[..end.unwrap_or(tag.len())];
            let iri = tag.starts_with(b"urn:")
                || tag.windows(3).any(|w| w == b"://")
                || tag.starts_with(b"#");
            Some(if iri { Format::TriG } else { Format::CimXml })
        })
    }
}
