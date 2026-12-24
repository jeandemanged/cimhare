// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Difference models: their order, the models they change, and the header after.

use crate::fill::{Fill, Head};
use crate::header::{DCT, Field, Header, Vocabulary};
use crate::input::{self, Source};
use crate::read::{aliases, parallel};
use crate::write::OwnedValue;
use crate::{Format, Input, ReadError, ReadOptions, Warning, cimxml};
use cimhare_meta::{ProfileId, ProfileSet};
use cimhare_store::{Dataset, Instance, InstanceBuilder, InstanceId, Misfit, StatementValue};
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
    let models = dataset.instances().map(|i| Model::loaded(&i)).collect();
    let steps = plan(models, &sources, &heads, &set, options)?;
    let all = read(&sources, heads, &set, options)?;
    apply_all(dataset, all, steps, options)
}

/// What the header of a complete model says that matters to differences.
pub(crate) struct Model {
    id: InstanceId,
    name: String,
    /// The ids it has and had, as differences can all supersede the first version. See [`key`].
    ids: Vec<String>,
    /// Differences that changed it together with other models.
    shared: Vec<String>,
    supersedes: Vec<String>,
    profiles: Vec<ProfileId>,
}
impl Model {
    pub fn loaded(i: &Instance<'_>) -> Self {
        let supersedes = i.header().filter_map(|s| match s.value {
            StatementValue::Iri(x) if Vocabulary::field(s.predicate) == Some(Field::Supersedes) => {
                Some(key(x).to_owned())
            }
            _ => None,
        });
        let info = i.info();
        let keys = |ids: &[String]| ids.iter().map(|i| key(i).to_owned()).collect::<Vec<_>>();
        let mut ids = keys(&info.earlier);
        ids.extend(info.model.iter().map(|m| key(m).to_owned()));
        Model {
            id: i.id(),
            name: info.name.clone(),
            ids,
            shared: keys(&info.shared),
            supersedes: supersedes.collect(),
            profiles: info.profiles.clone(),
        }
    }
    /// A model that is not loaded yet, with the id that it will have in the dataset.
    pub fn new(id: InstanceId, source: &Source<'_>, head: &Head, set: &ProfileSet) -> Self {
        let h = head.header().unwrap_or_default();
        let model = Some(key(h.id)).filter(|i| !i.is_empty());
        Model {
            id,
            name: head.name.as_ref().unwrap_or(&source.name).clone(),
            ids: model.map(str::to_owned).into_iter().collect(),
            shared: vec![],
            supersedes: h.supersedes.iter().map(|i| key(i).to_owned()).collect(),
            profiles: profiles(&h, set),
        }
    }
}
fn profiles(h: &Header<'_>, set: &ProfileSet) -> Vec<ProfileId> {
    let all = h.profiles.iter().filter_map(|u| set.profile_by_uri(u));
    all.map(|p| p.id()).collect()
}

/// What the header of a difference says about its place.
struct Links {
    name: String,
    id: String,
    supersedes: Vec<String>,
    dependent_on: Vec<String>,
    profiles: Vec<ProfileId>,
}
impl Links {
    fn new(source: &Source<'_>, head: &Head, set: &ProfileSet) -> Self {
        let h = head.header().unwrap_or_default();
        let owned = |i: &[&str]| i.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        Links {
            name: source.name.clone(),
            id: h.id.to_owned(),
            supersedes: owned(&h.supersedes),
            dependent_on: owned(&h.dependent_on),
            profiles: profiles(&h, set),
        }
    }
}

/// One difference to apply.
pub(crate) struct Step {
    /// Its position among the differences.
    difference: usize,
    /// The models it changes.
    targets: Vec<InstanceId>,
    /// If it changes one model: the ids that has and had before, and those of differences to it.
    had: Vec<String>,
    /// Whether that is then exactly the model that the difference describes: the difference follows the
    /// version that the model has.
    follows: bool,
}

/// Decides from the headers alone in which order to apply the differences, and to which models, so that
/// headers that do not fit together are found before anything large is read. The models are in load order.
pub(crate) fn plan(
    mut models: Vec<Model>,
    sources: &[Source<'_>],
    differences: &[(usize, Head)],
    set: &ProfileSet,
    options: &ReadOptions,
) -> Result<Vec<Step>, ReadError> {
    let new = |(i, h): &(usize, Head)| Links::new(&sources[*i], h, set);
    let all: Vec<_> = differences.iter().map(new).collect();
    let mut steps = vec![];
    for difference in order(&all, &models)? {
        let d = &all[difference];
        let to = &options.difference.to;
        let targets = match to.is_empty() {
            true => superseded(d, &models)?,
            false => named(d, to, &models)?,
        };
        let id = key(&d.id).to_owned();
        let (mut had, mut follows) = (vec![], false);
        if let [target] = targets[..] {
            let m = &models[target];
            let mut before = d.supersedes.iter().chain(&d.dependent_on);
            follows = m
                .ids
                .last()
                .is_some_and(|now| before.any(|i| key(i) == now));
            had = m.ids.iter().chain(&m.shared).cloned().collect();
        }
        for i in targets.iter().filter(|_| !id.is_empty()) {
            let m = &mut models[*i];
            match targets.len() {
                1 => m.ids.push(id.clone()),
                _ => m.shared.push(id.clone()),
            }
        }
        let ids = targets.iter().map(|i| models[*i].id);
        steps.push(Step {
            difference,
            targets: ids.collect(),
            had,
            follows,
        });
    }
    Ok(steps)
}

/// The header of a difference.
struct Said {
    id: String,
    fields: Vec<(Field, String)>,
    statements: Vec<(String, OwnedValue)>,
}
/// A difference in memory.
pub(crate) struct Difference {
    name: String,
    header: Said,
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
        let (id, fields) = (h.id.to_owned(), fields(&h));
        let header = Said {
            id,
            fields,
            statements: head.header_statements(),
        };
        let mut fill = Fill::new(&s.name, head, set, options, &aliases)?;
        fill.start_difference();
        s.open(|r| cimxml::difference(&s.name, r, &aliases, &mut fill))?;
        let (removed, added, warnings) = fill.finish_difference();
        Ok(Difference {
            name: s.name.clone(),
            header,
            removed,
            added,
            warnings,
        })
    };
    parallel(&jobs, options.threads, one).into_iter().collect()
}

/// The part of a model id that all its spellings have.
pub(crate) fn key(id: &str) -> &str {
    let id = id.strip_prefix("urn:uuid:").unwrap_or(id);
    let id = id.strip_prefix('#').unwrap_or(id);
    id.strip_prefix('_').unwrap_or(id)
}

/// Positions in the order to apply: each after those that it supersedes or depends on, otherwise as given.
fn order(all: &[Links], models: &[Model]) -> Result<Vec<usize>, ReadError> {
    let models: BTreeSet<&str> = models.iter().flat_map(|m| &m.ids).map(|i| &**i).collect();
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

/// Applies differences in one transaction, as planned.
pub(crate) fn apply_all(
    dataset: &mut Dataset,
    all: Vec<Difference>,
    steps: Vec<Step>,
    options: &ReadOptions,
) -> Result<Applied, ReadError> {
    let options = &options.difference;
    let mut t = dataset.edit();
    let mut out = Applied::default();
    let mut slots: Vec<_> = all.into_iter().map(Some).collect();
    for step in steps {
        let Some(d) = slots[step.difference].take() else {
            continue;
        };
        let targets = step.targets;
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
        // without an id, the model keeps its own and gets a new one when written
        if d.header.id.is_empty() {
        } else if let [target] = targets[..] {
            let header = new_header(t.dataset(), target, &d.header, &step.had);
            let header: Vec<_> = header.iter().map(|(p, v)| (p.as_str(), v.get())).collect();
            t.set_header(target, Some(&d.header.id), &header);
            if step.follows && misfits.is_empty() && !edited[0] {
                // it is now exactly the model with this id
                t.written(target);
            } else {
                // the id is that of the difference, not of what the model is now
                t.published(target);
            }
        } else {
            for i in &targets {
                t.add_shared(*i, &d.header.id);
            }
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

fn base_error(d: &Links, message: String) -> ReadError {
    ReadError::DifferenceBase {
        file: d.name.clone(),
        message,
    }
}
/// The positions of the models for which `f` holds.
fn positions(models: &[Model], f: impl Fn(&Model) -> bool) -> Vec<usize> {
    let all = models.iter().enumerate().filter(|m| f(m.1));
    all.map(|m| m.0).collect()
}

/// The models that a difference supersedes.
fn superseded(d: &Links, models: &[Model]) -> Result<Vec<usize>, ReadError> {
    if d.supersedes.is_empty() {
        let message = "its header does not say which model it supersedes; name the file to change";
        return Err(base_error(d, message.into()));
    }
    let mut out: Vec<usize> = vec![];
    for id in &d.supersedes {
        let is = |i: &String| i == key(id);
        let mut found = positions(models, |m| m.ids.iter().any(is));
        if found.is_empty() {
            let all = positions(models, |m| m.shared.iter().any(is));
            if !all.is_empty() {
                out.extend(all);
                continue;
            }
            // changed since, before it was read: its header still says so
            found = positions(models, |m| m.supersedes.iter().any(is));
        }
        if found.len() > 1 {
            // files can share an id by mistake
            let fits = |i: &usize| {
                let mut of = models[*i].profiles.iter();
                of.any(|p| d.profiles.contains(p))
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
                let names: Vec<_> = found.iter().map(|i| &models[*i].name).collect();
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
fn named(d: &Links, names: &[String], models: &[Model]) -> Result<Vec<usize>, ReadError> {
    let mut out = vec![];
    for n in names {
        let mut found = positions(models, |m| m.name == *n);
        if found.is_empty() {
            found = positions(models, |m| {
                let last = m.name.rsplit(['/', '\\']).next();
                last == Some(n) || m.ids.iter().any(|i| i == key(n))
            });
        }
        match found[..] {
            [one] => out.push(one),
            [] => return Err(base_error(d, format!("no file is named {n}"))),
            _ => return Err(base_error(d, format!("several files are named {n}"))),
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|i| seen.insert(*i));
    Ok(out)
}

/// The fields of a header that a model takes from a difference.
fn fields(h: &Header<'_>) -> Vec<(Field, String)> {
    let single = [
        (Field::Created, h.created),
        (Field::ScenarioTime, h.scenario_time),
        (Field::Version, h.version),
        (Field::Description, h.description),
        (Field::Authority, h.modeling_authority_set),
    ];
    let mut out: Vec<_> = single
        .iter()
        .filter_map(|(f, v)| Some((*f, *v.as_ref()?)))
        .collect();
    out.extend(h.dependent_on.iter().map(|i| (Field::DependentOn, *i)));
    out.extend(h.supersedes.iter().map(|i| (Field::Supersedes, *i)));
    out.into_iter().map(|(f, v)| (f, v.to_owned())).collect()
}

/// The header of a model after a difference: what the difference says, but the profiles of the model.
fn new_header(
    ds: &Dataset,
    target: InstanceId,
    difference: &Said,
    had: &[String],
) -> Vec<(String, OwnedValue)> {
    let old = ds.instance(target).header();
    let old: Vec<(String, OwnedValue)> = old
        .filter_map(|s| Some((s.predicate.to_owned(), OwnedValue::of(&s.value)?)))
        .collect();
    let vocabulary = |h: &[(String, OwnedValue)]| Vocabulary::of(h.iter().map(|s| s.0.as_str()));
    if old.is_empty() {
        return difference.statements.clone();
    }
    let had = |id: &str| had.iter().any(|h| h == key(id));
    let own = vocabulary(&old);
    let mut old = old;
    for (p, v) in &mut old {
        if p.strip_prefix(DCT) == Some("identifier") {
            let id = &difference.id;
            let id = id.strip_prefix("urn:uuid:").unwrap_or(id);
            *v = OwnedValue::Text(id.to_owned(), None, None);
        }
    }
    let header = if own == vocabulary(&difference.statements) {
        difference.statements.clone()
    } else {
        // the same in the words of the model
        let value = |f: Field, v: &String| match own.takes_iri(f) {
            true => OwnedValue::Iri(v.clone()),
            false => OwnedValue::Text(v.clone(), None, None),
        };
        let all = difference.fields.iter();
        all.map(|(f, v)| (own.predicate(*f), value(*f, v)))
            .collect()
    };
    let new = header.iter().filter(|(p, v)| match Vocabulary::field(p) {
        Some(Field::Profile) => false,
        // on an earlier version of the same model
        Some(Field::DependentOn) => !matches!(v, OwnedValue::Iri(i) if had(i)),
        _ => true,
    });
    let new: Vec<_> = new.cloned().collect();
    let mut out = old;
    // DCAT has two ways to say it
    let mut all = difference.fields.iter();
    let has_time = all.any(|f| f.0 == Field::ScenarioTime);
    out.retain(|(p, _)| {
        let field = Vocabulary::field(p);
        let is_time = field == Some(Field::ScenarioTime) || p.strip_prefix(DCT) == Some("temporal");
        field != Some(Field::Supersedes) && !(has_time && is_time) && new.iter().all(|n| n.0 != *p)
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
