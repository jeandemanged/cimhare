// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
use crate::core::{Cell, Core, Stmt, Tab, Values};
use crate::{
    Conflict, DeleteMode, Deletion, Fragment, Journal, Object, Statement, Table, Transaction,
};
use cimhare_meta::{ClassId, EndId, LiteralId, Profile, ProfileId, ProfileSet, PropertyId};
use hashbrown::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

/// An object of a dataset. Valid only in that dataset; use the IRI to store or exchange it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ObjectId(pub(crate) u32);

/// An instance (one file, or one model part) of a dataset. Valid only in that dataset.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct InstanceId(pub(crate) u32);

impl ObjectId {
    /// Position in dense arrays indexed by object: `0..dataset.object_count()`.
    pub fn index(self) -> usize {
        self.0 as usize
    }
    /// The id at a position, for callers that only have the number. It is not checked here: the lookups
    /// of the dataset panic if it is out of range.
    pub fn from_index(index: u32) -> Self {
        Self(index)
    }
}
impl InstanceId {
    /// Position in load order.
    pub fn index(self) -> usize {
        self.0 as usize
    }
    /// The id at a position, for callers that only have the number. It is not checked here: the lookups
    /// of the dataset panic if it is out of range.
    pub fn from_index(index: u32) -> Self {
        Self(index)
    }
}

/// A CIM model in memory. Build one with [`Loader`](crate::Loader).
///
/// `Send` and `Sync`: any number of threads can read. Changes need `&mut`.
pub struct Dataset {
    pub(crate) profiles: Arc<ProfileSet>,
    pub(crate) core: Core,
    pub(crate) instances: Vec<InstanceData>,
    /// Object `o` has the fragments `fragments[fragment_start[o]..fragment_start[o + 1]]`, as
    /// (table, row), in load order.
    fragment_start: Vec<u32>,
    fragments: Vec<(u32, u32)>,
    /// Who refers to object `o`, in the same layout: the end as written, and the object that
    /// writes it. Sorted, each pair once.
    referrer_start: Vec<u32>,
    referrers: Vec<(EndId, ObjectId)>,
    /// Fragments and referrers of objects that were edited since the lists above were built. They
    /// replace what the lists have.
    pub(crate) new_fragments: HashMap<ObjectId, Vec<(u32, u32)>>,
    pub(crate) new_referrers: HashMap<ObjectId, Vec<(EndId, ObjectId)>>,
    /// Objects that were deleted, or whose creation was undone. They stay in `core.ids`.
    pub(crate) forgotten: HashSet<ObjectId>,
    pub(crate) journal: Journal,
    /// See [`Dataset::objects_of_profiles`], for this number of objects.
    of_profiles: Mutex<Option<(usize, OfProfiles)>>,
}

type OfProfiles = Arc<[(Described, ObjectId)]>;
/// What a profile set describes, see [`Dataset::objects_of_profiles`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Described {
    /// A class.
    Class(ClassId),
    /// An attribute or an association.
    Property(PropertyId),
    /// A value of an enumeration.
    Literal(LiteralId),
}

pub(crate) struct InstanceData {
    pub info: InstanceInfo,
    pub header: Vec<Stmt>,
    pub state: FileState,
}

/// Whether an instance changed since it was read or written, and whether its model id was published.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct FileState {
    pub changed: bool,
    pub published: bool,
    /// Whether it was removed from the dataset. Its number is not used again.
    pub removed: bool,
}
impl FileState {
    /// As read from a file.
    pub const READ: FileState = FileState {
        changed: false,
        published: true,
        removed: false,
    };
}

impl fmt::Debug for Dataset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dataset")
            .field("profile_set", &self.profiles.name())
            .field("instances", &self.instances().len())
            .field("objects", &self.object_count())
            .finish_non_exhaustive()
    }
}

/// Turns counts at `o + 1` into start positions.
fn sum(v: &mut [u32]) {
    let mut n = 0u32;
    for x in v {
        n += *x;
        *x = n;
    }
}

fn lookup<T>(edited: &HashMap<ObjectId, Vec<T>>, o: ObjectId) -> Option<&Vec<T>> {
    // most datasets are never edited
    if edited.is_empty() {
        None
    } else {
        edited.get(&o)
    }
}
/// Where the entries of an object are. Objects made after the list have none.
fn range(start: &[u32], o: ObjectId) -> std::ops::Range<usize> {
    match start.get(o.index()..o.index() + 2) {
        Some(s) => s[0] as usize..s[1] as usize,
        None => 0..0,
    }
}
fn part<'a, T>(start: &[u32], all: &'a [T], o: ObjectId) -> &'a [T] {
    &all[range(start, o)]
}

impl Dataset {
    pub(crate) fn new(
        profiles: Arc<ProfileSet>,
        core: Core,
        instances: Vec<InstanceData>,
        forgotten: HashSet<ObjectId>,
        journal: Journal,
    ) -> Dataset {
        let mut ds = Dataset {
            profiles,
            core,
            instances,
            fragment_start: vec![],
            fragments: vec![],
            referrer_start: vec![],
            referrers: vec![],
            new_fragments: HashMap::new(),
            new_referrers: HashMap::new(),
            forgotten,
            journal,
            of_profiles: Mutex::new(None),
        };
        ds.core.ids.shrink();
        ds.core.strings.shrink();
        if !ds.journal.has_logs() {
            // nothing can bring back what removed instances had
            let kept = |t: &Tab| {
                let of = ds.instances.get(t.instance as usize);
                t.rows > 0 || of.is_some_and(|i| !i.state.removed)
            };
            ds.core.tables.retain(kept);
        }
        let strings = &ds.core.strings;
        let key = |t: &Tab| (t.instance, t.class.is_none(), t.class, t.class_iri);
        let mut tables: Vec<_> = (0..).zip(std::mem::take(&mut ds.core.tables)).collect();
        tables.sort_by(|(_, a), (_, b)| {
            let ((i, u, c, s), (j, v, d, t)) = (key(a), key(b));
            // unknown classes by name: the number depends on what else was read
            let names = || strings.get(s).cmp(strings.get(t));
            (i, u, c).cmp(&(j, v, d)).then_with(names)
        });
        // new tables can come before empty ones that a redo will fill
        let mut now = vec![0u32; tables.len()];
        for (new, (old, _)) in (0..).zip(&tables) {
            now[*old as usize] = new;
        }
        ds.core.tables = tables.into_iter().map(|t| t.1).collect();
        ds.journal.each_table(|t| *t = now[*t as usize]);
        ds.index();
        ds
    }

    /// Builds the lists of fragments and referrers.
    pub(crate) fn index(&mut self) {
        self.new_fragments = HashMap::new();
        self.new_referrers = HashMap::new();
        let n = self.core.ids.len();
        let tables = &self.core.tables;
        let mut start = vec![0; n + 1];
        for o in tables.iter().flat_map(|t| &t.objects) {
            start[o.index() + 1] += 1;
        }
        sum(&mut start);
        let mut next = start.clone();
        let mut fragments = vec![(0, 0); start[n] as usize];
        for (t, tab) in (0..).zip(tables) {
            for (r, o) in (0..).zip(&tab.objects) {
                fragments[next[o.index()] as usize] = (t, r);
                next[o.index()] += 1;
            }
        }
        self.fragment_start = start;
        self.fragments = fragments;

        let mut start = vec![0; n + 1];
        each_reference(tables, |_, _, _, to| start[to.index() + 1] += 1);
        sum(&mut start);
        let mut next = start.clone();
        // the filler is overwritten: there are as many references as places
        let filler = self
            .profiles
            .ends()
            .next()
            .map(|e| (e.id(), ObjectId::NONE));
        let mut refs = filler.map_or_else(Vec::new, |f| vec![f; start[n] as usize]);
        each_reference(tables, |_, from, end, to| {
            refs[next[to.index()] as usize] = (end, from);
            next[to.index()] += 1;
        });
        // sort each group and drop pairs that several instances repeat
        let mut kept = 0;
        for o in 0..n {
            let (a, b) = (start[o] as usize, start[o + 1] as usize);
            refs[a..b].sort_unstable();
            start[o] = kept as u32;
            let mut last = None;
            for i in a..b {
                // `kept <= i`, so nothing is overwritten before it is read
                let x = refs[i];
                if last != Some(x) {
                    refs[kept] = x;
                    kept += 1;
                    last = Some(x);
                }
            }
        }
        start[n] = kept as u32;
        refs.truncate(kept);
        refs.shrink_to_fit();
        self.referrer_start = start;
        self.referrers = refs;
    }

    pub(crate) fn fragments_of(&self, o: ObjectId) -> &[(u32, u32)] {
        match lookup(&self.new_fragments, o) {
            Some(v) => v,
            None => part(&self.fragment_start, &self.fragments, o),
        }
    }
    pub(crate) fn referrers_of(&self, o: ObjectId) -> &[(EndId, ObjectId)] {
        match lookup(&self.new_referrers, o) {
            Some(v) => v,
            None => part(&self.referrer_start, &self.referrers, o),
        }
    }
    pub(crate) fn fragments_mut(&mut self, o: ObjectId) -> &mut Vec<(u32, u32)> {
        let (start, all) = (&self.fragment_start, &self.fragments);
        let old = || part(start, all, o).to_vec();
        self.new_fragments.entry(o).or_insert_with(old)
    }
    pub(crate) fn referrers_mut(&mut self, o: ObjectId) -> &mut Vec<(EndId, ObjectId)> {
        let (start, all) = (&self.referrer_start, &self.referrers);
        let old = || part(start, all, o).to_vec();
        self.new_referrers.entry(o).or_insert_with(old)
    }
    /// Says that the fragment of `o` in `table` is now at `row`.
    pub(crate) fn move_fragment(&mut self, o: ObjectId, table: u32, row: u32) {
        let fragments = match self.new_fragments.get_mut(&o) {
            Some(v) => v.as_mut_slice(),
            None => {
                let range = range(&self.fragment_start, o);
                &mut self.fragments[range]
            }
        };
        for f in fragments.iter_mut().filter(|f| f.0 == table) {
            f.1 = row;
        }
    }
    /// Makes room for a table at `at`.
    pub(crate) fn shift_tables(&mut self, at: u32) {
        let edited = self.new_fragments.values_mut().flatten();
        for f in self.fragments.iter_mut().chain(edited) {
            f.0 += u32::from(f.0 >= at);
        }
    }
    /// Whether nothing is left of the object but its id.
    fn is_gone(&self, o: ObjectId) -> bool {
        self.forgotten.contains(&o)
            && self.fragments_of(o).is_empty()
            && self.referrers_of(o).is_empty()
    }
    /// Whether class `a` is `b` or a subclass of it.
    pub(crate) fn is_a(&self, a: ClassId, b: ClassId) -> bool {
        self.profiles.class(a).is_a(b)
    }
    fn ids(&self) -> impl Iterator<Item = ObjectId> + use<> {
        (0..self.core.ids.len() as u32).map(ObjectId)
    }
}

/// Calls `f(table, from, end, to)` for each reference as written.
pub(crate) fn each_reference(tables: &[Tab], mut f: impl FnMut(&Tab, ObjectId, EndId, ObjectId)) {
    for t in tables {
        for c in &t.cols {
            let (PropertyId::End(end), Values::Object(v)) = (c.property, &c.values) else {
                continue;
            };
            for (r, to) in v
                .iter()
                .enumerate()
                .filter(|(_, to)| **to != ObjectId::NONE)
            {
                f(t, t.objects[r], end, *to);
            }
            for (r, x) in &c.extra {
                if let Cell::Object(to) = x {
                    f(t, t.objects[*r as usize], end, *to);
                }
            }
        }
    }
}

impl Dataset {
    /// The profile set the dataset is bound to.
    pub fn profile_set(&self) -> &Arc<ProfileSet> {
        &self.profiles
    }

    // --- objects

    /// Finds an object. `_x`, `#_x`, `urn:uuid:x`, `urn:uuid:_x` and `http://base#_x` all name the
    /// same object. UUIDs in upper case are other objects than in lower case.
    ///
    /// Also finds objects that are only referenced; see [`Object::is_resolved`].
    pub fn object(&self, iri: &str) -> Option<Object<'_>> {
        let id = self.core.ids.find(iri).filter(|id| !self.is_gone(*id))?;
        Some(Object { ds: self, id })
    }
    /// What the profile set describes and the dataset has as an object, too: the Network Codes refer to properties.
    pub fn objects_of_profiles(&self) -> Vec<(Described, ObjectId)> {
        let mut known = self
            .of_profiles
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // objects are never taken out of the list, so it is the same as long as it has as many
        let count = self.object_count();
        let all = match &*known {
            Some((n, all)) if *n == count => all.clone(),
            _ => {
                let all = self.find_objects_of_profiles();
                known.insert((count, all)).1.clone()
            }
        };
        drop(known);
        let there = all.iter().filter(|(_, o)| !self.is_gone(*o));
        there.copied().collect()
    }
    fn find_objects_of_profiles(&self) -> OfProfiles {
        use Described as D;
        let set = &*self.profiles;
        let classes = set.classes().map(|c| (D::Class(c.id()), c.iri()));
        let attributes = set.attributes();
        let attributes = attributes.map(|a| (PropertyId::Attribute(a.id()), a.iri()));
        let ends = set.ends().map(|e| (PropertyId::End(e.id()), e.iri()));
        let properties = attributes.chain(ends).map(|(p, i)| (D::Property(p), i));
        let literals = set.enumerations().flat_map(|e| e.literals());
        let literals = literals.map(|l| (D::Literal(l.id()), l.iri()));
        let all = classes.chain(properties).chain(literals);
        all.filter_map(|(d, iri)| Some((d, self.core.ids.find(iri)?)))
            .collect()
    }
    /// The object with this id.
    ///
    /// # Panics
    /// If the id comes from another dataset and is out of range.
    pub fn object_by_id(&self, id: ObjectId) -> Object<'_> {
        assert!(
            id.index() < self.object_count(),
            "{id:?} is not from this dataset"
        );
        Object { ds: self, id }
    }
    /// Objects of a class and its subclasses, each once, in load order.
    pub fn objects_of(&self, class: ClassId) -> impl Iterator<Item = Object<'_>> {
        // an object comes at its first fragment with a matching class
        let matches = move |t: u32| {
            self.core.tables[t as usize]
                .class
                .is_some_and(|c| self.is_a(c, class))
        };
        self.tables_of(class).flat_map(move |t| {
            (0..).zip(t.objects()).filter_map(move |(r, o)| {
                let first = self.fragments_of(*o).iter().find(|f| matches(f.0))?;
                (*first == (t.at, r)).then_some(Object { ds: self, id: *o })
            })
        })
    }
    /// All resolved objects, including those whose class is not in the profile set.
    pub fn objects(&self) -> impl Iterator<Item = Object<'_>> {
        self.ids()
            .map(|id| Object { ds: self, id })
            .filter(|o| o.is_resolved())
    }
    /// Number of ids in use, including unresolved and deleted objects.
    pub fn object_count(&self) -> usize {
        self.core.ids.len()
    }

    // --- bulk access

    /// All tables, by instance then class. Objects whose class is not in the profile set are in no
    /// table; [`objects`](Self::objects) has them.
    pub fn tables(&self) -> impl Iterator<Item = Table<'_>> {
        let used = (0..).zip(&self.core.tables).filter(|(_, t)| t.rows > 0);
        used.filter_map(|(at, tab)| {
            Some(Table {
                ds: self,
                at,
                tab,
                class: tab.class?,
            })
        })
    }
    /// Tables of a class and its subclasses, in all instances.
    pub fn tables_of(&self, class: ClassId) -> impl Iterator<Item = Table<'_>> {
        self.tables().filter(move |t| self.is_a(t.class, class))
    }

    // --- instances

    /// Instances in load order, without those removed.
    pub fn instances(&self) -> impl ExactSizeIterator<Item = Instance<'_>> {
        let all = (0..self.instances.len() as u32).map(InstanceId);
        let ids: Vec<_> = all.filter(|i| !self.is_removed(*i)).collect();
        ids.into_iter().map(|id| Instance { ds: self, id })
    }
    /// The id that the next instance will have. Ids are not used again after
    /// [`Transaction::remove_instance`], so this can be more than the number of instances.
    pub fn next_instance(&self) -> InstanceId {
        InstanceId(self.instances.len() as u32)
    }
    /// Whether the instance is no longer in the dataset: it was removed, or its addition was undone.
    pub fn is_removed(&self, id: InstanceId) -> bool {
        let data = self.instances.get(id.index());
        data.is_none_or(|i| i.state.removed)
    }
    /// The instance with this id. One that was [removed](Transaction::remove_instance) still has its name
    /// and header, but describes nothing.
    ///
    /// # Panics
    /// If the id comes from another dataset and is out of range.
    pub fn instance(&self, id: InstanceId) -> Instance<'_> {
        assert!(
            id.index() < self.instances.len(),
            "{id:?} is not from this dataset"
        );
        Instance { ds: self, id }
    }

    // --- checks

    /// Objects that are referenced but not described by any instance, for example because the boundary
    /// is missing. [`Object::referrers`] tells who needs them.
    pub fn unresolved(&self) -> impl Iterator<Item = Object<'_>> {
        self.ids()
            .map(|id| Object { ds: self, id })
            .filter(|o| !o.is_resolved() && !self.is_gone(o.id))
    }
    /// Objects that instances add to, but none defines, for example because the EQ is not loaded.
    pub fn undefined(&self) -> impl Iterator<Item = Object<'_>> {
        self.objects().filter(|o| !o.is_defined())
    }
    /// Values on which instances disagree. Scans the whole dataset.
    pub fn conflicts(&self) -> impl Iterator<Item = Conflict<'_>> {
        self.ids()
            .flat_map(|id| Object { ds: self, id }.conflicts())
    }

    // --- changes

    /// An id for an object that does not exist yet, so that a binding can give it out before the change
    /// that creates the object. Without `iri` a new random UUID. Until then the object is neither listed
    /// nor found by IRI.
    pub fn reserve(&mut self, iri: Option<&str>) -> Result<ObjectId, crate::EditError> {
        let iri = match iri {
            Some(i) => i.to_owned(),
            None => crate::edit::new_uuid()?,
        };
        crate::edit::check_iri(&iri)?;
        let known = self.core.ids.find(&iri);
        let id = self.core.ids.intern(&iri);
        if known.is_none() {
            self.forgotten.insert(id);
        }
        Ok(id)
    }
    /// What deleting these objects would do. Changes nothing. Objects that no instance describes are
    /// skipped.
    ///
    /// [`Transaction::delete`] does exactly this.
    pub fn deletion(&self, objects: &[ObjectId], mode: DeleteMode) -> Deletion {
        crate::edit::plan(self, objects, mode)
    }
    /// Starts a group of changes. They are undone unless [`Transaction::commit`] succeeds.
    pub fn edit(&mut self) -> Transaction<'_> {
        Transaction::new(self)
    }
}

/// What the reader knows about an instance before its objects.
#[derive(Clone, Default, Debug)]
pub struct InstanceInfo {
    /// File name, or any name that helps in messages.
    pub name: String,
    /// IRI of the model, from the header.
    pub model: Option<String>,
    /// IRIs that the model had before in this dataset, oldest first. Only the binary format keeps them.
    pub earlier: Vec<String>,
    /// IRIs of the difference models that changed it together with other instances. Only the binary
    /// format keeps them.
    pub shared: Vec<String>,
    /// Profiles from the header. An instance can have several.
    pub profiles: Vec<ProfileId>,
    /// `xmlns` declarations in source order: prefix, namespace.
    pub prefixes: Vec<(String, String)>,
    /// Namespaces the file wrote for others of the profile set: as written, as in the profile set.
    /// The store holds the IRIs of the profile set; writing the file again uses the first namespace.
    pub aliases: Vec<(String, String)>,
    /// `xml:base`, if present.
    pub base: Option<String>,
    /// Whether references are written `urn:uuid:x`, not `#_x`. A writer has to keep the form, or
    /// plain RDF tools no longer find the target.
    pub urn_references: bool,
}

/// One instance of a dataset.
#[derive(Clone, Copy)]
pub struct Instance<'d> {
    pub(crate) ds: &'d Dataset,
    pub(crate) id: InstanceId,
}

impl fmt::Debug for Instance<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Instance({}, {:?})", self.id.0, self.info().name)
    }
}

impl<'d> Instance<'d> {
    /// Id in the dataset.
    pub fn id(self) -> InstanceId {
        self.id
    }
    /// What the reader gave.
    pub fn info(self) -> &'d InstanceInfo {
        &self.ds.instances[self.id.index()].info
    }
    /// Whether anything in it, or its header, changed since it was read or last written.
    pub fn is_changed(self) -> bool {
        self.ds.instances[self.id.index()].state.changed
    }
    /// Whether its model id was read from a file or written to one. Not for a new instance yet.
    pub fn is_published(self) -> bool {
        self.ds.instances[self.id.index()].state.published
    }
    /// Profiles of the instance.
    pub fn profiles(self) -> impl Iterator<Item = Profile<'d>> {
        self.info()
            .profiles
            .iter()
            .map(move |p| self.ds.profiles.profile(*p))
    }
    /// Header properties, uninterpreted. `cimhare-io` gives them a typed form.
    pub fn header(self) -> impl Iterator<Item = Statement<'d>> {
        self.ds.instances[self.id.index()]
            .header
            .iter()
            .map(move |s| self.ds.statement(s))
    }
    /// Everything the instance describes, including objects whose class is not in the profile set.
    /// Grouped by class, in source order within a class.
    pub fn fragments(self) -> impl Iterator<Item = Fragment<'d>> {
        let ds = self.ds;
        (0..)
            .zip(&ds.core.tables)
            .filter(move |(_, t)| t.instance == self.id.0)
            .flat_map(move |(table, t)| (0..t.rows).map(move |row| Fragment { ds, table, row }))
    }
    /// Tables of this instance, by class.
    pub fn tables(self) -> impl Iterator<Item = Table<'d>> {
        self.ds
            .tables()
            .filter(move |t| t.tab.instance == self.id.0)
    }
}
