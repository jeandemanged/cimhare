// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
use crate::change::Log;
use crate::core::{Cell, RowCells};
use crate::{
    Dataset, Fragment, InstanceId, InstanceInfo, Object, ObjectId, Spelling, StatementValue, Value,
};
use cimhare_meta::{
    AttrId, ClassId, ClassUsage, Datatype, EndId, Multiplicity, Primitive, ProfileId, PropertyId,
};
use std::collections::HashSet;

/// A group of changes. Dropping it without a successful [`commit`](Self::commit) undoes them.
///
/// Every change sees the earlier ones of the group.
///
/// Where a change goes: a new value or link replaces the old one in every instance that has it. If
/// there is none, it goes to the instance whose profile owns the property and that describes the
/// object. If no such instance describes the object, but exactly one has the profile, the object is
/// added to it. If several instances are possible, the change is refused; the functions that end in
/// `_in` name one.
#[derive(Debug)]
pub struct Transaction<'d> {
    pub(crate) ds: &'d mut Dataset,
    pub(crate) log: Log,
    deleted: Vec<ObjectId>,
    /// Mandatory links that were removed. They must be replaced before the end.
    removed: Vec<(ObjectId, EndId)>,
    /// Number of instances at the start.
    instances: usize,
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        self.ds.roll_back(&mut self.log);
    }
}

/// A new value of an attribute. The text is not interned before all is checked.
enum New {
    Cell(Cell),
    Text(String),
    LangText(String, String),
}

/// Where a value goes.
#[derive(Clone, Copy)]
pub(crate) enum Place {
    Row((u32, u32)),
    /// The instance does not describe the object yet.
    New(InstanceId),
}

/// What happens to objects that need the deleted one, because they refer to it with a mandatory
/// association.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeleteMode {
    /// They refuse the deletion.
    Refuse,
    /// They are deleted too, and so on.
    Cascade,
}

/// A reference as an instance writes it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Link {
    /// The object that refers.
    pub object: ObjectId,
    /// An end of `object`.
    pub end: EndId,
    /// The object it refers to.
    pub target: ObjectId,
}

/// What a deletion does, or would do.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Deletion {
    /// The deleted objects: those asked for, then the cascade.
    pub objects: Vec<ObjectId>,
    /// Optional references to them from objects that stay. They are removed.
    pub unlinked: Vec<Link>,
    /// Mandatory references to them from objects that stay. If there are any, the deletion is refused.
    /// Empty with [`DeleteMode::Cascade`].
    pub needed_by: Vec<Link>,
}

/// Multiplicities of a property in the profiles of an instance, or in all profiles if the header of the
/// instance names none.
fn is_mandatory(ds: &Dataset, instance: u32, property: PropertyId) -> bool {
    let of = &ds.instances[instance as usize].info.profiles;
    let profiles = ds.profiles.profiles();
    let mut used = profiles.filter(|p| of.is_empty() || of.contains(&p.id()));
    used.any(|p| {
        p.multiplicity(property)
            .is_some_and(Multiplicity::is_mandatory)
    })
}
/// Whether all profiles that have the property allow only one value.
pub(crate) fn is_single(ds: &Dataset, property: PropertyId) -> bool {
    let profiles = ds.profiles.profiles();
    let mut all = profiles.filter_map(|p| p.multiplicity(property));
    let first = all.next();
    first.is_some_and(|m| m.max == Some(1)) && all.all(|m| m.max == Some(1))
}

/// Finds out what a deletion does.
pub(crate) fn plan(ds: &Dataset, objects: &[ObjectId], mode: DeleteMode) -> Deletion {
    let mut gone = HashSet::new();
    let given = objects.iter().copied();
    let mut d = Deletion {
        objects: given
            .filter(|o| ds.object_by_id(*o).is_resolved() && gone.insert(*o))
            .collect(),
        ..Deletion::default()
    };
    let mut next = 0;
    while let Some(&target) = d.objects.get(next) {
        next += 1;
        for &(end, object) in ds.referrers_of(target) {
            if gone.contains(&object) {
                continue;
            }
            // another target can be enough
            let needs = ds.refers(object, end, target).any(|f| {
                let instance = ds.core.tables[f.0 as usize].instance;
                is_mandatory(ds, instance, PropertyId::End(end))
                    && !ds.references(f, end).any(|o| !gone.contains(&o))
            });
            let link = Link {
                object,
                end,
                target,
            };
            match (needs, mode) {
                (false, _) => d.unlinked.push(link),
                (true, DeleteMode::Refuse) => d.needed_by.push(link),
                (true, DeleteMode::Cascade) => {
                    gone.insert(object);
                    d.objects.push(object);
                }
            }
        }
    }
    // what refers can itself have been deleted later
    d.unlinked.retain(|l| !gone.contains(&l.object));
    d
}

impl<'d> Transaction<'d> {
    pub(crate) fn new(ds: &'d mut Dataset) -> Self {
        Transaction {
            log: Log::default(),
            deleted: vec![],
            removed: vec![],
            instances: ds.instances.len(),
            ds,
        }
    }
    /// The dataset with the changes made so far.
    pub fn dataset(&mut self) -> &Dataset {
        self.ds.remove_dead(&mut self.log);
        self.ds
    }

    // --- where

    fn with_value(&self, object: ObjectId, property: PropertyId) -> Vec<Place> {
        let has = |f: &Fragment<'_>| f.cells(property).next().is_some();
        let fragments = self.ds.object_by_id(object).fragments().filter(has);
        fragments.map(|f| Place::Row((f.table, f.row))).collect()
    }
    /// Whether a place is a row of an instance.
    fn is_in(&self, place: &Place, instance: InstanceId) -> bool {
        match place {
            Place::Row(f) => self.ds.core.tables[f.0 as usize].instance == instance.0,
            Place::New(_) => false,
        }
    }
    /// The fragment to write to: one that has the property, or else the one with the most specific
    /// class (an instance rarely describes an object with two classes).
    pub(crate) fn place_in(
        &self,
        instance: InstanceId,
        object: ObjectId,
        property: PropertyId,
    ) -> Vec<Place> {
        let mut places = self.with_value(object, property);
        places.retain(|p| self.is_in(p, instance));
        if !places.is_empty() {
            return places;
        }
        let depth = |f: &Fragment<'_>| f.class().map_or(0, |c| 1 + c.ancestors().count());
        let o = self.ds.object_by_id(object);
        let fragments = o.fragments().filter(|f| f.instance().id() == instance);
        vec![match fragments.max_by_key(depth) {
            Some(f) => Place::Row((f.table, f.row)),
            None => Place::New(instance),
        }]
    }
    /// Where a property goes that has no value yet.
    fn choose(&self, object: ObjectId, property: PropertyId) -> Result<Vec<Place>, EditError> {
        let owners: Vec<_> = self.ds.profiles.owners(property).map(|p| p.id()).collect();
        let o = self.ds.object_by_id(object);
        let mut describing: Vec<_> = o.fragments().map(|f| f.instance().id()).collect();
        describing.dedup();
        let all = self.instances_with(&owners);
        let mut candidates: Vec<_> = all
            .iter()
            .copied()
            .filter(|i| describing.contains(i))
            .collect();
        if candidates.is_empty() {
            candidates = all;
        }
        match candidates[..] {
            [only] => Ok(self.place_in(only, object, property)),
            _ => Err(EditError::ChooseInstance {
                object: o.iri(),
                property: self.name(property),
                files: self.names(&candidates),
                candidates,
            }),
        }
    }
    fn names(&self, instances: &[InstanceId]) -> Vec<String> {
        let name = |i: &InstanceId| self.ds.instance(*i).info().name.clone();
        instances.iter().map(name).collect()
    }
    fn instances_with(&self, profiles: &[ProfileId]) -> Vec<InstanceId> {
        let has = |i: &InstanceId| {
            let of = &self.ds.instance(*i).info().profiles;
            of.iter().any(|p| profiles.contains(p))
        };
        self.ds.instances().map(|i| i.id()).filter(has).collect()
    }
    pub(crate) fn is_single(&self, property: PropertyId) -> bool {
        is_single(self.ds, property)
    }
    pub(crate) fn name(&self, property: PropertyId) -> String {
        match property {
            PropertyId::Attribute(a) => self.ds.profiles.attribute(a).iri().into(),
            PropertyId::End(e) => self.ds.profiles.end(e).iri().into(),
        }
    }
    /// Refuses new entries for an object that no instance defines.
    fn may_add(&self, object: ObjectId, places: &[Place]) -> Result<(), EditError> {
        let new = places.iter().any(|p| matches!(p, Place::New(_)));
        if !new || self.is_defined(object) {
            return Ok(());
        }
        Err(EditError::NotDefined(self.ds.object_by_id(object).iri()))
    }
    fn is_defined(&self, object: ObjectId) -> bool {
        self.ds.object_by_id(object).is_defined()
    }
    /// The row of a place, which is added if it is new.
    pub(crate) fn row(&mut self, object: ObjectId, place: Place) -> (u32, u32) {
        let instance = match place {
            Place::Row(row) => return row,
            Place::New(i) => i,
        };
        // the class that the profile uses for such objects; callers have checked that there is a class
        let o = self.ds.object_by_id(object);
        let usable = |c: &ClassId| {
            let here = self.ds.instance(instance);
            let mut all = here.profiles().filter_map(|p| p.class_usage(*c));
            all.any(|u| u != ClassUsage::Abstract)
        };
        let own = o.class().map(|c| c.id());
        let up = o.class().into_iter().flat_map(|c| c.ancestors());
        let class = own.into_iter().chain(up.map(|c| c.id())).find(usable);
        match class.or(own) {
            Some(class) => self.add(object, instance, class, false),
            None => unreachable!("an object without class was accepted"),
        }
    }
    /// Adds an entry. Only `define` gives `rdf:ID`.
    fn add(
        &mut self,
        object: ObjectId,
        instance: InstanceId,
        class: ClassId,
        define: bool,
    ) -> (u32, u32) {
        let here = self.ds.instance(instance);
        let defines = define && here.profiles().any(|p| p.defines(class));
        let iri = self.ds.object_by_id(object).iri();
        let is_uuid = iri.starts_with("urn:uuid:");
        let plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '.');
        let spelling = if is_uuid && here.info().urn_references {
            Spelling::AboutUrn
        } else if !is_uuid && iri.contains(':') {
            Spelling::AboutIri
        } else if defines && (is_uuid || iri.chars().all(plain)) {
            Spelling::Id
        } else {
            Spelling::AboutFragment
        };
        let key = (object, instance, class);
        self.ds.add_fragment(&mut self.log, key, spelling, defines)
    }

    // --- attributes

    /// Checks the value against the class of the object and the datatype of the attribute.
    fn check(
        &self,
        object: Object<'_>,
        attribute: AttrId,
        value: Value<'_>,
    ) -> Result<New, EditError> {
        let set = &self.ds.profiles;
        let a = set.attribute(attribute);
        let declared = |c: cimhare_meta::Class<'_>| c.all_attributes().any(|x| x.id() == attribute);
        if !object.class().is_some_and(declared) {
            return Err(EditError::NoSuchAttribute {
                object: object.iri(),
                attribute: a.iri().into(),
            });
        }
        Ok(match (a.datatype(), value) {
            (Datatype::Primitive(Primitive::Float | Primitive::Decimal), Value::Float(x)) => {
                New::Cell(Cell::Float(x))
            }
            (Datatype::Primitive(Primitive::Integer), Value::Integer(x)) => {
                New::Cell(Cell::Integer(x))
            }
            (Datatype::Primitive(Primitive::Boolean), Value::Boolean(x)) => {
                New::Cell(Cell::Boolean(x))
            }
            (Datatype::Enumeration(e), Value::Literal(l))
                if set.enumeration(e).literals().any(|x| x.id() == l) =>
            {
                New::Cell(Cell::Literal(l))
            }
            (Datatype::Primitive(Primitive::LangString), Value::LangText { text, language }) => {
                New::LangText(text.into(), language.into())
            }
            (
                Datatype::Primitive(
                    Primitive::Float
                    | Primitive::Decimal
                    | Primitive::Integer
                    | Primitive::Boolean
                    | Primitive::LangString,
                ),
                _,
            )
            | (Datatype::Enumeration(_) | Datatype::Compound(_), _) => {
                return Err(EditError::WrongType {
                    attribute: a.iri().into(),
                    message: format!("expected {:?}, got {value:?}", a.datatype()),
                });
            }
            (Datatype::Primitive(_), Value::Text(t)) => New::Text(t.into()),
            (Datatype::Primitive(p), _) => {
                return Err(EditError::WrongType {
                    attribute: a.iri().into(),
                    message: format!("expected {p:?}, got {value:?}"),
                });
            }
        })
    }
    fn put(
        &mut self,
        object: ObjectId,
        attribute: AttrId,
        value: Value<'_>,
        places: Vec<Place>,
    ) -> Result<(), EditError> {
        for place in places {
            let new = self.check(self.ds.object_by_id(object), attribute, value)?;
            self.may_add(object, &[place])?;
            let row = self.row(object, place);
            let strings = &mut self.ds.core.strings;
            let cell = match new {
                New::Cell(c) => c,
                New::Text(t) => Cell::Text(strings.add(&t)),
                New::LangText(t, l) => Cell::Lang(strings.add(&t), strings.add(&l)),
            };
            let property = PropertyId::Attribute(attribute);
            self.ds
                .write(&mut self.log, row, property, RowCells::one(cell));
        }
        Ok(())
    }
    /// Sets an attribute, replacing all its values.
    ///
    /// Compounds cannot be set yet. [`Value::Invalid`] is refused.
    pub fn set(
        &mut self,
        object: ObjectId,
        attribute: AttrId,
        value: Value<'_>,
    ) -> Result<(), EditError> {
        self.check(self.ds.object_by_id(object), attribute, value)?;
        let property = PropertyId::Attribute(attribute);
        let mut places = self.with_value(object, property);
        if places.is_empty() {
            places = self.choose(object, property)?;
        }
        self.put(object, attribute, value, places)
    }
    /// Sets an attribute in a given instance. The object is added to it if needed.
    pub fn set_in(
        &mut self,
        instance: InstanceId,
        object: ObjectId,
        attribute: AttrId,
        value: Value<'_>,
    ) -> Result<(), EditError> {
        self.check_here(instance)?;
        self.check(self.ds.object_by_id(object), attribute, value)?;
        let places = self.place_in(instance, object, PropertyId::Attribute(attribute));
        self.put(object, attribute, value, places)
    }
    /// Removes an attribute from all instances. Returns whether it had a value.
    pub fn unset(&mut self, object: ObjectId, attribute: AttrId) -> bool {
        let property = PropertyId::Attribute(attribute);
        let places = self.with_value(object, property);
        self.clear(object, property, &places)
    }
    /// Removes an attribute from one instance. Returns whether it had a value there.
    pub fn unset_in(&mut self, instance: InstanceId, object: ObjectId, attribute: AttrId) -> bool {
        let property = PropertyId::Attribute(attribute);
        let mut places = self.with_value(object, property);
        places.retain(|p| self.is_in(p, instance));
        self.clear(object, property, &places)
    }
    fn clear(&mut self, object: ObjectId, property: PropertyId, places: &[Place]) -> bool {
        for place in places {
            let row = self.row(object, *place);
            self.ds
                .write(&mut self.log, row, property, RowCells::default());
        }
        !places.is_empty()
    }

    // --- objects

    /// Creates an object. Without `iri` it gets a new random UUID.
    ///
    /// It goes to the instance whose profile defines the class. An IRI that others already refer to is
    /// fine: the references find the new object.
    ///
    /// Nothing is filled in, and missing mandatory properties are not an error here.
    pub fn create(&mut self, class: ClassId, iri: Option<&str>) -> Result<ObjectId, EditError> {
        let profiles = self.ds.profiles.profiles().filter(|p| p.defines(class));
        let profiles: Vec<_> = profiles.map(|p| p.id()).collect();
        let candidates = self.instances_with(&profiles);
        match candidates[..] {
            [only] => self.create_in(only, class, iri),
            _ if profiles.is_empty() => Err(self.not_concrete(class)),
            _ => Err(EditError::ChooseInstance {
                object: iri.unwrap_or("a new object").into(),
                property: self.ds.profiles.class(class).iri().into(),
                files: self.names(&candidates),
                candidates,
            }),
        }
    }
    /// Creates an object in a given instance.
    pub fn create_in(
        &mut self,
        instance: InstanceId,
        class: ClassId,
        iri: Option<&str>,
    ) -> Result<ObjectId, EditError> {
        self.check_here(instance)?;
        if !self.ds.profiles.profiles().any(|p| p.defines(class)) {
            return Err(self.not_concrete(class));
        }
        let iri = match iri {
            Some(i) => i.to_owned(),
            None => new_uuid()?,
        };
        check_iri(&iri)?;
        if self.ds.object(&iri).is_some_and(|o| o.is_resolved()) {
            return Err(EditError::AlreadyExists(iri));
        }
        let object = self.ds.core.ids.intern(&iri);
        self.add(object, instance, class, true);
        Ok(object)
    }
    /// Replaces the model IRI and header of an instance. `cimhare-io` knows what goes in a header.
    pub fn set_header(
        &mut self,
        instance: InstanceId,
        model: Option<&str>,
        header: &[(&str, StatementValue<'_>)],
    ) {
        let header = header
            .iter()
            .map(|(p, v)| self.ds.core.statement(p, v))
            .collect();
        let model = model.map(str::to_owned);
        self.ds.set_header(&mut self.log, instance.0, model, header);
    }
    /// Remembers that a difference model changed this instance together with others, see
    /// [`InstanceInfo::shared`].
    pub fn add_shared(&mut self, instance: InstanceId, difference: &str) {
        self.ds.add_shared(&mut self.log, instance.0, difference);
    }
    /// Says that the model IRI of an instance is that of a published model, so that it gets a new one when
    /// it is written with changes.
    pub fn published(&mut self, instance: InstanceId) {
        let state = crate::dataset::FileState {
            published: true,
            ..self.ds.instances[instance.index()].state
        };
        self.ds.set_state(&mut self.log, instance.0, state);
    }
    /// Says that an instance was written as it is now: it no longer counts as changed, and its model IRI
    /// counts as published.
    pub fn written(&mut self, instance: InstanceId) {
        let state = crate::dataset::FileState::READ;
        self.ds.set_state(&mut self.log, instance.0, state);
    }
    /// Adds an empty instance, for example a new SSH file. Without a model IRI it gets a new random UUID.
    ///
    /// The header is taken as it is; `cimhare-io` fills one in for its formats.
    pub fn add_instance(
        &mut self,
        mut info: InstanceInfo,
        header: &[(&str, StatementValue<'_>)],
    ) -> Result<InstanceId, EditError> {
        if info.model.is_none() {
            info.model = Some(new_uuid()?);
        }
        let header = header
            .iter()
            .map(|(p, v)| self.ds.core.statement(p, v))
            .collect();
        Ok(self.ds.add_instance(&mut self.log, info, header))
    }
    /// Removes an instance from the dataset, with all that it says. Files on disk are not touched.
    ///
    /// Objects that only this instance describes are gone. The others keep what other instances say.
    /// References to objects that are gone stay, also mandatory ones, and are
    /// [unresolved](Dataset::unresolved): the instance that replaces this one can describe them again.
    pub fn remove_instance(&mut self, instance: InstanceId) -> Result<(), EditError> {
        self.check_here(instance)?;
        if !self.removed.is_empty() {
            // what it lacked no longer counts
            let fragments = self.ds.instance(instance).fragments();
            let own: HashSet<_> = fragments.map(|f| f.object().id()).collect();
            self.removed.retain(|(o, _)| !own.contains(o));
        }
        self.ds.remove_instance(&mut self.log, instance);
        Ok(())
    }
    fn check_here(&self, instance: InstanceId) -> Result<(), EditError> {
        if !self.ds.is_removed(instance) {
            return Ok(());
        }
        let data = self.ds.instances.get(instance.index());
        let name = data.map_or("", |d| &d.info.name).to_owned();
        Err(EditError::Removed(name))
    }
    /// Adds an object to an instance as `rdf:about`, without defining it. This is how an SSH file
    /// describes equipment that its EQ file defines, also when that EQ is not loaded. If the instance
    /// already describes the object, nothing changes.
    ///
    /// The profiles of the instance must use the class. If another instance describes the object, the
    /// classes must agree.
    pub fn describe_in(
        &mut self,
        instance: InstanceId,
        iri: &str,
        class: ClassId,
    ) -> Result<ObjectId, EditError> {
        if let Some(known) = self.check_describe(instance, iri, class)? {
            return Ok(known);
        }
        check_iri(iri)?;
        let object = self.ds.core.ids.intern(iri);
        self.add(object, instance, class, false);
        Ok(object)
    }
    /// Checks a description. Returns the object if the instance already describes it.
    fn check_describe(
        &self,
        instance: InstanceId,
        iri: &str,
        class: ClassId,
    ) -> Result<Option<ObjectId>, EditError> {
        self.check_here(instance)?;
        let here = self.ds.instance(instance);
        let used = |p: cimhare_meta::Profile<'_>| p.class_usage(class);
        let mut usage = here.profiles().filter_map(used);
        let c = self.ds.profiles.class(class);
        if !usage.any(|u| u != ClassUsage::Abstract) {
            return Err(EditError::NotInProfile {
                class: c.iri().into(),
                instance,
            });
        }
        let found = self.ds.object(iri);
        if let Some(known) = found.and_then(|o| o.class())
            && !known.is_a(class)
            && !c.is_a(known.id())
        {
            return Err(EditError::WrongClass {
                object: iri.into(),
                class: known.iri().into(),
            });
        }
        let here = |o: &Object<'_>| o.fragments().any(|f| f.instance().id() == instance);
        Ok(found.filter(here).map(|o| o.id()))
    }
    fn not_concrete(&self, class: ClassId) -> EditError {
        EditError::NotConcrete(self.ds.profiles.class(class).iri().into())
    }
    /// Deletes objects from all instances, and says what that did. Objects that no instance describes are
    /// skipped.
    ///
    /// Optional references to them are removed. Objects that [need](Deletion::needed_by) them have to be
    /// changed or deleted before the end, or [`commit`](Self::commit) fails. Undeclared properties that
    /// refer to them stay.
    pub fn delete(&mut self, objects: &[ObjectId], mode: DeleteMode) -> Deletion {
        let d = plan(self.ds, objects, mode);
        for l in &d.unlinked {
            self.unlink_one_way(*l);
        }
        for o in &d.objects {
            for f in self.ds.fragments_of(*o).to_vec() {
                self.ds.remove_fragment(&mut self.log, f);
            }
        }
        self.deleted.extend(&d.objects);
        // what they lost no longer counts, also if they are created again
        self.removed.retain(|(o, _)| !d.objects.contains(o));
        d
    }

    // --- links

    /// The link in the direction that instances write.
    fn stored(&self, object: ObjectId, end: EndId, target: ObjectId) -> Link {
        let e = self.ds.profiles.end(end);
        if e.is_exchanged() || !e.opposite().is_exchanged() {
            Link {
                object,
                end,
                target,
            }
        } else {
            Link {
                object: target,
                end: end.opposite(),
                target: object,
            }
        }
    }
    fn has_end(&self, object: ObjectId, end: EndId) -> bool {
        let class = self.ds.object_by_id(object).class();
        class.is_some_and(|c| c.all_ends().any(|e| e.id() == end))
    }
    fn check_end(&self, object: ObjectId, end: EndId) -> Result<(), EditError> {
        match self.has_end(object, end) {
            true => Ok(()),
            false => Err(EditError::NoSuchEnd {
                object: self.ds.object_by_id(object).iri(),
                end: self.name(PropertyId::End(end)),
            }),
        }
    }
    fn link_to(
        &mut self,
        instance: Option<InstanceId>,
        object: ObjectId,
        end: EndId,
        target: ObjectId,
    ) -> Result<(), EditError> {
        self.check_end(object, end)?;
        let link = self.stored(object, end, target);
        let property = PropertyId::End(link.end);
        // what an instance knows only roughly is accepted: SSH calls many objects just `Equipment`
        let wanted = self.ds.profiles.end(end).target_class();
        let fits = match self.ds.object_by_id(target).class() {
            Some(c) => c.is_a(wanted.id()) || wanted.is_a(c.id()),
            None => true,
        };
        if !fits || !self.has_end(link.object, link.end) {
            return Err(EditError::WrongTarget {
                end: self.name(PropertyId::End(end)),
                target: self.ds.object_by_id(target).iri(),
            });
        }
        let single = is_single(self.ds, property);
        let exists = {
            let from = self.ds.object_by_id(link.object);

            from.targets(link.end).any(|o| o.id() == link.target)
        };
        let places = match instance {
            Some(i) => self.place_in(i, link.object, property),
            None if exists && !single => vec![],
            None => {
                let old = self.with_value(link.object, property);
                // written from the other side only, so there is nothing to replace on this one
                if single && !old.is_empty() {
                    old
                } else if exists {
                    vec![]
                } else {
                    self.choose(link.object, property)?
                }
            }
        };

        self.may_add(link.object, &places)?;
        // nothing fails from here on
        let opposite = link.end.opposite();
        if single {
            let others = self.ds.object_by_id(link.object).targets(link.end);
            let others: Vec<_> = others.map(|o| o.id()).collect();
            for target in others.into_iter().filter(|o| *o != link.target) {
                // what this side says is replaced below
                self.unlink_one_way(Link {
                    object: target,
                    end: opposite,
                    target: link.object,
                });
            }
        }
        if is_single(self.ds, PropertyId::End(opposite)) {
            let others = self.ds.object_by_id(link.target).targets(opposite);
            let others: Vec<_> = others.map(|o| o.id()).collect();
            for object in others.into_iter().filter(|o| *o != link.object) {
                self.unlink_both_ways(Link { object, ..link });
            }
        }
        for place in places {
            let row = self.row(link.object, place);
            let mut targets: Vec<_> = match single {
                true => vec![],
                false => self.ds.references(row, link.end).collect(),
            };
            if !targets.contains(&link.target) {
                targets.push(link.target);
            }
            let cells = RowCells::references(targets);
            self.ds.write(&mut self.log, row, property, cells);
        }
        Ok(())
    }
    /// Links two objects. `end` is an end of `object`, exchanged or not; the link is stored with the
    /// object that has the exchanged one.
    ///
    /// If an end allows one target, the new link replaces the old one. This holds for both ends: a pin
    /// that is added to a line leaves the line it was on.
    ///
    /// A target that no instance describes is accepted.
    pub fn link(
        &mut self,
        object: ObjectId,
        end: EndId,
        target: ObjectId,
    ) -> Result<(), EditError> {
        self.link_to(None, object, end, target)
    }
    /// Links two objects, and writes it to a given instance. What other instances say about the same
    /// object and end stays.
    pub fn link_in(
        &mut self,
        instance: InstanceId,
        object: ObjectId,
        end: EndId,
        target: ObjectId,
    ) -> Result<(), EditError> {
        self.check_here(instance)?;
        self.link_to(Some(instance), object, end, target)
    }
    /// Removes a link from all instances. Returns whether there was one.
    ///
    /// If the link is mandatory, it has to be replaced before the end, or the object deleted. Otherwise
    /// [`commit`](Self::commit) fails.
    pub fn unlink(
        &mut self,
        object: ObjectId,
        end: EndId,
        target: ObjectId,
    ) -> Result<bool, EditError> {
        self.check_end(object, end)?;
        Ok(self.unlink_both_ways(self.stored(object, end, target)))
    }
    fn unlink_both_ways(&mut self, link: Link) -> bool {
        let back = Link {
            object: link.target,
            end: link.end.opposite(),
            target: link.object,
        };
        self.unlink_one_way(link) | self.unlink_one_way(back)
    }
    /// Removes what `link.object` says in this direction.
    fn unlink_one_way(&mut self, link: Link) -> bool {
        let rows: Vec<_> = self.ds.refers(link.object, link.end, link.target).collect();
        let property = PropertyId::End(link.end);
        for row in &rows {
            let left = self.ds.references(*row, link.end);
            let left: Vec<_> = left.filter(|o| *o != link.target).collect();
            let instance = self.ds.core.tables[row.0 as usize].instance;
            if left.is_empty() && is_mandatory(self.ds, instance, property) {
                self.removed.push((link.object, link.end));
            }
            let cells = RowCells::references(left);
            self.ds.write(&mut self.log, *row, property, cells);
        }
        !rows.is_empty()
    }

    // --- end

    /// Keeps the changes. Fails if an object still needs a deleted one, or lost a mandatory link. Then
    /// nothing has changed.
    pub fn commit(self) -> Result<(), EditError> {
        self.end(None)
    }
    /// Like [`commit`](Self::commit), with a message for the journal.
    pub fn commit_with(self, message: &str) -> Result<(), EditError> {
        self.end(Some(message.to_owned()))
    }
    fn end(mut self, message: Option<String>) -> Result<(), EditError> {
        for o in self.deleted.iter().map(|o| self.ds.object_by_id(*o)) {
            let by = self.ds.referrers_of(o.id());
            if !o.is_resolved() && !by.is_empty() {
                let link = |&(end, object): &(EndId, ObjectId)| Link {
                    object,
                    end,
                    target: o.id(),
                };
                return Err(EditError::Needed {
                    object: o.iri(),
                    by: by.iter().map(link).collect(),
                });
            }
        }
        for &(object, end) in &self.removed {
            let o = self.ds.object_by_id(object);
            if o.is_resolved() && o.target(end).is_none() {
                return Err(EditError::Mandatory {
                    object: o.iri(),
                    end: self.name(PropertyId::End(end)),
                });
            }
        }
        self.ds.keep(&mut self.log);
        let log = std::mem::take(&mut self.log);
        self.ds.record(log, message, self.instances);
        Ok(())
    }
}

pub(crate) fn check_iri(iri: &str) -> Result<(), EditError> {
    let bad = |c: char| c.is_whitespace() || c.is_control() || "<>\"{}|\\^`".contains(c);
    if iri.trim_start_matches(['#', '_']).is_empty() || iri.contains(bad) {
        return Err(EditError::BadIri(iri.into()));
    }
    Ok(())
}

/// A random UUID, version 4.
/// A new random `urn:uuid:` IRI.
pub fn new_uuid() -> Result<String, EditError> {
    let mut b = [0; 16];
    getrandom::fill(&mut b).map_err(|e| EditError::NoRandom(e.to_string()))?;
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let (a, b, c, d, e) = (
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    );
    Ok(format!("urn:uuid:{a}-{b}-{c}-{d}-{e}"))
}

/// A refused change.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EditError {
    /// A model header cannot take the change.
    #[error("header: {0}")]
    Header(String),
    /// The class of the object does not have the attribute.
    #[error("{object} has no attribute {attribute}")]
    NoSuchAttribute {
        /// IRI of the object.
        object: String,
        /// IRI of the attribute.
        attribute: String,
    },
    /// The value does not have the datatype of the attribute.
    #[error("wrong type of value for {attribute}: {message}")]
    WrongType {
        /// IRI of the attribute.
        attribute: String,
        /// Expected and given type.
        message: String,
    },
    /// No instance, or more than one, can take the value, link or object. Name one with
    /// [`Transaction::set_in`], [`Transaction::link_in`] or [`Transaction::create_in`].
    #[error("cannot choose an instance for {property} of {object}; candidates: {}", if .files.is_empty() { "none".into() } else { .files.join(", ") })]
    ChooseInstance {
        /// IRI of the object.
        object: String,
        /// IRI of the property, or of the class of a new object.
        property: String,
        /// Instances that could take it.
        candidates: Vec<InstanceId>,
        /// Their names.
        files: Vec<String>,
    },
    /// The class of the object does not have the association end.
    #[error("{object} has no association {end}")]
    NoSuchEnd {
        /// IRI of the object.
        object: String,
        /// IRI of the end.
        end: String,
    },
    /// The target does not have the class that the association requires, or no instance describes it
    /// although the link has to be stored with it.
    #[error("{target} cannot be a target of {end}")]
    WrongTarget {
        /// IRI of the end.
        end: String,
        /// IRI of the target.
        target: String,
    },
    /// No profile has objects of exactly this class.
    #[error("there can be no objects of class {0}, only of its subclasses")]
    NotConcrete(String),
    /// There is an object with this IRI.
    #[error("{0} already exists")]
    AlreadyExists(String),
    /// Not usable as the IRI of an object.
    #[error("{0:?} cannot be the identifier of an object")]
    BadIri(String),
    /// Objects that stay refer to a deleted one.
    #[error("{object} cannot be deleted: {} other objects refer to it", by.len())]
    Needed {
        /// IRI of the deleted object.
        object: String,
        /// The references.
        by: Vec<Link>,
    },
    /// A mandatory link was removed and not replaced.
    #[error("{object} needs a value for {end}")]
    Mandatory {
        /// IRI of the object.
        object: String,
        /// IRI of the end.
        end: String,
    },
    /// The profiles of the instance do not use the class.
    #[error("the profiles of instance {instance:?} have no {class}")]
    NotInProfile {
        /// IRI of the class.
        class: String,
        /// The instance.
        instance: InstanceId,
    },
    /// Another instance gives the object a class that does not agree.
    #[error("{object} is a {class}")]
    WrongClass {
        /// IRI of the object.
        object: String,
        /// IRI of the class it has.
        class: String,
    },
    /// No instance defines the object, so a value cannot add it to another one.
    #[error("no file defines {0}, so it cannot be added to another one")]
    NotDefined(String),
    /// The instance is no longer in the dataset.
    #[error("the file {0} was removed from the dataset")]
    Removed(String),
    /// The system gave no random number for a new identifier.
    #[error("cannot make a new identifier: {0}")]
    NoRandom(String),
    /// The checkpoint is not held, or was made by another dataset.
    #[error("no such checkpoint")]
    NoCheckpoint,
    /// The commits that the checkpoint needs were dropped by a change after an undo.
    #[error("the checkpoint {} is no longer valid: a change after an undo dropped what it needs", .0.as_deref().unwrap_or(""))]
    InvalidCheckpoint(Option<String>),
    /// Undo or redo is not possible.
    #[error("cannot undo, redo or compare: {0}")]
    CannotUndo(String),
}
