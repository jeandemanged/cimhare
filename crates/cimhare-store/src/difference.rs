// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What changed in an instance, as statements to take out and statements to put in: since a checkpoint, or
//! from an instance of another dataset. [`Transaction::patch`](crate::Transaction::patch) is the opposite.

use crate::change::{Undo, Unseen};
use crate::core::Stmt;
use crate::journal::{net, path};
use crate::{
    Checkpoint, Dataset, EditError, Entry, Fragment, Instance, InstanceId, Object, ObjectId, Op,
    Statement, StatementValue, Value,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// The way from one state of an instance to another.
#[derive(Clone, Debug)]
pub struct Difference<'d> {
    /// The dataset that the ids in `removed` belong to.
    pub old: &'d Dataset,
    /// The dataset that the ids in `added` belong to.
    pub new: &'d Dataset,
    /// What only the old state says.
    pub removed: Vec<Part<'d>>,
    /// What only the new state says.
    pub added: Vec<Part<'d>>,
}

impl Difference<'_> {
    /// Whether both states say the same.
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.added.is_empty()
    }
}

/// What a [`Difference`] takes from an object, or gives to it.
#[derive(Clone, Debug)]
pub struct Part<'d> {
    /// The object. It may be one that is gone.
    pub object: Object<'d>,
    /// IRI of the class, if the object loses it or gets it. An object with two such classes has two parts.
    pub class: Option<&'d str>,
    /// Whether the instance defines the object with this class, and does not only add to it.
    pub defines: bool,
    /// The values.
    pub entries: Vec<Entry<'d>>,
}

/// What an instance was at a checkpoint.
#[derive(Clone, Copy, Debug)]
pub struct Start<'d> {
    /// IRI of the model.
    pub model: Option<&'d str>,
    /// IRIs that the model had before.
    pub earlier: &'d [String],
    /// Whether it differed from what was read or written.
    pub is_changed: bool,
    /// Whether its model id had been read from a file or written to one.
    pub is_published: bool,
}

/// The parts of one object while they are collected.
#[derive(Default)]
struct Sides<'d> {
    /// Class, whether it defines the object, and how often it came more than it went.
    classes: Vec<(&'d str, bool, i32)>,
    removed: Vec<Entry<'d>>,
    added: Vec<Entry<'d>>,
}
impl<'d> Sides<'d> {
    fn class(&mut self, iri: &'d str, defines: bool, n: i32) {
        match self.classes.iter_mut().find(|c| c.0 == iri) {
            Some(c) => c.2 += n,
            None => self.classes.push((iri, defines, n)),
        }
    }
    /// Adds the parts to a difference; the objects are the same one in each dataset.
    fn finish(self, old: Object<'d>, new: Object<'d>, out: &mut Difference<'d>) {
        let sides = [
            (old, self.removed, -1, &mut out.removed),
            (new, self.added, 1, &mut out.added),
        ];
        for (object, mut entries, sign, out) in sides {
            let classes = self.classes.iter().filter(|c| c.2.signum() == sign);
            let mut any = false;
            for (class, defines, _) in classes {
                any = true;
                out.push(Part {
                    object,
                    class: Some(class),
                    defines: *defines,
                    entries: std::mem::take(&mut entries),
                });
            }
            if !any && !entries.is_empty() {
                out.push(Part {
                    object,
                    class: None,
                    defines: false,
                    entries,
                });
            }
        }
    }
}

impl Dataset {
    /// Instances added since the checkpoint, and those removed since. An id of the latter can be one that
    /// the dataset no longer knows, if reading it was undone.
    pub fn instances_since(
        &self,
        checkpoint: Checkpoint,
    ) -> Result<(Vec<InstanceId>, Vec<InstanceId>), EditError> {
        let way = self.journal.way_from(checkpoint)?;
        let all = self.instances().map(|i| i.id());
        let added = all.filter(|i| i.0 >= way.instances).collect();
        let ops = net(path(&way));
        let removed = ops.iter().filter_map(|op| match op {
            Op::RemoveInstance { instance } => Some(*instance),
            _ => None,
        });
        Ok((added, removed.collect()))
    }
    /// What an instance was at the checkpoint. It must have been in the dataset.
    pub fn start_of(
        &self,
        checkpoint: Checkpoint,
        instance: InstanceId,
    ) -> Result<Start<'_>, EditError> {
        let way = self.journal.way_from(checkpoint)?;
        let data = &self.instances[instance.index()];
        let state = way.first(|u| match u {
            Undo::State { instance: i, old } if *i == instance.0 => Some(*old),
            _ => None,
        });
        let header = way.first(|u| match u {
            Undo::Header {
                instance: i,
                model,
                earlier,
                ..
            } if *i == instance.0 => Some((model.as_deref(), earlier.as_slice())),
            _ => None,
        });
        let state = state.unwrap_or(data.state);
        let (model, earlier) =
            header.unwrap_or((data.info.model.as_deref(), data.info.earlier.as_slice()));
        Ok(Start {
            model,
            earlier,
            is_changed: state.changed,
            is_published: state.published,
        })
    }
    /// The net effect since the checkpoint for each instance in which something changed, headers aside. It
    /// has all that [`changes_since`](Self::changes_since) tells, and what the profile set does not declare.
    ///
    /// Objects come in the order in which they were first changed.
    pub fn differences_since(
        &self,
        checkpoint: Checkpoint,
    ) -> Result<BTreeMap<InstanceId, Difference<'_>>, EditError> {
        let way = self.journal.way_from(checkpoint)?;
        let ops = path(&way);
        let mut all: Vec<((InstanceId, ObjectId), Sides<'_>)> = vec![];
        let mut places: HashMap<(InstanceId, ObjectId), usize> = HashMap::new();
        macro_rules! sides {
            ($instance:expr, $object:expr) => {{
                let key = ($instance, $object);
                let at = *places.entry(key).or_insert_with(|| {
                    all.push((key, Sides::default()));
                    all.len() - 1
                });
                &mut all[at].1
            }};
        }
        for op in &ops {
            let Some(object) = op.object() else { continue };
            let sides = sides!(op.instance(), object);
            let (class, defines, n) = match op {
                Op::Create { class, defines, .. } => (class, defines, 1),
                Op::Delete { class, defines, .. } => (class, defines, -1),
                _ => continue,
            };
            if let Some(c) = class {
                sides.class(self.profiles.class(*c).iri(), *defines, n);
            }
        }
        // statements removed and added, each cancelling the other
        type Loose<'d> = (Vec<&'d Stmt>, Vec<&'d Stmt>);
        let mut loose: HashMap<(InstanceId, ObjectId), Loose<'_>> = HashMap::new();
        for c in &way.commits {
            let others: Vec<_> = match way.back {
                false => c.others.iter().collect(),
                true => c.others.iter().rev().collect(),
            };
            for o in others {
                let sides = sides!(o.instance, o.object);
                match &o.what {
                    Unseen::Class {
                        iri,
                        added,
                        defines,
                    } => {
                        let n = if *added != way.back { 1 } else { -1 };
                        sides.class(self.core.strings.get(*iri), *defines, n);
                    }
                    Unseen::Statements(old, new) => {
                        let (old, new) = if way.back { (new, old) } else { (old, new) };
                        let (gone, come) = loose.entry((o.instance, o.object)).or_default();
                        for s in old.iter().filter(|s| !new.contains(s)) {
                            match come.iter().position(|x| *x == s) {
                                Some(at) => drop(come.remove(at)),
                                None => gone.push(s),
                            }
                        }
                        for s in new.iter().filter(|s| !old.contains(s)) {
                            match gone.iter().position(|x| *x == s) {
                                Some(at) => drop(gone.remove(at)),
                                None => come.push(s),
                            }
                        }
                    }
                }
            }
        }
        for op in net(ops) {
            let Some(object) = op.object() else { continue };
            let sides = sides!(op.instance(), object);
            match op {
                Op::Set {
                    attribute,
                    old,
                    new,
                    ..
                } => {
                    let entries = |all: &crate::Values| -> Vec<Entry<'_>> {
                        let all = all.get(self);
                        all.map(|value| Entry::Attribute {
                            attribute,
                            value,
                            source_text: None,
                        })
                        .collect()
                    };
                    let (gone, come) = apart((self, entries(&old)), (self, entries(&new)));
                    sides.removed.extend(gone);
                    sides.added.extend(come);
                }
                Op::Link { end, target, .. } => sides.added.push(Entry::Reference { end, target }),
                Op::Unlink { end, target, .. } => {
                    sides.removed.push(Entry::Reference { end, target });
                }
                _ => {}
            }
        }
        for (key, (gone, come)) in loose {
            let sides = sides!(key.0, key.1);
            let entry = |s| Entry::Undeclared(self.statement(s));
            sides.removed.extend(gone.into_iter().map(entry));
            sides.added.extend(come.into_iter().map(entry));
        }
        let mut out = BTreeMap::new();
        for ((instance, object), sides) in all {
            let object = self.object_by_id(object);
            let d = out.entry(instance).or_insert_with(|| Difference {
                old: self,
                new: self,
                removed: vec![],
                added: vec![],
            });
            sides.finish(object, object, d);
        }
        out.retain(|_, d| !d.is_empty());
        Ok(out)
    }
}

impl<'d> Instance<'d> {
    /// The way from `old`, an instance of another dataset, to this one, headers aside. Objects are the same
    /// if their IRIs are, numbers if their values are, and the order does not count.
    ///
    /// # Panics
    /// If the datasets have different profile sets, by their
    /// [fingerprint](cimhare_meta::ProfileSet::fingerprint).
    pub fn difference_from(self, old: Instance<'d>) -> Difference<'d> {
        let (a, b) = (old.ds, self.ds);
        assert!(
            a.has_profiles_of(b),
            "instances with different profile sets"
        );
        let mut out = Difference {
            old: a,
            new: b,
            removed: vec![],
            added: vec![],
        };
        for (one, other) in [(old, self), (self, old)] {
            let is_old = std::ptr::eq(one.ds, a) && one.id == old.id;
            let mut seen = HashSet::new();
            for f in one.fragments() {
                let object = f.object();
                if !seen.insert(object.id()) {
                    continue;
                }
                let twin = other.ds.object(&object.iri());
                let own = parts_in(object, one);
                let others = twin.map_or_else(Vec::new, |t| parts_in(t, other));
                if !is_old && !others.is_empty() {
                    // already compared
                    continue;
                }
                let mut sides = Sides::default();
                let sign = if is_old { -1 } else { 1 };
                own.iter()
                    .for_each(|f| sides.class(f.class_iri(), f.defines(), sign));
                others
                    .iter()
                    .for_each(|f| sides.class(f.class_iri(), f.defines(), -sign));
                let entries = |all: &[Fragment<'d>]| all.iter().flat_map(|f| f.entries()).collect();
                let (mine, theirs) = apart((one.ds, entries(&own)), (other.ds, entries(&others)));
                if is_old {
                    (sides.removed, sides.added) = (mine, theirs);
                } else {
                    (sides.removed, sides.added) = (theirs, mine);
                }
                let twin = twin.unwrap_or(object);
                match is_old {
                    true => sides.finish(object, twin, &mut out),
                    false => sides.finish(twin, object, &mut out),
                }
            }
        }
        out
    }
}
impl Dataset {
    /// Whether both have the same profiles, so that the ids of classes and properties are the same.
    pub fn has_profiles_of(&self, other: &Dataset) -> bool {
        std::sync::Arc::ptr_eq(&self.profiles, &other.profiles)
            || self.profiles.fingerprint() == other.profiles.fingerprint()
    }
}

fn parts_in<'d>(object: Object<'d>, instance: Instance<'d>) -> Vec<Fragment<'d>> {
    let all = object.fragments();
    all.filter(|f| f.instance().id() == instance.id).collect()
}

/// Takes out what both sides have.
fn apart<'d>(
    (da, a): (&'d Dataset, Vec<Entry<'d>>),
    (db, mut b): (&'d Dataset, Vec<Entry<'d>>),
) -> (Vec<Entry<'d>>, Vec<Entry<'d>>) {
    let mut only = vec![];
    for x in a {
        match b.iter().position(|y| same_entry((da, &x), (db, y))) {
            Some(at) => drop(b.remove(at)),
            None => only.push(x),
        }
    }
    (only, b)
}

fn same_object(a: (&Dataset, ObjectId), b: (&Dataset, ObjectId)) -> bool {
    match std::ptr::eq(a.0, b.0) {
        true => a.1 == b.1,
        false => a.0.object_by_id(a.1).iri() == b.0.object_by_id(b.1).iri(),
    }
}
fn same_entry(a: (&Dataset, &Entry<'_>), b: (&Dataset, &Entry<'_>)) -> bool {
    match (a.1, b.1) {
        (
            Entry::Attribute {
                attribute: x,
                value: v,
                ..
            },
            Entry::Attribute {
                attribute: y,
                value: w,
                ..
            },
        ) => x == y && same_value(v, w),
        (Entry::Reference { end: x, target: o }, Entry::Reference { end: y, target: p }) => {
            x == y && same_object((a.0, *o), (b.0, *p))
        }
        (Entry::Undeclared(x), Entry::Undeclared(y)) => same_statement((a.0, x), (b.0, y)),
        _ => false,
    }
}
fn same_value(a: &Value<'_>, b: &Value<'_>) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => x == y || (x.is_nan() && y.is_nan()),
        (Value::Compound(x), Value::Compound(y)) => {
            let (gone, come) = apart((x.ds, x.entries().collect()), (y.ds, y.entries().collect()));
            x.class() == y.class() && gone.is_empty() && come.is_empty()
        }
        (x, y) => x == y,
    }
}
fn same_statement(a: (&Dataset, &Statement<'_>), b: (&Dataset, &Statement<'_>)) -> bool {
    a.1.predicate == b.1.predicate
        && match (&a.1.value, &b.1.value) {
            (StatementValue::Object(x), StatementValue::Object(y)) => {
                same_object((a.0, *x), (b.0, *y))
            }
            (StatementValue::Nested(x), StatementValue::Nested(y)) => {
                let mut pairs = x.iter().zip(y);
                x.len() == y.len() && pairs.all(|(x, y)| same_statement((a.0, x), (b.0, y)))
            }
            (x, y) => x == y,
        }
}
