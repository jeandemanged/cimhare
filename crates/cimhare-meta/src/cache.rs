// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Imported profile sets on disk, so that short programs do not pay for the import each time.
//!
//! An entry is found by a hash of everything that the result depends on: the files with their names,
//! and the importer itself. So entries never become outdated, and are never updated. Anything wrong
//! with an entry counts as a miss. The encoding is private: no other code reads it.

use crate::model::{
    AttrData, ClassData, Element, EndData, EnumData, LiteralData, ProfileSet, UnitData,
};
use crate::profile::{ClassUsage, ProfileData, ResourceData};
use crate::{
    AttrId, ClassId, Datatype, Diagnostic, DiagnosticKind, EndId, EnumId, LiteralId, Multiplicity,
    Primitive, ProfileId, PropertyId, ResourceId, SourceLocation,
};
use std::collections::BTreeMap;
use std::io::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use xxhash_rust::xxh3::{Xxh3, xxh3_128};

/// Entries of one importer do not fit another, also between two development versions.
const IMPORTER: [&[u8]; 8] = [
    env!("CARGO_PKG_VERSION").as_bytes(),
    include_bytes!("build.rs"),
    include_bytes!("rdfs.rs"),
    include_bytes!("model.rs"),
    include_bytes!("html.rs"),
    include_bytes!("cache.rs"),
    include_bytes!("profile.rs"),
    include_bytes!("registry.rs"),
];

type Imported = (ProfileSet, Vec<Diagnostic>);

/// Path of the entry for these files.
pub(crate) fn entry(dir: &Path, files: &[(String, Vec<u8>)]) -> PathBuf {
    let mut h = Xxh3::new();
    let mut add = |part: &[u8]| {
        h.update(&(part.len() as u64).to_le_bytes());
        h.update(part);
    };
    IMPORTER.iter().for_each(|p| add(p));
    for (name, data) in files {
        add(name.as_bytes());
        add(data);
    }
    dir.join(format!("profiles-{:032x}.bin", h.digest128()))
}

pub(crate) fn read(path: &Path) -> Option<Imported> {
    let bytes = std::fs::read(path).ok()?;
    let (body, sum) = bytes.split_last_chunk::<16>()?;
    if xxh3_128(body).to_le_bytes() != *sum {
        return None;
    }
    let mut rest = body;
    let mut imported = Imported::decode(&mut rest)?;
    imported.0.index();
    rest.is_empty().then_some(imported)
}

/// Best effort: without the entry, the next program imports again.
pub(crate) fn write(path: &Path, imported: &Imported) {
    let mut bytes = vec![];
    imported.encode(&mut bytes);
    bytes.extend(xxh3_128(&bytes).to_le_bytes());
    // another process may write the same entry: each writes its own file and renames it
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::File::create_new(&temporary))
        .and_then(|mut f| f.write_all(&bytes))
        .and_then(|()| std::fs::rename(&temporary, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
}

trait Codec: Sized {
    fn encode(&self, out: &mut Vec<u8>);
    fn decode(from: &mut &[u8]) -> Option<Self>;
}

impl Codec for u32 {
    fn encode(&self, out: &mut Vec<u8>) {
        out.extend(self.to_le_bytes());
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        let (head, rest) = from.split_first_chunk()?;
        *from = rest;
        Some(Self::from_le_bytes(*head))
    }
}
impl Codec for u64 {
    fn encode(&self, out: &mut Vec<u8>) {
        out.extend(self.to_le_bytes());
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        let (head, rest) = from.split_first_chunk()?;
        *from = rest;
        Some(Self::from_le_bytes(*head))
    }
}
impl Codec for usize {
    fn encode(&self, out: &mut Vec<u8>) {
        (*self as u64).encode(out);
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        u64::decode(from)?.try_into().ok()
    }
}
impl Codec for bool {
    fn encode(&self, out: &mut Vec<u8>) {
        out.push(u8::from(*self));
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        let (head, rest) = from.split_first()?;
        *from = rest;
        Some(*head != 0)
    }
}
impl Codec for String {
    fn encode(&self, out: &mut Vec<u8>) {
        self.len().encode(out);
        out.extend(self.as_bytes());
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        let len = usize::decode(from)?;
        let (head, rest) = from.split_at_checked(len)?;
        *from = rest;
        Some(std::str::from_utf8(head).ok()?.to_owned())
    }
}
impl<T: Codec> Codec for Option<T> {
    fn encode(&self, out: &mut Vec<u8>) {
        self.is_some().encode(out);
        if let Some(v) = self {
            v.encode(out);
        }
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        Some(if bool::decode(from)? {
            Some(T::decode(from)?)
        } else {
            None
        })
    }
}
impl<T: Codec> Codec for Vec<T> {
    fn encode(&self, out: &mut Vec<u8>) {
        self.len().encode(out);
        self.iter().for_each(|v| v.encode(out));
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        (0..usize::decode(from)?).map(|_| T::decode(from)).collect()
    }
}
impl<K: Codec + Ord, V: Codec> Codec for BTreeMap<K, V> {
    fn encode(&self, out: &mut Vec<u8>) {
        self.len().encode(out);
        for (k, v) in self {
            k.encode(out);
            v.encode(out);
        }
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        (0..usize::decode(from)?)
            .map(|_| <(K, V)>::decode(from))
            .collect()
    }
}
impl<A: Codec, B: Codec> Codec for (A, B) {
    fn encode(&self, out: &mut Vec<u8>) {
        self.0.encode(out);
        self.1.encode(out);
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        Some((A::decode(from)?, B::decode(from)?))
    }
}
impl Codec for Range<usize> {
    fn encode(&self, out: &mut Vec<u8>) {
        self.start.encode(out);
        self.end.encode(out);
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        Some(usize::decode(from)?..usize::decode(from)?)
    }
}

macro_rules! ids {
    ($($id:ident)*) => {$(
        impl Codec for $id {
            fn encode(&self, out: &mut Vec<u8>) { self.0.encode(out); }
            fn decode(from: &mut &[u8]) -> Option<Self> { Some($id(u32::decode(from)?)) }
        }
    )*};
}
ids!(ClassId AttrId EndId EnumId LiteralId ProfileId ResourceId);

/// Decoding names every field, so a new one that is missing here does not compile.
macro_rules! structs {
    ($($t:ident { $($f:ident)* })*) => {$(
        impl Codec for $t {
            fn encode(&self, out: &mut Vec<u8>) { $(self.$f.encode(out);)* }
            fn decode(from: &mut &[u8]) -> Option<Self> { Some($t { $($f: Codec::decode(from)?),* }) }
        }
    )*};
}
structs! {
    SourceLocation { source line }
    Diagnostic { kind iri message location }
    Multiplicity { min max }
    Element { iri documentation source stereotypes }
    ClassData { element compound supers subs ancestors is_a attrs ends }
    UnitData { symbol multiplier }
    AttrData { element domain datatype unit fixed default }
    EndData { element from to exchanged aggregate }
    EnumData { element literals }
    LiteralData { element enumeration }
    ProfileData {
        keyword title version uris classes multiplicity dependencies identifier description
        prior_version fields resources vocabularies
    }
    ResourceData { iri role artifacts format conforms_to label description }
}

/// Encoding matches every variant, so a new one that is missing here does not compile.
macro_rules! enums {
    ($($t:ident { $($v:ident $(($x:ident))? = $n:literal)* })*) => {$(
        impl Codec for $t {
            fn encode(&self, out: &mut Vec<u8>) {
                match self { $($t::$v $(($x))? => { out.push($n); $($x.encode(out);)? })* }
            }
            fn decode(from: &mut &[u8]) -> Option<Self> {
                let (tag, rest) = from.split_first()?;
                *from = rest;
                match tag { $($n => Some($t::$v $(({ let $x = Codec::decode(from)?; $x }))?),)* _ => None }
            }
        }
    )*};
}
enums! {
    ClassUsage { Concrete = 0 Extended = 1 Abstract = 2 }
    PropertyId { Attribute(x) = 0 End(x) = 1 }
    Datatype { Primitive(x) = 0 Enumeration(x) = 1 Compound(x) = 2 }
    Primitive {
        String = 0 LangString = 1 Float = 2 Decimal = 3 Integer = 4 Boolean = 5 DateTime = 6 Date = 7
        Time = 8 Duration = 9 MonthDay = 10 Iri = 11 Other = 12
    }
    DiagnosticKind {
        UndefinedClass = 0 MissingDomain = 1 MissingInverse = 2 AmbiguousExchangedEnd = 3
        ConflictingDetail = 4 UnknownPrimitive = 5
    }
}

impl ProfileSet {
    /// Hash of what decides how data is stored: IRIs, class hierarchy, datatypes, associations,
    /// enumerations and profiles, in id order. Two profile sets with the same fingerprint give the
    /// same ids. Names, documentation and file paths do not count.
    pub fn fingerprint(&self) -> u128 {
        let mut out = vec![];
        let o = &mut out;
        for c in &self.classes {
            c.element.iri.encode(o);
            c.compound.encode(o);
            c.supers.encode(o);
        }
        for a in &self.attrs {
            a.element.iri.encode(o);
            a.domain.encode(o);
            a.datatype.encode(o);
        }
        for e in &self.ends {
            e.element.iri.encode(o);
            e.from.encode(o);
            e.to.encode(o);
            e.exchanged.encode(o);
            e.aggregate.encode(o);
        }
        for e in &self.enums {
            e.element.iri.encode(o);
            e.literals.encode(o);
        }
        for l in &self.literals {
            l.element.iri.encode(o);
            l.enumeration.encode(o);
        }
        for p in &self.profiles {
            p.uris.encode(o);
            p.classes.encode(o);
            p.multiplicity.encode(o);
            p.dependencies.encode(o);
        }
        xxh3_128(&out)
    }
}

impl Codec for ProfileSet {
    fn encode(&self, out: &mut Vec<u8>) {
        self.name.encode(out);
        self.classes.encode(out);
        self.attrs.encode(out);
        self.ends.encode(out);
        self.enums.encode(out);
        self.literals.encode(out);
        self.profiles.encode(out);
        self.resources.encode(out);
        self.namespaces.encode(out);
        self.main_namespace.encode(out);
    }
    fn decode(from: &mut &[u8]) -> Option<Self> {
        Some(ProfileSet {
            name: Codec::decode(from)?,
            classes: Codec::decode(from)?,
            attrs: Codec::decode(from)?,
            ends: Codec::decode(from)?,
            enums: Codec::decode(from)?,
            literals: Codec::decode(from)?,
            profiles: Codec::decode(from)?,
            resources: Codec::decode(from)?,
            namespaces: Codec::decode(from)?,
            main_namespace: Codec::decode(from)?,
            // built by `index`
            class_index: Default::default(),
            property_index: Default::default(),
            literal_index: Default::default(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{build::build, rdfs};

    /// A failed read only makes a load slow, so no other test would notice.
    #[test]
    fn decoding_gives_back_what_was_encoded() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/rdfs");
        let files: Vec<_> = ["new-eq.rdf", "old-ssh.rdf"]
            .iter()
            .map(|n| rdfs::read(n, &std::fs::read(format!("{dir}/{n}")).unwrap()).unwrap())
            .collect();
        let imported = build("set", &files).unwrap();
        let mut bytes = vec![];
        imported.encode(&mut bytes);
        let mut rest = &bytes[..];
        let back = Imported::decode(&mut rest).unwrap();
        assert!(rest.is_empty());
        let mut again = vec![];
        back.encode(&mut again);
        assert_eq!(again, bytes);
        for cut in 0..bytes.len() {
            assert!(Imported::decode(&mut &bytes[..cut]).is_none());
        }
    }
}
