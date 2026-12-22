// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Difference models: their order, the models they change, and the header after.

use crate::fill::{Fill, Head};
use crate::header::{DCAT, Field, Vocabulary};
use crate::input::{self, Source};
use crate::read::{aliases, parallel};
use crate::write::OwnedValue;
use crate::{Format, Input, ReadError, ReadOptions, Warning, cimxml};
use cimhare_meta::{ProfileId, ProfileSet};
use cimhare_store::{
    Dataset, Instance, InstanceBuilder, InstanceId, Misfit, StatementValue, Transaction,
};
use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, Mutex};

/// What to do when a difference does not fit the model it changes.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum OnConflict {
    /// Fail with [`ReadError::Conflicts`], and change nothing.
    #[default]
    Refuse,
    /// Apply what can be applied. What the difference adds replaces what is there.
    Ignore,
}

/// How to apply difference models. Use `..DifferenceOptions::default()` for the rest, as fields may be
/// added.
#[derive(Clone, Default, Debug)]
pub struct DifferenceOptions {
    /// The files to change: names, or model ids. A name can leave out the directory. By default, the
    /// models that the difference supersedes.
    pub to: Vec<String>,
    /// Refuse by default.
    pub on_conflict: OnConflict,
    /// Message of the commit; also of the commit of the models read with them, see
    /// [`ReadOptions::record`].
    pub message: Option<String>,
}

/// Where a difference does not fit the model it changes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DifferenceConflict {
    /// The file with the difference.
    pub file: String,
    /// What does not fit.
    pub misfit: Misfit,
}

impl fmt::Display for DifferenceConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file, self.misfit)
    }
}

/// Result of [`apply`].
#[derive(Clone, Default, Debug)]
pub struct Applied {
    /// The files that the differences are for, in load order.
    pub instances: Vec<InstanceId>,
    /// What did not fit, with [`OnConflict::Ignore`].
    pub conflicts: Vec<DifferenceConflict>,
    /// What was odd in the files.
    pub warnings: Vec<Warning>,
}

/// Applies difference models to a dataset, as one commit. If one fails, nothing changes.
///
/// The order of the inputs does not matter: a difference comes after those that it supersedes or depends
/// on. It changes the models that it supersedes, also if another difference changed them since; see
/// [`DifferenceOptions::to`].
///
/// If it changes one model, that takes the id and the header of the difference, but keeps its profiles.
/// If it changes several, they keep their headers, and get new ids when written, as after any edit.
///
/// [`read`](crate::read()) and [`read_more`](crate::read_more) also take differences among their inputs.
pub fn apply(
    dataset: &mut Dataset,
    inputs: &[Input],
    options: &ReadOptions,
) -> Result<Applied, ReadError> {
    let sources = input::collect(inputs, options.format)?;
    let heads = crate::read::heads(&sources, options)?;
    if let Some((i, _)) = heads.iter().find(|h| !h.1.is_difference) {
        return Err(ReadError::NotDifference(sources[*i].name.clone()));
    }
    let set = Arc::clone(dataset.profile_set());
    let all = read(&sources, heads, &set, options)?;
    apply_all(dataset, all, options)
}

/// A difference in memory.
pub(crate) struct Difference {
    name: String,
    id: String,
    supersedes: Vec<String>,
    dependent_on: Vec<String>,
    profiles: Vec<ProfileId>,
    header: Vec<(String, OwnedValue)>,
    removed: InstanceBuilder,
    added: InstanceBuilder,
    warnings: Vec<Warning>,
}

/// Reads differences, whose heads were read before.
pub(crate) fn read(
    sources: &[Source<'_>],
    heads: Vec<(usize, Head)>,
    set: &Arc<ProfileSet>,
    options: &ReadOptions,
) -> Result<Vec<Difference>, ReadError> {
    let jobs: Vec<_> = heads
        .into_iter()
        .map(|(i, h)| (&sources[i], Mutex::new(Some(h))))
        .collect();
    let aliases = aliases(set, options);
    let one = |(s, h): &(&Source<'_>, Mutex<Option<Head>>)| {
        let head = h.lock().ok().and_then(|mut h| h.take()).unwrap_or_default();
        if s.format != Format::CimXml {
            return Err(ReadError::DifferenceFormat(s.name.clone()));
        }
        let h = head.header().unwrap_or_default();
        let owned = |i: &[&str]| i.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        let mut supersedes = owned(&h.supersedes);
        // what the headers of the Network Codes have instead
        let previous = format!("{DCAT}previousVersion");
        supersedes.extend(h.other.iter().filter_map(|s| match s.value {
            StatementValue::Iri(i) if s.predicate == previous => Some(i.to_owned()),
            _ => None,
        }));
        let (id, dependent_on) = (h.id.to_owned(), owned(&h.dependent_on));
        let profiles = h.profiles.iter().filter_map(|u| set.profile_by_uri(u));
        let profiles = profiles.map(|p| p.id()).collect();
        let header = head.header_statements();
        let mut fill = Fill::new(&s.name, head, set, options, &aliases)?;
        fill.start_difference();
        s.open(|r| cimxml::difference(&s.name, r, &aliases, &mut fill))?;
        let (removed, added, warnings) = fill.finish_difference();
        Ok(Difference {
            name: s.name.clone(),
            id,
            supersedes,
            dependent_on,
            profiles,
            header,
            removed,
            added,
            warnings,
        })
    };
    parallel(&jobs, options.threads, one).into_iter().collect()
}

/// The part of a model id that all its spellings have.
fn key(id: &str) -> &str {
    let id = id.strip_prefix("urn:uuid:").unwrap_or(id);
    let id = id.strip_prefix('#').unwrap_or(id);
    id.strip_prefix('_').unwrap_or(id)
}

/// Positions in the order to apply: each after those that it supersedes or depends on, otherwise as given.
fn order(all: &[Difference], models: &BTreeSet<String>) -> Result<Vec<usize>, ReadError> {
    let mut needs = vec![];
    for d in all {
        // files can share an id by mistake; then the model is meant
        let ids = d.supersedes.iter().chain(&d.dependent_on).map(|i| key(i));
        let ids = ids.filter(|i| *i != key(&d.id) && !models.contains(*i));
        needs.push(ids.collect::<Vec<_>>());
    }
    let mut left: Vec<usize> = (0..all.len()).collect();
    let mut out = vec![];
    while !left.is_empty() {
        let waits = |i: &usize| {
            let mut others = left.iter().filter(|j| *j != i);
            others.any(|j| needs[*i].contains(&key(&all[*j].id)))
        };
        let Some(next) = left.iter().position(|i| !waits(i)) else {
            let names = left.iter().map(|i| all[*i].name.clone()).collect();
            return Err(ReadError::DifferenceCycle(names));
        };
        out.push(left.remove(next));
    }
    Ok(out)
}

/// Applies differences in one transaction.
pub(crate) fn apply_all(
    dataset: &mut Dataset,
    all: Vec<Difference>,
    options: &ReadOptions,
) -> Result<Applied, ReadError> {
    let options = &options.difference;
    let mut t = dataset.edit();
    // every id that a model has or had, as differences can all supersede the first version
    let mut models: Vec<(String, InstanceId)> = vec![];
    for i in t.dataset().instances() {
        if let Some(m) = &i.info().model {
            models.push((key(m).to_owned(), i.id()));
        }
    }
    // differences that changed several models
    let mut groups: Vec<(String, Vec<InstanceId>)> = vec![];
    let ids = models.iter().map(|m| m.0.clone()).collect();
    let order = order(&all, &ids)?;
    let mut out = Applied::default();
    let mut slots: Vec<_> = all.into_iter().map(Some).collect();
    for i in order {
        let Some(d) = slots[i].take() else { continue };
        let targets = match options.to.is_empty() {
            true => superseded(t.dataset(), &d, &models, &groups)?,
            false => named(t.dataset(), &d, &options.to)?,
        };
        let edited: Vec<bool> = targets
            .iter()
            .map(|i| t.dataset().instance(*i).is_changed())
            .collect();
        let misfits = t.patch(&targets, d.removed, d.added);
        if !misfits.is_empty() && options.on_conflict == OnConflict::Refuse {
            return Err(ReadError::Conflicts {
                file: d.name,
                conflicts: misfits,
            });
        }
        if let [target] = targets[..] {
            let had = |id: &str| models.iter().any(|m| m.1 == target && m.0 == key(id));
            let header = new_header(&mut t, target, &d.header, &had);
            let header: Vec<_> = header.iter().map(|(p, v)| (p.as_str(), v.get())).collect();
            t.set_header(target, Some(&d.id), &header);
            if misfits.is_empty() && !edited[0] {
                // it is now exactly the model with this id
                t.written(target);
            }
            models.push((key(&d.id).to_owned(), target));
        } else {
            groups.push((key(&d.id).to_owned(), targets.clone()));
        }
        let file = &d.name;
        out.conflicts
            .extend(misfits.into_iter().map(|misfit| DifferenceConflict {
                file: file.clone(),
                misfit,
            }));
        out.warnings.extend(d.warnings);
        out.instances.extend(targets);
    }
    out.instances.sort_unstable();
    out.instances.dedup();
    let done = match &options.message {
        Some(m) => t.commit_with(m),
        None => t.commit(),
    };
    done.map_err(|e| ReadError::Edit(e.to_string()))?;
    Ok(out)
}

fn base_error(d: &Difference, message: String) -> ReadError {
    ReadError::DifferenceBase {
        file: d.name.clone(),
        message,
    }
}

/// The models that a difference supersedes.
fn superseded(
    ds: &Dataset,
    d: &Difference,
    models: &[(String, InstanceId)],
    groups: &[(String, Vec<InstanceId>)],
) -> Result<Vec<InstanceId>, ReadError> {
    if d.supersedes.is_empty() {
        let message = "its header does not say which model it supersedes; name the file to change";
        return Err(base_error(d, message.into()));
    }
    let mut out: Vec<InstanceId> = vec![];
    for id in &d.supersedes {
        let with = models.iter().filter(|m| m.0 == key(id)).map(|m| m.1);
        let mut found: Vec<_> = with.collect::<BTreeSet<_>>().into_iter().collect();
        if found.is_empty() {
            if let Some(g) = groups.iter().find(|g| g.0 == key(id)) {
                out.extend(&g.1);
                continue;
            }
            // changed since, by an earlier call: its header still says so
            let after = |i: &Instance<'_>| {
                i.header().any(|s| {
                    let field = Vocabulary::field(s.predicate);
                    let same = matches!(s.value, StatementValue::Iri(x) if key(x) == key(id));
                    field == Some(Field::Supersedes) && same
                })
            };
            found = ds.instances().filter(after).map(|i| i.id()).collect();
        }
        if found.len() > 1 {
            // files can share an id by mistake
            let fits = |i: &InstanceId| {
                let of = &ds.instance(*i).info().profiles;
                of.iter().any(|p| d.profiles.contains(p))
            };
            let fit: Vec<_> = found.iter().copied().filter(fits).collect();
            if !fit.is_empty() {
                found = fit;
            }
        }
        match found[..] {
            [one] => out.push(one),
            [] => {
                let message = format!("it supersedes {id}, which no file has");
                return Err(base_error(d, message));
            }
            _ => {
                let names: Vec<_> = found.iter().map(|i| &ds.instance(*i).info().name).collect();
                let message = format!("several files are {id}: {names:?}; name the file to change");
                return Err(base_error(d, message));
            }
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|i| seen.insert(*i));
    Ok(out)
}

/// The files that the caller names.
fn named(ds: &Dataset, d: &Difference, names: &[String]) -> Result<Vec<InstanceId>, ReadError> {
    let mut out = vec![];
    for n in names {
        let matching = |f: &dyn Fn(&str, Option<&str>) -> bool| -> Vec<InstanceId> {
            let all = ds.instances();
            let all = all.filter(|i| f(&i.info().name, i.info().model.as_deref()));
            all.map(|i| i.id()).collect()
        };
        let mut found = matching(&|name, _| name == n);
        if found.is_empty() {
            let last = |name: &str| name.rsplit(['/', '\\']).next() == Some(n);
            found = matching(&|name, model| last(name) || model.is_some_and(|m| key(m) == key(n)));
        }
        match found[..] {
            [one] => out.push(one),
            [] => return Err(base_error(d, format!("no file is named {n}"))),
            _ => return Err(base_error(d, format!("several files are named {n}"))),
        }
    }
    Ok(out)
}

/// The header of a model after a difference: what the difference says, but the profiles of the model.
fn new_header(
    t: &mut Transaction<'_>,
    target: InstanceId,
    difference: &[(String, OwnedValue)],
    had: &dyn Fn(&str) -> bool,
) -> Vec<(String, OwnedValue)> {
    let old = t.dataset().instance(target).header();
    let old: Vec<(String, OwnedValue)> = old
        .filter_map(|s| Some((s.predicate.to_owned(), OwnedValue::of(&s.value)?)))
        .collect();
    let vocabulary = |h: &[(String, OwnedValue)]| Vocabulary::of(h.iter().map(|s| s.0.as_str()));
    if old.is_empty() {
        return difference.to_vec();
    }
    if vocabulary(&old) != vocabulary(difference) {
        return old;
    }
    let new = difference
        .iter()
        .filter(|(p, v)| match Vocabulary::field(p) {
            Some(Field::Profile) => false,
            // on an earlier version of the same model
            Some(Field::DependentOn) => !matches!(v, OwnedValue::Iri(i) if had(i)),
            _ => true,
        });
    let new: Vec<_> = new.cloned().collect();
    let mut out = old;
    out.retain(|(p, _)| {
        Vocabulary::field(p) != Some(Field::Supersedes) && new.iter().all(|n| n.0 != *p)
    });
    out.extend(new);
    out
}

/// Models, and differences.
pub(crate) type Split = (Vec<(usize, Head)>, Vec<(usize, Head)>);

pub(crate) fn split(heads: Vec<(usize, Head)>) -> Split {
    heads.into_iter().partition(|h| !h.1.is_difference)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        for id in ["urn:uuid:a", "#_a", "_a", "urn:uuid:_a", "a"] {
            assert_eq!(key(id), "a");
        }
    }
}
