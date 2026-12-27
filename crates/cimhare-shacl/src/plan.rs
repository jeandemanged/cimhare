// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Which shapes run on which instances.
//!
//! A shape file is about one instance, or about a model: the files of one operator that go together, or those of
//! all operators merged. The models come from the headers: see [`models`].

use crate::load::{Kind, ShapeFile, Shapes};
use crate::{NotRun, Run, Scope};
use cimhare_io::Header;
use cimhare_store::{Dataset, InstanceId};
use hashbrown::{HashMap, HashSet};
use std::collections::BTreeSet;

/// Files that describe the equipment of one operator together.
const EQUIPMENT: [&str; 5] = ["EQ", "OP", "SC", "EQBD", "EQ_BD"];
const BOUNDARY: [&str; 4] = ["EQBD", "EQ_BD", "TPBD", "TP_BD"];

/// What a header says of an instance.
struct Member<'d> {
    id: InstanceId,
    /// Its place among all.
    place: usize,
    keywords: Vec<&'d str>,
    /// Those of the dataset that it depends on.
    depends: Vec<usize>,
    /// Those that it replaces.
    supersedes: Vec<usize>,
    /// The time it is for.
    scenario: Option<&'d str>,
}
impl Member<'_> {
    fn is(&self, keywords: &[&str]) -> bool {
        self.keywords.iter().any(|k| keywords.contains(k))
    }
    /// An EQ that is not only a boundary.
    fn is_eq(&self) -> bool {
        self.is(&["EQ"])
    }
    fn is_state(&self) -> bool {
        self.is(&["SSH", "TP", "SV"]) && !self.is_eq()
    }
}

/// Files that belong together.
struct Model {
    members: BTreeSet<usize>,
    merged: bool,
}

/// The same for all spellings of a model id: UUIDs are the same in upper and lower case.
fn key(id: &str) -> String {
    let id = id.trim();
    let id = id.strip_prefix("urn:uuid:").unwrap_or(id);
    let id = id.strip_prefix('#').unwrap_or(id);
    let id = id.strip_prefix('_').unwrap_or(id);
    let is_uuid = id.len() == 36 && id.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit());
    match is_uuid {
        true => id.to_ascii_lowercase(),
        false => id.to_owned(),
    }
}

fn members<'d>(ds: &'d Dataset, among: &[InstanceId]) -> Vec<Member<'d>> {
    let headers: Vec<_> = among.iter().map(|i| Header::of(ds.instance(*i))).collect();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    for (n, h) in headers.iter().enumerate() {
        if let Some(h) = h {
            by_id.entry(key(h.id)).or_insert(n);
        }
    }
    // if only the file that supersedes another one is loaded, it stands for both
    let mut replaced = by_id.clone();
    for (n, h) in headers.iter().enumerate() {
        for old in h.iter().flat_map(|h| &h.supersedes) {
            replaced.entry(key(old)).or_insert(n);
        }
    }
    let find = |ids: &[&str], among: &HashMap<String, usize>| -> Vec<usize> {
        ids.iter()
            .filter_map(|i| among.get(&key(i)).copied())
            .collect()
    };
    among
        .iter()
        .zip(&headers)
        .enumerate()
        .map(|(place, (id, h))| Member {
            id: *id,
            place,
            keywords: ds
                .instance(*id)
                .profiles()
                .filter_map(|p| p.keyword())
                .collect(),
            depends: h
                .as_ref()
                .map_or(vec![], |h| find(&h.dependent_on, &replaced)),
            supersedes: h.as_ref().map_or(vec![], |h| find(&h.supersedes, &by_id)),
            scenario: h.as_ref().and_then(|h| h.scenario_time),
        })
        .collect()
}

/// Whether two times are the same, however they are written: `15:30:00Z` is `15:30:00.000Z`.
fn same_time(a: Option<&str>, b: Option<&str>) -> bool {
    let parsed = |t: &str| t.trim().parse::<oxsdatatypes::DateTime>().ok();
    let same = |a: &str, b: &str| {
        a.trim() == b.trim()
            || matches!((parsed(a), parsed(b)), (Some(a), Some(b))
                if a.partial_cmp(&b) == Some(std::cmp::Ordering::Equal))
    };
    match (a, b) {
        (Some(a), Some(b)) => same(a, b),
        (a, b) => a == b,
    }
}

/// Everything that a file depends on, and itself.
fn closure(all: &[Member<'_>], from: usize) -> BTreeSet<usize> {
    let (mut out, mut open) = (BTreeSet::new(), vec![from]);
    while let Some(n) = open.pop() {
        if out.insert(n) {
            open.extend(&all[n].depends);
        }
    }
    out
}

/// The models in a dataset.
///
/// - **One operator:** an EQ, what it depends on (boundary, and an EQ that several share), other files that only depend on it (OP, SC, DL, GL,
///   DY), and one state: an SV with the TP and SSH it depends on, or an SSH that no SV depends on, with its TP.
/// - **Merged:** an SV that leads to several EQs, with all their files. Each SSH is replaced by the one that
///   supersedes it: the one this SV depends on, if several do.
///
/// An SSH that supersedes another one makes one more model of its operator. An SSH and the one that supersedes it are never in one model: their values would contradict each other.
fn models(all: &[Member<'_>]) -> Vec<Model> {
    let reach: Vec<_> = (0..all.len()).map(|n| closure(all, n)).collect();
    // the EQ of operators, without one that others share by depending on it
    let eqs = |n: usize| {
        let of: Vec<_> = reach[n].iter().filter(|m| all[**m].is_eq()).collect();
        let shared = |m: usize| of.iter().any(|e| **e != m && reach[**e].contains(&m));
        let own: Vec<_> = of.iter().map(|m| **m).filter(|m| !shared(*m)).collect();
        own.into_iter()
    };
    let solutions: Vec<_> = (0..all.len()).filter(|n| all[*n].is(&["SV"])).collect();
    // The SSH that an SV means by one that it leads to. If it leads to one that supersedes that too, it is this one.
    // Else, for a merged model, one that is loaded and that no other SV leads to.
    let newest = |v: usize, n: usize, merged: bool| {
        let (mut at, mut seen) = (n, vec![n]);
        loop {
            let of = |m: &usize| all[*m].supersedes.contains(&at) && !seen.contains(m);
            let others = |m: &usize| solutions.iter().any(|o| *o != v && reach[*o].contains(m));
            let own = reach[v].iter().copied().find(of);
            let free = || (0..all.len()).find(|m| of(m) && !others(m));
            match own.or_else(|| merged.then(free).flatten()) {
                Some(m) => {
                    seen.push(m);
                    at = m;
                }
                None => return at,
            }
        }
    };
    let state_of = |v: usize, merged: bool| -> BTreeSet<usize> {
        let all = reach[v].iter().map(|m| match all[*m].is(&["SSH"]) {
            true => newest(v, *m, merged),
            false => *m,
        });
        all.collect()
    };
    let older = |n: usize| {
        let (mut out, mut open) = (vec![], vec![n]);
        while let Some(at) = open.pop() {
            for m in &all[at].supersedes {
                if *m != n && !out.contains(m) {
                    out.push(*m);
                    open.push(*m);
                }
            }
        }
        out
    };
    // what some EQs have without any state
    let fixed = |of: &[usize]| -> BTreeSet<usize> {
        let needed = of.iter().flat_map(|e| reach[*e].iter().copied());
        let needed = needed.filter(|m| !all[*m].is_state());
        let others = (0..all.len()).filter(|n| {
            let m = &all[*n];
            !m.is_state()
                && !m.is_eq()
                && !m.is(&BOUNDARY)
                && eqs(*n).next().is_some()
                && eqs(*n).all(|e| of.contains(&e))
        });
        needed.chain(others).collect()
    };
    let mut out: Vec<Model> = vec![];
    let mut add = |members: BTreeSet<usize>, merged| {
        if !out.iter().any(|m| m.members == members) {
            out.push(Model { members, merged });
        }
    };
    let mut solved = HashSet::new();
    for v in solutions.iter().copied() {
        let of: Vec<_> = eqs(v).collect();
        match of[..] {
            [] => {}
            [e] => {
                let state = state_of(v, false);
                solved.extend(state.iter().copied());
                add(&fixed(&[e]) | &state, false);
            }
            _ => add(&fixed(&of) | &state_of(v, true), true),
        }
    }
    let shared =
        |m: usize| (0..all.len()).any(|n| n != m && all[n].is_eq() && reach[n].contains(&m));
    for e in (0..all.len()).filter(|n| all[*n].is_eq() && !shared(*n)) {
        let own = |n: &usize| eqs(*n).eq([e]);
        let states: Vec<_> = (0..all.len())
            .filter(|n| all[*n].is(&["SSH"]) && !all[*n].is_eq())
            .filter(own)
            .filter(|n| !solved.contains(n))
            .collect();
        let topologies: Vec<_> = (0..all.len())
            .filter(|n| all[*n].is(&["TP"]) && !all[*n].is(&["SV"]) && !all[*n].is_eq())
            .filter(own)
            .collect();
        for s in &states {
            // the TP depends on it, or on the one it supersedes, or only on the EQ as in CGMES 2.4.15
            let old = older(*s);
            let goes_with = |t: &&usize| {
                let ssh = reach[**t].iter().filter(|m| all[**m].is(&["SSH"]));
                let ssh: Vec<_> = ssh.copied().collect();
                match ssh.is_empty() {
                    true => topologies.len() == 1 || same_time(all[**t].scenario, all[*s].scenario),
                    false => ssh.contains(s) || ssh.iter().any(|x| old.contains(x)),
                }
            };
            let mut members = fixed(&[e]);
            members.insert(*s);
            for t in topologies.iter().filter(goes_with) {
                let of = reach[*t].iter().copied();
                members.extend(of.filter(|m| !all[*m].is(&["SSH"]) || m == s));
            }
            add(members, false);
        }
        if states.is_empty() && !solved.iter().any(own) {
            let mut members = fixed(&[e]);
            for t in topologies {
                members.extend(reach[t].iter().copied());
            }
            add(members, false);
        }
    }
    out
}

/// What to run, and what cannot be run at all.
pub(crate) fn plan(
    ds: &Dataset,
    shapes: &Shapes,
    instances: &[InstanceId],
    scope: Option<Scope>,
) -> (Vec<Run>, Vec<NotRun>) {
    let (mut runs, mut not) = (vec![], vec![]);
    let forced = |file, instances: Vec<InstanceId>, scope| Run {
        file,
        types: instances.clone(),
        instances,
        scope,
        results: 0,
    };
    if let Some(scope) = scope {
        for file in 0..shapes.files.len() {
            match scope {
                Scope::Instance => {
                    runs.extend(instances.iter().map(|i| forced(file, vec![*i], scope)));
                }
                _ if instances.is_empty() => {}
                _ => runs.push(forced(file, instances.to_vec(), scope)),
            }
        }
        return (runs, not);
    }
    let all = members(ds, instances);
    let models = models(&all);
    let ids = |of: &BTreeSet<usize>| of.iter().map(|m| all[*m].id).collect::<Vec<_>>();
    // also those of a merged model only: that shapes are not for it is no gap
    let placed: HashSet<InstanceId> = models.iter().flat_map(|m| ids(&m.members)).collect();
    // a file without a known profile can also have some: the boundary files of the Network Codes do
    let equipment = |m: &&Member<'_>| m.is(&EQUIPMENT) || m.keywords.is_empty();
    let family: Vec<_> = all.iter().filter(equipment).map(|m| m.id).collect();
    let is_for = |f: &ShapeFile, m: &Member<'_>| {
        let one = |f: &ShapeFile| {
            let k = f.keywords.as_ref();
            k.is_none_or(|k| k.iter().any(|k| m.keywords.contains(&k.as_str())))
        };
        match f.is_for_siblings() {
            true => shapes.files.iter().any(|o| {
                o.keywords.is_some()
                    && !o.is_for_siblings()
                    && o.authority() == f.authority()
                    && one(o)
            }),
            false => one(f),
        }
    };
    for (n, f) in shapes.files.iter().enumerate() {
        let matching = all.iter().filter(|m| is_for(f, m));
        if f.kind == Kind::Instance {
            for m in matching {
                // equipment refers to that of the boundary, but the lists of allowed classes leave out
                // those of other profiles
                let equipment = f.keywords.is_some() && m.is(&EQUIPMENT);
                let types = match equipment {
                    true => family.clone(),
                    false => vec![m.id],
                };
                runs.push(Run {
                    types,
                    ..forced(n, vec![m.id], Scope::Instance)
                });
            }
            continue;
        }
        let loose: Vec<_> = matching
            .clone()
            .filter(|m| !placed.contains(&m.id) && !m.is(&BOUNDARY) && !m.keywords.is_empty())
            .collect();
        let matching: Vec<_> = matching.map(|m| m.id).collect();
        for m in &models {
            let solved = m.members.iter().any(|m| all[*m].is(&["SV"]));
            let fits = match (f.kind, m.merged) {
                (Kind::Solved, false) => solved,
                (_, true) => f.is_for_merged(),
                _ => true,
            };
            let members = ids(&m.members);
            if fits && members.iter().any(|i| matching.contains(i)) {
                let scope = match m.merged {
                    true => Scope::Merged,
                    false => Scope::Model,
                };
                runs.push(forced(n, members, scope));
            }
        }
        for m in loose {
            let eqs = closure(&all, m.place).into_iter();
            let reason = match eqs.filter(|e| all[*e].is_eq()).count() {
                0 => "its header leads to no EQ that is loaded, so it is in no model",
                _ => "its header leads to the EQ of several operators, so it is in no model",
            };
            not.push(NotRun {
                file: Some(n),
                shape: None,
                instance: Some(m.id),
                reason: reason.into(),
            });
        }
    }
    // files that no shapes are for, because nothing is known about them
    for m in &all {
        if m.keywords.is_empty() {
            not.push(NotRun {
                file: None,
                shape: None,
                instance: Some(m.id),
                reason:
                    "it names no profile of the profile set, so only shapes for all files run on it"
                        .into(),
            });
        }
    }
    (runs, not)
}
