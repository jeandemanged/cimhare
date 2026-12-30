// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Queries that were parsed before. Programs run the same ones again and again.

use crate::QueryError;
use crate::check::Ambiguous;
use cimhare_meta::ProfileSet;
use spargebra::Query;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// How many to keep.
const COUNT: usize = 128;
/// Longer ones, such as those with lists of thousands of objects, are not kept.
const LENGTH: usize = 16 << 10;

/// What parsing gives, which depends only on the text and on the prefixes of the profile set.
pub(crate) struct Parsed {
    pub query: Query,
    pub ambiguous: Vec<Ambiguous>,
}

struct Entry {
    /// Weak, so as not to keep it. Its address is not used again as long as this is here.
    set: Weak<ProfileSet>,
    text: String,
    parsed: Arc<Parsed>,
}
/// The one that was used last is the first.
static ALL: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());

pub(crate) fn parsed(
    set: &Arc<ProfileSet>,
    text: &str,
    parse: impl FnOnce() -> Result<Parsed, QueryError>,
) -> Result<Arc<Parsed>, QueryError> {
    if text.len() > LENGTH {
        return parse().map(Arc::new);
    }
    let all = || ALL.lock().unwrap_or_else(PoisonError::into_inner);
    let is_it = |e: &Entry| std::ptr::eq(e.set.as_ptr(), Arc::as_ptr(set)) && e.text == text;
    let find = |all: &mut VecDeque<Entry>| {
        let at = all.iter().position(is_it)?;
        let e = all.remove(at)?;
        let parsed = e.parsed.clone();
        all.push_front(e);
        Some(parsed)
    };
    if let Some(known) = find(&mut all()) {
        return Ok(known);
    }
    let parsed = Arc::new(parse()?);
    let mut all = all();
    // another thread can have been faster
    if find(&mut all).is_none() {
        all.retain(|e| e.set.strong_count() > 0);
        all.truncate(COUNT - 1);
        all.push_front(Entry {
            set: Arc::downgrade(set),
            text: text.to_owned(),
            parsed: parsed.clone(),
        });
    }
    Ok(parsed)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn once_for_each_set_and_text() {
        let runs = std::cell::Cell::new(0);
        let get = |set: &Arc<ProfileSet>, text: &str| {
            let parse = || {
                runs.set(runs.get() + 1);
                let query = spargebra::SparqlParser::new().parse_query(text).unwrap();
                Ok(Parsed {
                    query,
                    ambiguous: vec![],
                })
            };
            parsed(set, text, parse).unwrap();
            runs.get()
        };
        let [a, b] = [(); 2].map(|()| Arc::new(ProfileSet::default()));
        assert_eq!([get(&a, "ASK {}"), get(&a, "ASK {}")], [1, 1]);
        assert_eq!([get(&b, "ASK {}"), get(&a, "ASK { }")], [2, 3]);
        assert_eq!(get(&a, "ASK {}"), 3);
        let long = format!("ASK {{}} #{}", " ".repeat(LENGTH));
        assert_eq!([get(&a, &long), get(&a, &long)], [4, 5]);
        // the oldest goes
        for n in 0..COUNT {
            get(&a, &format!("ASK {{}} #{n}"));
        }
        let before = runs.get();
        assert_eq!(get(&a, "ASK {}"), before + 1);
        assert!(ALL.lock().unwrap().len() <= COUNT);
    }
}
