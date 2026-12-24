// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! What changed in an instance, as statements to take out and statements to put in: since a checkpoint, or
//! from an instance of another dataset. [`Transaction::patch`](crate::Transaction::patch) is the opposite.

use crate::change::{Undo, Unseen};
use crate::edit::is_single;
use crate::journal::{net, path};
use crate::value::same_in_any_order;
use crate::{
    Checkpoint, Dataset, EditError, Entry, Fragment, Instance, InstanceId, Object, ObjectId, Op,
    Statement, StatementValue, Value,
};
use cimhare_meta::PropertyId;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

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
    /// Objects that changed in a way that statements to take out and to put in cannot tell.
    pub unsayable: Vec<(Object<'d>, Unsayable)>,
}

/// Why a [`Difference`] cannot tell what happened to an object.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unsayable {
    /// The instance has it without a class, and it is new, gone, or gets or loses its class.
    NoClass,
    /// It has several classes in the instance, and gets one more, or another `rdf:type`.
    Classes,
    /// It gets a value of a property that can have only one, but has another one too.
    Values,
}

impl Difference<'_> {
    /// Whether both states say the same.
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.added.is_empty() && self.unsayable.is_empty()
    }
}

/// What a [`Difference`] takes from an object, or gives to it.
#[derive(Clone, Debug)]
pub struct Part<'d> {
    /// The object. It may be one that is gone.
    pub object: Object<'d>,
    /// IRI of the class, if the object loses it or gets it. An object with two such classes has two parts.
    /// If another `rdf:type` of the object changes, its class is on both sides, to tell them apart.
    pub class: Option<&'d str>,
    /// Whether the instance defines the object with this class, and does not only add to it.
    pub defines: bool,
    /// The values.
    pub entries: Vec<Entry<'d>>,
}

/// What an instance was at a checkpoint.
#[derive(Clone, Debug)]
pub struct Start<'d> {
    /// IRI of the model.
    pub model: Option<&'d str>,
    /// IRIs that the model had before.
    pub earlier: &'d [String],
    /// The header, without the model IRI.
    pub header: Vec<Statement<'d>>,
    /// Whether it differed from what was read or written.
    pub is_changed: bool,
    /// Whether its model id had been read from a file or written to one.
    pub is_published: bool,
}

/// What a state says about an object: its classes, with whether they define it, and values.
#[derive(Default)]
struct Said<'d> {
    classes: Vec<(&'d str, bool)>,
    entries: Vec<Entry<'d>>,
}
impl<'d> Said<'d> {
    /// Links are recorded once for each row, so they count once here too.
    fn of(ds: &'d Dataset, rows: &[Fragment<'d>]) -> Said<'d> {
        let mut said = Said::default();
        for f in rows {
            said.classes.push((f.class_iri(), f.defines()));
            let (links, rest): (Vec<_>, Vec<_>) = f
                .entries()
                .partition(|e| matches!(e, Entry::Reference { .. }));
            said.entries.extend(rest);
            said.entries.extend(distinct(ds, links));
        }
        said
    }
    /// Classes without repeats. A row without a class only adds to one that has a class.
    fn classes(&self) -> Vec<(&'d str, bool)> {
        let mut out: Vec<(&str, bool)> = vec![];
        for c in &self.classes {
            match out.iter_mut().find(|x| x.0 == c.0) {
                Some(x) => x.1 |= c.1,
                None => out.push(*c),
            }
        }
        if out.len() > 1 {
            out.retain(|c| !c.0.is_empty());
        }
        out
    }
}
const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

impl<'d> Difference<'d> {
    fn new(old: &'d Dataset, new: &'d Dataset) -> Difference<'d> {
        Difference {
            old,
            new,
            removed: vec![],
            added: vec![],
            unsayable: vec![],
        }
    }
    /// Adds what became of an object, which is the same one in each dataset.
    fn push(&mut self, old: (Object<'d>, Said<'d>), new: (Object<'d>, Said<'d>)) {
        let (before, after) = (old.1.classes(), new.1.classes());
        let property = |e: &Entry<'_>| match e {
            Entry::Attribute { attribute, .. } => Some(PropertyId::Attribute(*attribute)),
            Entry::Reference { end, .. } => Some(PropertyId::End(*end)),
            Entry::Undeclared(_) => None,
        };
        let now = distinct(self.new, new.1.entries);
        let mut count: HashMap<PropertyId, u32> = HashMap::new();
        for p in now.iter().filter_map(property) {
            *count.entry(p).or_default() += 1;
        }
        let (gone, come) = apart(
            (self.old, distinct(self.old, old.1.entries)),
            (self.new, now),
        );
        let without = |a: &[(&'d str, bool)], b: &[(&'d str, bool)]| -> Vec<(&'d str, bool)> {
            let all = a.iter().filter(|c| b.iter().all(|x| x.0 != c.0));
            all.copied().collect()
        };
        let mut lost = without(&before, &after);
        let mut got = without(&after, &before);
        if lost.iter().chain(&got).any(|c| c.0.is_empty()) {
            self.unsayable.push((new.0, Unsayable::NoClass));
            return;
        }
        // one class can replace another, but a second one looks like a mistake
        let is_more = after.len() > 1 && !got.is_empty() && (got.len() > 1 || lost.is_empty());
        let typed = |all: &[Entry<'_>]| {
            let mut all = all.iter();
            all.any(|e| matches!(e, Entry::Undeclared(s) if s.predicate == TYPE))
        };
        let unclear = typed(&gone) && lost.is_empty() || typed(&come) && got.is_empty();
        if unclear
            && lost.is_empty()
            && got.is_empty()
            && after.len() == 1
            && !after[0].0.is_empty()
        {
            // with its class first, the other type cannot be taken for it
            lost = vec![(after[0].0, false)];
            got = lost.clone();
        } else if is_more || unclear {
            self.unsayable.push((new.0, Unsayable::Classes));
            return;
        }
        let mut single = come.iter().filter_map(property);
        if single.any(|p| count.get(&p) > Some(&1) && is_single(self.new, p)) {
            self.unsayable.push((new.0, Unsayable::Values));
            return;
        }
        let sides = [
            (old.0, gone, lost, &mut self.removed),
            (new.0, come, got, &mut self.added),
        ];
        for (object, mut entries, classes, out) in sides {
            if classes.is_empty() && !entries.is_empty() {
                out.push(Part {
                    object,
                    class: None,
                    defines: false,
                    entries: std::mem::take(&mut entries),
                });
            }
            for (class, defines) in classes {
                out.push(Part {
                    object,
                    class: Some(class),
                    defines,
                    entries: std::mem::take(&mut entries),
                });
            }
        }
    }
}

/// What changed in one object, from which the state before is found: what came goes, and what went comes
/// back. Rows of one object cancel each other, so this also works for one with several classes.
#[derive(Default)]
struct Steps<'d> {
    /// Class, whether it defines the object, and whether it came.
    classes: Vec<(&'d str, bool, bool)>,
    gone: Vec<Entry<'d>>,
    come: Vec<Entry<'d>>,
}
impl<'d> Steps<'d> {
    fn back(self, ds: &'d Dataset, now: &Said<'d>) -> Said<'d> {
        let mut classes = now.classes.clone();
        classes.extend(self.classes.iter().filter(|c| !c.2).map(|c| (c.0, c.1)));
        for c in self.classes.iter().filter(|c| c.2) {
            if let Some(at) = classes.iter().position(|x| x.0 == c.0) {
                classes.remove(at);
            }
        }
        let mut entries = now.entries.clone();
        entries.extend(self.gone);
        let (entries, _) = apart((ds, entries), (ds, self.come));
        Said { classes, entries }
    }
}

impl Dataset {
    /// Instances added since the checkpoint, and those removed since. An id of the latter can be one that
    /// the dataset no longer knows, if reading it was undone.
    pub fn instances_since(
        &self,
        checkpoint: Checkpoint,
    ) -> Result<(Vec<InstanceId>, Vec<InstanceId>), EditError> {
        let way = self.way_from(checkpoint)?;
        let ops = net(path(&way));
        // one whose removal was undone has a low number
        let back = |i: &InstanceId| {
            let mut ops = ops.iter();
            ops.any(|op| matches!(op, Op::AddInstance { instance } if instance == i))
        };
        let all = self.instances().map(|i| i.id());
        let added = all.filter(|i| i.0 >= way.instances || back(i)).collect();
        let removed = ops.iter().filter_map(|op| match op {
            // others came after the checkpoint, maybe without being recorded
            Op::RemoveInstance { instance } if instance.0 < way.instances => Some(*instance),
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
        let way = self.way_from(checkpoint)?;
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
                header,
                ..
            } if *i == instance.0 => Some((model, earlier, header)),
            _ => None,
        });
        let state = state.unwrap_or(data.state);
        let (model, earlier, header) =
            header.unwrap_or((&data.info.model, &data.info.earlier, &data.header));
        Ok(Start {
            model: model.as_deref(),
            earlier,
            header: header.iter().map(|s| self.statement(s)).collect(),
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
        let way = self.way_from(checkpoint)?;
        let ops = path(&way);
        let mut all: Vec<((InstanceId, ObjectId), Steps<'_>)> = vec![];
        let mut places: HashMap<(InstanceId, ObjectId), usize> = HashMap::new();
        macro_rules! steps {
            ($instance:expr, $object:expr) => {{
                let key = ($instance, $object);
                let at = *places.entry(key).or_insert_with(|| {
                    all.push((key, Steps::default()));
                    all.len() - 1
                });
                &mut all[at].1
            }};
        }
        // reading an instance can have been undone: nothing is left of it
        let is_here = |i: InstanceId| i.index() < self.instances.len();
        for op in ops.into_iter().filter(|op| is_here(op.instance())) {
            let Some(object) = op.object() else { continue };
            let steps = steps!(op.instance(), object);
            match op {
                Op::Create { class, defines, .. } | Op::Delete { class, defines, .. } => {
                    let came = matches!(op, Op::Create { .. });
                    if let Some(c) = class {
                        let iri = self.profiles.class(c).iri();
                        steps.classes.push((iri, defines, came));
                    }
                }
                Op::Set {
                    attribute,
                    old,
                    new,
                    ..
                } => {
                    let entry = |value| Entry::Attribute {
                        attribute,
                        value,
                        source_text: None,
                    };
                    steps.gone.extend(old.get(self).map(entry));
                    steps.come.extend(new.get(self).map(entry));
                }
                Op::Link { end, target, .. } => steps.come.push(Entry::Reference { end, target }),
                Op::Unlink { end, target, .. } => {
                    steps.gone.push(Entry::Reference { end, target });
                }
                _ => {}
            }
        }
        let others = way.commits.iter().flat_map(|c| &c.others);
        for o in others.filter(|o| is_here(o.instance)) {
            let steps = steps!(o.instance, o.object);
            match &o.what {
                Unseen::Class {
                    iri,
                    added,
                    defines,
                } => {
                    let iri = self.core.strings.get(*iri);
                    steps.classes.push((iri, *defines, *added != way.back));
                }
                Unseen::Statements(old, new) => {
                    let (old, new) = if way.back { (new, old) } else { (old, new) };
                    let entry = |s| Entry::Undeclared(self.statement(s));
                    steps.gone.extend(old.iter().map(entry));
                    steps.come.extend(new.iter().map(entry));
                }
            }
        }
        let mut out = BTreeMap::new();
        for ((instance, object), steps) in all {
            let object = self.object_by_id(object);
            let now = Said::of(self, &parts_in(object, self.instance(instance)));
            let old = steps.back(self, &now);
            let d = out
                .entry(instance)
                .or_insert_with(|| Difference::new(self, self));
            d.push((object, old), (object, now));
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
        let mut out = Difference::new(a, b);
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
                let twin = twin.unwrap_or(object);
                let own = (object, Said::of(one.ds, &own));
                let others = (twin, Said::of(other.ds, &others));
                match is_old {
                    true => out.push(own, others),
                    false => out.push(others, own),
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

/// Takes out what both sides have, as often as both have it.
fn apart<'d>(
    (da, a): (&'d Dataset, Vec<Entry<'d>>),
    (db, b): (&'d Dataset, Vec<Entry<'d>>),
) -> (Vec<Entry<'d>>, Vec<Entry<'d>>) {
    let is_long = a.len().saturating_mul(b.len()) > LONG;
    let mut places: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, y) in b.iter().enumerate() {
        places.entry(code(db, y, is_long)).or_default().push(i);
    }
    let mut taken = vec![false; b.len()];
    let mut only = vec![];
    for x in a {
        let near = places.get_mut(&code(da, &x, is_long));
        let found = near.and_then(|near| {
            let at = near
                .iter()
                .position(|i| same_entry((da, &x), (db, &b[*i])))?;
            Some(near.remove(at))
        });
        match found {
            Some(i) => taken[i] = true,
            None => only.push(x),
        }
    }
    let rest = b.into_iter().zip(taken).filter(|x| !x.1).map(|x| x.0);
    (only, rest.collect())
}
/// Takes out repeats: a file that says something twice says no more than once.
fn distinct<'d>(ds: &'d Dataset, all: Vec<Entry<'d>>) -> Vec<Entry<'d>> {
    let is_long = all.len().saturating_mul(all.len()) > LONG;
    let mut places: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut out: Vec<Entry<'d>> = Vec::with_capacity(all.len());
    for x in all {
        let near = places.entry(code(ds, &x, is_long)).or_default();
        if !near.iter().any(|i| same_entry((ds, &x), (ds, &out[*i]))) {
            near.push(out.len());
            out.push(x);
        }
    }
    out
}
/// From this many pairs on, entries are looked up instead of compared one by one.
const LONG: usize = 4096;
/// The same number for entries that are the same. Always 0 for short lists.
fn code(ds: &Dataset, e: &Entry<'_>, is_long: bool) -> u64 {
    if !is_long {
        return 0;
    }
    let mut h = DefaultHasher::new();
    match e {
        Entry::Attribute {
            attribute, value, ..
        } => {
            attribute.hash(&mut h);
            match value {
                Value::Float(x) if *x == 0.0 => 0.hash(&mut h),
                Value::Float(x) if !x.is_nan() => x.to_bits().hash(&mut h),
                Value::Text(t) => t.hash(&mut h),
                _ => {}
            }
        }
        Entry::Reference { end, target } => {
            end.hash(&mut h);
            ds.object_by_id(*target).iri().hash(&mut h);
        }
        Entry::Undeclared(s) => {
            s.predicate.hash(&mut h);
            match &s.value {
                StatementValue::Object(o) => ds.object_by_id(*o).iri().hash(&mut h),
                StatementValue::Iri(t) | StatementValue::Text { text: t, .. } => t.hash(&mut h),
                StatementValue::Nested(_) => {}
            }
        }
    }
    h.finish()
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
            let own = distinct(x.ds, x.entries().collect());
            let (gone, come) = apart((x.ds, own), (y.ds, distinct(y.ds, y.entries().collect())));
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
                same_in_any_order(x, y, |x, y| same_statement((a.0, x), (b.0, y)))
            }
            (x, y) => x == y,
        }
}
