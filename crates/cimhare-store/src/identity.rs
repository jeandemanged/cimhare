// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Interned strings and object identity.

use crate::ObjectId;
use hashbrown::{DefaultHashBuilder, HashTable};
use std::hash::BuildHasher;

/// Distinct strings in one buffer. Index 0 is always the empty string.
pub(crate) struct Interner {
    text: String,
    /// String `i` is `text[offsets[i]..offsets[i + 1]]`.
    offsets: Vec<u32>,
    table: HashTable<u32>,
    hasher: DefaultHashBuilder,
}

impl Default for Interner {
    fn default() -> Self {
        let mut i = Interner {
            text: String::new(),
            offsets: vec![0],
            table: HashTable::new(),
            hasher: DefaultHashBuilder::default(),
        };
        i.add("");
        i
    }
}

fn slice<'a>(text: &'a str, offsets: &[u32], i: u32) -> &'a str {
    &text[offsets[i as usize] as usize..offsets[i as usize + 1] as usize]
}

/// Ids are `u32`. Running out needs a model of several GiB, and going on would corrupt it.
fn narrow(n: usize) -> u32 {
    match u32::try_from(n) {
        Ok(n) if n < u32::MAX => n,
        _ => panic!("dataset too large: more than 4 GiB of distinct text, or 2^32 objects"),
    }
}

impl Interner {
    pub fn get(&self, i: u32) -> &str {
        slice(&self.text, &self.offsets, i)
    }
    pub fn len(&self) -> u32 {
        narrow(self.offsets.len() - 1)
    }
    pub fn find(&self, s: &str) -> Option<u32> {
        self.table
            .find(self.hasher.hash_one(s), |&i| self.get(i) == s)
            .copied()
    }
    pub fn add(&mut self, s: &str) -> u32 {
        if let Some(i) = self.find(s) {
            return i;
        }
        let i = self.len();
        self.text.push_str(s);
        self.offsets.push(narrow(self.text.len()));
        let (text, offsets, hasher) = (&self.text, &self.offsets, &self.hasher);
        self.table.insert_unique(hasher.hash_one(s), i, |&j| {
            hasher.hash_one(slice(text, offsets, j))
        });
        i
    }
    pub fn raw(&self) -> (&[u32], &[u8]) {
        (&self.offsets, self.text.as_bytes())
    }
    pub fn shrink(&mut self) {
        self.text.shrink_to_fit();
        self.offsets.shrink_to_fit();
    }
}

#[derive(Clone, Copy)]
enum Key {
    /// Little-endian bytes: a `u128` would be aligned to 16 bytes.
    Uuid([u8; 16]),
    /// Index in `names`.
    Name(u32),
}

/// Object identifiers. UUIDs take 20 bytes each, anything else is kept as text.
#[derive(Default)]
pub(crate) struct Identity {
    keys: Vec<Key>,
    uuids: HashTable<u32>,
    hasher: DefaultHashBuilder,
    names: Interner,
    /// Object of each name.
    name_ids: Vec<ObjectId>,
}

enum Norm<'a> {
    Uuid([u8; 16]),
    Name(&'a str),
    /// `urn:uuid:x` where `x` is not a lowercase UUID, or only `x` for one with capitals: the same object as `_x`.
    Prefixed(String),
}

fn normalize(s: &str) -> Norm<'_> {
    if let Some(r) = s.strip_prefix("urn:uuid:") {
        // some files write `urn:uuid:_x`
        let bare = r.strip_prefix('_').unwrap_or(r);
        return match parse_uuid(bare) {
            Some(u) => Norm::Uuid(u),
            None if bare.len() < r.len() => Norm::Name(r),
            None => Norm::Prefixed(format!("_{r}")),
        };
    }
    let local = match s.split_once('#') {
        Some(("", l)) if l.starts_with('_') || !l.contains(['#', ':']) => l,
        // a full IRI; the conditions make sure that a normalized name stays as it is
        Some((base, l)) if l.starts_with('_') && base.contains(':') && !base.starts_with('_') => l,
        _ => s,
    };
    match parse_uuid(local.strip_prefix('_').unwrap_or(local)) {
        Some(u) => Norm::Uuid(u),
        None if is_uuid(local) => Norm::Prefixed(format!("_{local}")),
        None => Norm::Name(local),
    }
}

/// Whether this is a UUID in letters of any case. Those with capitals are kept as the name `_x`, as case counts in an
/// IRI and has to be written back.
fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Value of a lowercase hexadecimal digit, 16 for anything else.
const HEX: [u8; 256] = {
    let mut t = [16; 256];
    let mut i = 0;
    while i < 16 {
        t[b"0123456789abcdef"[i] as usize] = i as u8;
        i += 1;
    }
    t
};

/// Strict lowercase 8-4-4-4-12, so that formatting gives the same text back.
fn parse_uuid(s: &str) -> Option<[u8; 16]> {
    /// Where each byte starts in the text.
    const AT: [usize; 16] = [0, 2, 4, 6, 9, 11, 14, 16, 19, 21, 24, 26, 28, 30, 32, 34];
    let b: &[u8; 36] = s.as_bytes().try_into().ok()?;
    if b[8] != b'-' || b[13] != b'-' || b[18] != b'-' || b[23] != b'-' {
        return None;
    }
    let mut out = [0; 16];
    let mut bad = 0;
    for (o, i) in out.iter_mut().rev().zip(AT) {
        let (high, low) = (HEX[b[i] as usize], HEX[b[i + 1] as usize]);
        bad |= high | low;
        *o = high << 4 | low & 15;
    }
    (bad < 16).then_some(out)
}

impl Identity {
    pub fn len(&self) -> usize {
        self.keys.len()
    }
    pub fn intern(&mut self, iri: &str) -> ObjectId {
        match normalize(iri) {
            Norm::Uuid(u) => self.add_uuid(u),
            Norm::Name(n) => self.add_name(n),
            Norm::Prefixed(n) => self.add_name(&n),
        }
    }
    pub fn intern_from(&mut self, other: &Identity, o: ObjectId) -> ObjectId {
        match other.keys[o.index()] {
            Key::Uuid(u) => self.add_uuid(u),
            Key::Name(n) => self.add_name(other.names.get(n)),
        }
    }
    pub fn find(&self, iri: &str) -> Option<ObjectId> {
        let name = |n: &str| {
            let i = self.names.find(n)?;
            self.name_ids
                .get(i as usize)
                .copied()
                .filter(|o| *o != ObjectId::NONE)
        };
        match normalize(iri) {
            Norm::Uuid(u) => self
                .uuids
                .find(self.hasher.hash_one(u), |&i| is(&self.keys, i, u))
                .map(|i| ObjectId(*i)),
            Norm::Name(n) => name(n),
            Norm::Prefixed(n) => name(&n),
        }
    }
    pub fn iri(&self, o: ObjectId) -> String {
        match self.keys[o.index()] {
            Key::Uuid(u) => {
                let v = u128::from_le_bytes(u);
                format!(
                    "urn:uuid:{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
                    v >> 96,
                    (v >> 80) & 0xffff,
                    (v >> 64) & 0xffff,
                    (v >> 48) & 0xffff,
                    v & 0xffff_ffff_ffff
                )
            }
            Key::Name(n) => {
                let name = self.names.get(n);
                match name.strip_prefix('_').filter(|u| is_uuid(u)) {
                    Some(uuid) => format!("urn:uuid:{uuid}"),
                    None => name.to_owned(),
                }
            }
        }
    }
    /// The key of an object: its UUID, or its name.
    #[cfg_attr(not(feature = "arrow"), allow(dead_code))]
    pub fn key(&self, o: ObjectId) -> Result<[u8; 16], &str> {
        match self.keys[o.index()] {
            Key::Uuid(u) => Ok(u),
            Key::Name(n) => Err(self.names.get(n)),
        }
    }
    /// Adds an object by the key [`key`](Self::key) gives, or finds it.
    #[cfg_attr(not(feature = "arrow"), allow(dead_code))]
    pub fn add_key(&mut self, key: Result<[u8; 16], &str>) -> ObjectId {
        match key {
            Ok(u) => self.add_uuid(u),
            Err(n) => self.add_name(n),
        }
    }
    fn add_uuid(&mut self, u: [u8; 16]) -> ObjectId {
        let hash = self.hasher.hash_one(u);
        if let Some(i) = self.uuids.find(hash, |&i| is(&self.keys, i, u)) {
            return ObjectId(*i);
        }
        let n = narrow(self.keys.len());
        self.keys.push(Key::Uuid(u));
        let (keys, hasher) = (&self.keys, &self.hasher);
        self.uuids
            .insert_unique(hash, n, |&i| match keys[i as usize] {
                Key::Uuid(u) => hasher.hash_one(u),
                Key::Name(_) => 0, // never in this table
            });
        ObjectId(n)
    }
    fn add_name(&mut self, s: &str) -> ObjectId {
        let i = self.names.add(s) as usize;
        if self.name_ids.len() <= i {
            self.name_ids.resize(i + 1, ObjectId::NONE);
        }
        if self.name_ids[i] == ObjectId::NONE {
            self.name_ids[i] = ObjectId(narrow(self.keys.len()));
            self.keys.push(Key::Name(narrow(i)));
        }
        self.name_ids[i]
    }
    pub fn shrink(&mut self) {
        self.keys.shrink_to_fit();
        self.names.shrink();
    }
}

fn is(keys: &[Key], i: u32, u: [u8; 16]) -> bool {
    matches!(keys[i as usize], Key::Uuid(k) if k == u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_of_one_object() {
        let mut ids = Identity::default();
        let u = "17086487-56ba-4979-b8de-064025a6b4da";
        let a = ids.intern(&format!("_{u}"));
        for s in [
            format!("#_{u}"),
            format!("urn:uuid:{u}"),
            format!("http://b#_{u}"),
            u.to_owned(),
        ] {
            assert_eq!(ids.intern(&s), a, "{s}");
            assert_eq!(ids.find(&s), Some(a), "{s}");
        }
        assert_eq!(ids.iri(a), format!("urn:uuid:{u}"));
        let n = ids.intern("#_node 1");
        assert_eq!(
            (
                ids.intern("urn:uuid:node 1"),
                ids.intern("http://b#_node 1")
            ),
            (n, n)
        );
        assert_eq!(ids.iri(n), "_node 1");
        // the IRI of an object finds it again, however odd
        for s in [
            "urn:uuid:a#_",
            "#http://b#_x",
            "##x",
            "#urn:uuid:y",
            "http://b#_x:y#_z",
            "#_",
            "#",
            "a#_b",
            "urn:uuid:",
            "urn:uuid:_",
        ] {
            let mut ids = Identity::default();
            let o = ids.intern(s);
            assert_eq!(ids.find(&ids.iri(o)), Some(o), "{s}");
            assert_eq!(ids.find(s), Some(o), "{s}");
        }
        // nothing is cut off
        let odd = ids.intern("#_a#_b");
        assert_eq!(ids.iri(odd), "_a#_b");
        // a missing underscore is a different name, and an absolute IRI is not shortened
        assert_ne!(ids.intern("#node 1"), n);
        let abs = ids.intern("http://iec.ch/x#Thing");
        assert_eq!(ids.iri(abs), "http://iec.ch/x#Thing");
        // capitals: another object, as case counts in an IRI, and kept as written
        for x in [u.to_uppercase(), u.replace("b8de", "B8de")] {
            let mut ids = Identity::default();
            let upper = ids.intern(&format!("_{x}"));
            assert_ne!(ids.intern(u), upper);
            assert_eq!(ids.iri(upper), format!("urn:uuid:{x}"));
            for s in [
                format!("#_{x}"),
                format!("urn:uuid:{x}"),
                format!("urn:uuid:_{x}"),
                format!("http://b#_{x}"),
                format!("#{x}"),
                x.clone(),
            ] {
                assert_eq!(ids.intern(&s), upper, "{s}");
                assert_eq!(ids.find(&s), Some(upper), "{s}");
            }
        }
        let almost = ids.intern(&format!("_{}", u.replace('a', "G")));
        assert_eq!(ids.iri(almost), format!("_{}", u.replace('a', "G")));
        assert_eq!(ids.find(""), None);
        let empty = ids.intern("");
        assert_eq!((ids.find(""), ids.len()), (Some(empty), 7));
    }

    #[test]
    fn interner_survives_growth() {
        let mut t = Interner::default();
        let ids: Vec<u32> = (0..5000).map(|i| t.add(&format!("é{i}"))).collect();
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(t.get(*id), format!("é{i}"));
            assert_eq!(t.add(&format!("é{i}")), *id);
        }
        assert_eq!((t.add(""), t.get(0), t.len()), (0, "", 5001));
    }
}
