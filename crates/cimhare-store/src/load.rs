// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
use crate::core::{Cell, Core, Stmt, Tab, parse};
use crate::dataset::{InstanceData, each_reference};
use crate::{Dataset, InstanceId, InstanceInfo, Journal, Object, ObjectId, StatementValue};
use cimhare_meta::{AttrId, Class, ClassId, Datatype, EndId, ProfileSet, PropertyId};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

/// Builds a [`Dataset`] from several instances, possibly in parallel.
///
/// Each thread fills its own [`InstanceBuilder`] without locks. [`add`](Self::add) merges them, and
/// [`finish`](Self::finish) builds the inverse associations.
///
/// ```no_run
/// # use cimhare_store::*; use std::sync::Arc;
/// # fn f(profiles: Arc<cimhare_meta::ProfileSet>, infos: Vec<InstanceInfo>) {
/// let mut loader = Loader::new(Arc::clone(&profiles));
/// let builders: Vec<_> = std::thread::scope(|s| {
///     let read = |info| { let p = Arc::clone(&profiles); s.spawn(move || InstanceBuilder::new(p, info)) };
///     let threads: Vec<_> = infos.into_iter().map(read).collect();
///     threads.into_iter().filter_map(|t| t.join().ok()).collect()
/// });
/// for b in builders {
///     loader.add(b); // order of `add` is the load order, whichever thread ends first
/// }
/// let (dataset, problems) = loader.finish();
/// # }
/// ```
#[derive(Debug)]
pub struct Loader {
    profiles: Arc<ProfileSet>,
    base: Option<Dataset>,
    parts: Vec<InstanceBuilder>,
}

impl Loader {
    /// Starts an empty dataset.
    pub fn new(profiles: Arc<ProfileSet>) -> Self {
        Loader {
            profiles,
            base: None,
            parts: vec![],
        }
    }
    /// Continues an existing dataset, for example to add SV to a loaded grid. Ids stay valid.
    pub fn extend(dataset: Dataset) -> Self {
        Loader {
            profiles: Arc::clone(&dataset.profiles),
            base: Some(dataset),
            parts: vec![],
        }
    }
    /// Adds an instance.
    ///
    /// # Panics
    /// If the builder was made with another `Arc<ProfileSet>`.
    pub fn add(&mut self, instance: InstanceBuilder) -> InstanceId {
        assert!(
            Arc::ptr_eq(&self.profiles, &instance.profiles),
            "{:?} is for another profile set",
            instance.info.name
        );
        let before = self.base.as_ref().map_or(0, |d| d.instances.len());
        self.parts.push(instance);
        InstanceId((before + self.parts.len() - 1) as u32)
    }
    /// Builds the inverse associations. Unresolved references are not problems here; see
    /// [`Dataset::unresolved`]. After [`extend`](Self::extend), only problems that involve a new
    /// instance are returned.
    ///
    /// # Panics
    /// If the model has more than 4 GiB of distinct text or 2^32 objects.
    pub fn finish(self) -> (Dataset, Vec<Problem>) {
        // existing tables keep their places, so the journal can still undo
        let (mut core, mut instances, forgotten, journal) = match self.base {
            Some(d) => (d.core, d.instances, d.forgotten, d.journal),
            None => (
                Core::default(),
                vec![],
                hashbrown::HashSet::new(),
                Journal::default(),
            ),
        };
        let first_new = instances.len();
        // the biggest part first: what is already in place needs no translation
        let mut parts: Vec<_> = self.parts.into_iter().enumerate().collect();
        let biggest = parts
            .iter()
            .max_by_key(|(_, p)| p.core.ids.len())
            .map(|p| p.0);
        parts.sort_by_key(|(i, _)| (Some(*i) != biggest, *i));
        let mut new: Vec<(usize, InstanceData)> = vec![];
        for (i, mut p) in parts {
            let (header, info) = (std::mem::take(&mut p.header), std::mem::take(&mut p.info));
            let header = core.merge(p.into_core(), (first_new + i) as u32, header);
            new.push((
                i,
                InstanceData {
                    info,
                    header,
                    state: crate::dataset::FileState::READ,
                },
            ));
        }
        new.sort_by_key(|n| n.0);
        instances.extend(new.into_iter().map(|n| n.1));
        let dataset = Dataset::new(self.profiles, core, instances, forgotten, journal);
        let problems = problems(&dataset, first_new as u32);
        (dataset, problems)
    }
}

/// Position of an object in an [`InstanceBuilder`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RowId {
    table: u32,
    row: u32,
    compound: bool,
}

/// How a file writes the identifier of an object. Kept so that the file can be written back.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Spelling {
    /// `rdf:ID="_x"`.
    Id,
    /// `rdf:about="#_x"`.
    AboutFragment,
    /// `rdf:about="urn:uuid:x"`.
    AboutUrn,
    /// `rdf:about` with another IRI.
    AboutIri,
}

/// Collects one instance. It is `Send` and independent of the [`Loader`] while being filled.
///
/// Readers resolve element names to ids through the profile set, then push values here.
pub struct InstanceBuilder {
    profiles: Arc<ProfileSet>,
    info: InstanceInfo,
    header: Vec<Stmt>,
    core: Core,
    tables: HashMap<ClassId, u32>,
    unknown_tables: HashMap<u32, u32>,
    compound_tables: HashMap<ClassId, u32>,
    /// Last fragment of each object, by object id.
    last: Vec<Option<(u32, u32)>>,
    /// Earlier fragments of the few objects that have several classes here: (object, table) to row.
    earlier: HashMap<(ObjectId, u32), u32>,
    /// Where the last value was put, if there can be others.
    several: Option<(RowId, PropertyId)>,
}

impl fmt::Debug for InstanceBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InstanceBuilder")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

impl InstanceBuilder {
    fn tab(core: &mut Core, row: RowId) -> &mut Tab {
        let tables = if row.compound {
            &mut core.compounds
        } else {
            &mut core.tables
        };
        &mut tables[row.table as usize]
    }
    fn push(&mut self, row: RowId, property: PropertyId, cell: Cell) -> bool {
        let col = Self::tab(&mut self.core, row).col_mut(property, &self.profiles);
        let first = col.push(row.row, cell);
        // nearly always false
        let several = col.extra.last().is_some_and(|e| e.0 == row.row);
        self.several = several.then_some((row, property));
        first
    }
    fn fragment(&mut self, object: ObjectId, spelling: Spelling, table: u32) -> RowId {
        if self.last.len() <= object.index() {
            self.last.resize(object.index() + 1, None);
        }
        if let Some((t, r)) = self.last[object.index()] {
            let known = if t == table {
                Some(r)
            } else {
                self.earlier.get(&(object, table)).copied()
            };
            if let Some(row) = known {
                return RowId {
                    table,
                    row,
                    compound: false,
                };
            }
            self.earlier.insert((object, t), r);
        }
        let t = &mut self.core.tables[table as usize];
        let row = t.add_row();
        t.objects.push(object);
        t.spelling.push(spelling);
        self.last[object.index()] = Some((table, row));
        RowId {
            table,
            row,
            compound: false,
        }
    }
    pub(crate) fn profile_set(&self) -> &Arc<ProfileSet> {
        &self.profiles
    }
    /// The finished tables.
    pub(crate) fn into_core(self) -> Core {
        let mut core = self.core;
        let all = core.tables.iter_mut().chain(&mut core.compounds);
        all.for_each(Tab::finish);
        core
    }
    /// Starts an instance.
    pub fn new(profiles: Arc<ProfileSet>, info: InstanceInfo) -> Self {
        InstanceBuilder {
            profiles,
            info,
            header: vec![],
            core: Core::default(),
            tables: HashMap::new(),
            unknown_tables: HashMap::new(),
            compound_tables: HashMap::new(),
            last: vec![],
            earlier: HashMap::new(),
            several: None,
        }
    }
    /// What was given to [`new`](Self::new), to add what is only known while reading.
    pub fn info_mut(&mut self) -> &mut InstanceInfo {
        &mut self.info
    }
    /// Adds a header property.
    pub fn header(&mut self, predicate: &str, value: StatementValue<'_>) {
        let s = self.core.statement(predicate, &value);
        self.header.push(s);
    }
    /// Id for use in [`StatementValue::Object`] and [`reference`](Self::reference). Valid only in
    /// this builder; the loader translates it.
    pub fn intern(&mut self, iri: &str) -> ObjectId {
        self.core.ids.intern(iri)
    }

    /// Whether the last value was one of several for its property, of which there are more than all profiles of the
    /// instance allow; or all profiles, if none of its own has the property. Gives how many are allowed. The same value
    /// twice counts once.
    pub fn too_many(&self) -> Option<u32> {
        let (row, property) = self.several?;
        let of = |own: bool| {
            let profiles = self.profiles.profiles();
            let used = profiles.filter(|p| !own || self.info.profiles.contains(&p.id()));
            let all: Vec<_> = used.filter_map(|p| p.multiplicity(property)).collect();
            all
        };
        let mut all = of(true);
        if all.is_empty() {
            all = of(false);
        }
        // `None` is no limit
        let limits: Option<Vec<u32>> = all.iter().map(|m| m.max).collect();
        let most = limits?.into_iter().max()?;
        let tables = match row.compound {
            true => &self.core.compounds,
            false => &self.core.tables,
        };
        let col = tables[row.table as usize].col(property)?;
        (col.count_last(row.row) > most as usize).then_some(most)
    }
    /// The identifier of the object in a row; empty for a compound.
    pub fn iri_of(&self, row: RowId) -> String {
        match row.compound {
            true => String::new(),
            false => {
                let object = self.core.tables[row.table as usize].objects[row.row as usize];
                self.core.ids.iri(object)
            }
        }
    }

    /// Starts an object, or continues it if this instance already has it with the same class.
    pub fn object(&mut self, iri: &str, spelling: Spelling, class: ClassId) -> RowId {
        let object = self.intern(iri);
        let tables = &mut self.core.tables;
        let table = *self.tables.entry(class).or_insert_with(|| {
            tables.push(Tab::new(Some(class), 0));
            (tables.len() - 1) as u32
        });
        self.fragment(object, spelling, table)
    }
    /// Starts an object whose class the profile set does not have. Its properties can still be
    /// declared ones.
    pub fn unknown_object(&mut self, iri: &str, spelling: Spelling, class_iri: &str) -> RowId {
        let object = self.intern(iri);
        let class = self.core.strings.add(class_iri);
        let tables = &mut self.core.tables;
        let table = *self.unknown_tables.entry(class).or_insert_with(|| {
            tables.push(Tab::new(None, class));
            (tables.len() - 1) as u32
        });
        self.fragment(object, spelling, table)
    }

    /// Adds a value, parsed according to the datatype of the attribute. Enumeration values are
    /// full IRIs. Returns `false` if the text is not valid; it is then kept as
    /// [`Value::Invalid`](crate::Value::Invalid), and the reader can report it with a line number.
    ///
    /// An attribute that does not belong to the class is accepted.
    pub fn attribute(&mut self, row: RowId, attribute: AttrId, text: &str) -> bool {
        let datatype = self.profiles.attribute(attribute).datatype();
        let (cell, odd) = parse(text, datatype, &self.profiles, &mut self.core.strings);
        let property = PropertyId::Attribute(attribute);
        if self.push(row, property, cell) && odd {
            let text = self.core.strings.add(text);
            Self::tab(&mut self.core, row)
                .col_mut(property, &self.profiles)
                .source
                .push((row.row, text));
        }
        !matches!(cell, Cell::Invalid(_))
    }
    /// Adds text with a language tag.
    pub fn lang_text(&mut self, row: RowId, attribute: AttrId, text: &str, language: &str) {
        let cell = Cell::Lang(self.core.strings.add(text), self.core.strings.add(language));
        self.push(row, PropertyId::Attribute(attribute), cell);
    }
    /// Starts a compound value and returns a row for its attributes. If the datatype of the
    /// attribute is not a compound, the value is kept with whatever is put in the row.
    pub fn compound(&mut self, row: RowId, attribute: AttrId) -> RowId {
        let class = match self.profiles.attribute(attribute).datatype() {
            Datatype::Compound(c) => Some(c),
            _ => None,
        };
        let compounds = &mut self.core.compounds;
        let mut add = || {
            compounds.push(Tab::new(class, 0));
            (compounds.len() - 1) as u32
        };
        let table = match class {
            Some(c) => *self.compound_tables.entry(c).or_insert_with(add),
            None => add(),
        };
        let new = self.core.compounds[table as usize].add_row();
        self.push(
            row,
            PropertyId::Attribute(attribute),
            Cell::Compound { table, row: new },
        );
        RowId {
            table,
            row: new,
            compound: true,
        }
    }
    /// Adds a reference. Either end is accepted. A compound cannot refer to objects; in a compound
    /// row the reference is kept as undeclared.
    pub fn reference(&mut self, row: RowId, end: EndId, target: ObjectId) {
        if row.compound {
            let iri = self.profiles.end(end).iri().to_owned();
            self.undeclared(row, &iri, StatementValue::Object(target));
        } else {
            self.push(row, PropertyId::End(end), Cell::Object(target));
        }
    }
    /// Adds a property that the profile set does not declare.
    pub fn undeclared(&mut self, row: RowId, predicate: &str, value: StatementValue<'_>) {
        let s = self.core.statement(predicate, &value);
        Self::tab(&mut self.core, row).undeclared.push((row.row, s));
    }
}

/// Something in the input that only shows when instances are put together.
#[derive(Clone, Debug)]
pub struct Problem {
    /// What it is.
    pub kind: ProblemKind,
    /// The object.
    pub object: ObjectId,
    /// Where it was seen.
    pub instance: InstanceId,
    /// Explanation for the user.
    pub message: String,
}

/// Kinds of [`Problem`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum ProblemKind {
    /// Two instances give classes that are not related by inheritance.
    ClassMismatch,
    /// Two instances define the same object with `rdf:ID`.
    DefinedTwice,
    /// The target of a reference cannot have the class that the association requires. Not reported if
    /// the class of the target is only known roughly: SSH calls many objects just `Equipment`.
    WrongTargetClass,
}

fn problems(ds: &Dataset, first_new: u32) -> Vec<Problem> {
    let mut found = vec![];
    let object = |id| Object { ds, id };
    // class of each object, or `None` if unresolved or unknown; and whether it has a new fragment
    let mut classes: Vec<(Option<Class<'_>>, bool)> = Vec::with_capacity(ds.object_count());
    for o in (0..ds.object_count() as u32).map(ObjectId) {
        let fragments = ds.fragments_of(o);
        let best = object(o).class();
        let new = fragments
            .iter()
            .any(|f| ds.core.tables[f.0 as usize].instance >= first_new);
        classes.push((best, new));
        if !new || fragments.len() < 2 {
            continue;
        }
        let mut ids = HashSet::new();
        for f in object(o).fragments() {
            let instance = f.instance().id();
            let problem = |kind, message| Problem {
                kind,
                object: o,
                instance,
                message,
            };
            if let (Some(c), Some(best)) = (f.class(), best)
                && !best.is_a(c.id())
            {
                let m = format!(
                    "{} is a {} here, but a {} elsewhere",
                    object(o).iri(),
                    c.iri(),
                    best.iri()
                );
                found.push(problem(ProblemKind::ClassMismatch, m));
            }
            if f.spelling() == Spelling::Id && ids.insert(instance) && ids.len() > 1 {
                let m = format!(
                    "{} is already defined with rdf:ID in another instance",
                    object(o).iri()
                );
                found.push(problem(ProblemKind::DefinedTwice, m));
            }
        }
    }
    each_reference(&ds.core.tables, |t, from, end, to| {
        let (Some(class), new) = classes[to.index()] else {
            return;
        };
        let end = ds.profiles.end(end);
        if (new || t.instance >= first_new)
            && !class.is_a(end.target_class().id())
            && !end.target_class().is_a(class.id())
        {
            let message = format!(
                "{} of {} refers to {}, which is a {} and not a {}",
                end.iri(),
                object(from).iri(),
                object(to).iri(),
                class.iri(),
                end.target_class().iri()
            );
            found.push(Problem {
                kind: ProblemKind::WrongTargetClass,
                object: from,
                instance: InstanceId(t.instance),
                message,
            });
        }
    });
    found
}
