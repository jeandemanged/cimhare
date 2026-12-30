// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Files, their headers, and what they say about objects.

use crate::support::*;
use crate::*;
use cimhare::binding::SaidValue;
use cimhare::io::DifferenceConflict;
use cimhare::meta::ProfileId;
use cimhare::query::{Graphs, graph_name};
use cimhare::store::{InstanceId, Object};

/// A file, with its model header. Text of the header is as in the file.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_instance_info {
    /// The path of the file.
    pub name: cimhare_str,
    /// Its profiles, from the header, or chosen by its content.
    pub profiles: cimhare_ids,
    /// Model id, such as `urn:uuid:…`. `ptr` is NULL if the file has no header, and all below is empty.
    pub id: cimhare_str,
    /// When the model was made. `ptr` is NULL if the header does not say; the same below.
    pub created: cimhare_str,
    /// The time the model is for.
    pub scenario_time: cimhare_str,
    /// Version of the model.
    pub version: cimhare_str,
    /// Description of the model.
    pub description: cimhare_str,
    /// IRI of the modelling authority.
    pub modeling_authority_set: cimhare_str,
    /// URIs of the profiles, as the header has them.
    pub profile_uris: cimhare_strs,
    /// Ids of the models it needs.
    pub dependent_on: cimhare_strs,
    /// Ids of the models it replaces.
    pub supersedes: cimhare_strs,
}
/// Describes an instance.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_instance_describe(
    dataset: *const cimhare_dataset,
    instance: u32,
    out: *mut cimhare_instance_info,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            let i = ds.instance(instance_id(ds, instance)?);
            let h = io::Header::of(i);
            let has_header = h.is_some();
            let h = h.unwrap_or_default();
            let mut one = |t: Option<&str>| t.map_or(cimhare_str::NONE, |t| keep.text(t));
            let (id, created) = (one(has_header.then_some(h.id)), one(h.created));
            let (scenario_time, version) = (one(h.scenario_time), one(h.version));
            let (description, authority) = (one(h.description), one(h.modeling_authority_set));
            let mut all =
                |t: Vec<&str>| keep.owned_strs(t.into_iter().map(str::to_owned).collect());
            let (profile_uris, dependent_on) = (all(h.profiles), all(h.dependent_on));
            let supersedes = all(h.supersedes);
            out.write(cimhare_instance_info {
                name: keep.text(&i.info().name),
                profiles: keep.ids(i.profiles().map(|p| p.id().index()).collect()),
                id,
                created,
                scenario_time,
                version,
                description,
                modeling_authority_set: authority,
                profile_uris,
                dependent_on,
                supersedes,
            });
            Ok(())
        })
    })
}
/// The only file that has a profile, given by URI or keyword (`EQ`). An error if there is none, or several.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_instance_of(
    dataset: *const cimhare_dataset,
    profile: cimhare_str,
    out: *mut u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, name, out) = unsafe { (get(dataset)?, text(profile)?, result(out)?) };
        d.with(|ds| {
            out.write(names::instance(ds, name)?.index() as u32);
            Ok(())
        })
    })
}
/// All instances (files), in load order. An id stays the same as long as the dataset has the file, and is
/// not given to another one after `cimhare_edit_remove`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_instances(
    dataset: *const cimhare_dataset,
    out: *mut cimhare_ids,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            out.write(keep.ids(ds.instances().map(|i| i.id().index() as u32).collect()));
            Ok(())
        })
    })
}
/// Whether an instance is no longer in the dataset. It still has its name and header, but describes
/// nothing, and changing or writing it fails.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_instance_is_removed(
    dataset: *const cimhare_dataset,
    instance: u32,
    out: *mut bool,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            // one whose addition was undone has no id any more
            out.write(ds.is_removed(InstanceId::from_index(instance)));
            Ok(())
        })
    })
}
/// Name of the named graph that a file is in, for queries: the id of its model, or its name as an IRI, such as
/// `file:EQ.xml`, if it has none or if `graphs_of_files`. See `cimhare_query_options`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_instance_graph_name(
    dataset: *const cimhare_dataset,
    instance: u32,
    graphs_of_files: bool,
    out: *mut cimhare_str,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            let graphs = match graphs_of_files {
                true => Graphs::Files,
                false => Graphs::Models,
            };
            let name = graph_name(ds, instance_id(ds, instance)?, graphs);
            out.write(keep.text(&name));
            Ok(())
        })
    })
}
/// The files that have a profile, given by URI or keyword (`EQ`), in load order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_instances_of(
    dataset: *const cimhare_dataset,
    profile: cimhare_str,
    out: *mut cimhare_ids,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, name, out) = unsafe { (get(dataset)?, text(profile)?, result(out)?) };
        d.with(|ds| {
            let all = names::instances(ds, name)?;
            out.write(keep.ids(all.iter().map(|i| i.index() as u32).collect()));
            Ok(())
        })
    })
}
/// The files that describe an object, in load order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_object_instances(
    dataset: *const cimhare_dataset,
    object: u32,
    out: *mut cimhare_ids,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            let o = ds.object_by_id(object_id(ds, object)?);
            let mut all: Vec<_> = o
                .fragments()
                .map(|f| f.instance().id().index() as u32)
                .collect();
            all.dedup();
            out.write(keep.ids(all));
            Ok(())
        })
    })
}
/// Every value of an attribute, or target of an association in either direction, with the file that gives it:
/// `values[i]` is from `instances.ptr[i]`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_get_all(
    dataset: *const cimhare_dataset,
    object: u32,
    property: u32,
    instances: *mut cimhare_ids,
    values: *mut *const cimhare_value,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, files, values) = unsafe { (get(dataset)?, result(instances)?, result(values)?) };
        d.with(|ds| {
            let set = ds.profile_set();
            let o = ds.object_by_id(object_id(ds, object)?);
            let (mut from, mut all) = (vec![], vec![]);
            match property_id(set, property)? {
                PropertyId::Attribute(a) => {
                    for (i, v) in o.get_all(a) {
                        from.push(i.index() as u32);
                        all.push(keep.value(set, v)?);
                    }
                }
                PropertyId::End(e) => {
                    for (i, t) in o.targets_all(e) {
                        from.push(i.index() as u32);
                        all.push(cimhare_value {
                            value_type: cimhare_type::Object as u32,
                            object: t.id().index() as u32,
                            ..cimhare_value::NONE
                        });
                    }
                }
            }
            files.write(keep.ids(from));
            values.write(keep.list(all));
            Ok(())
        })
    })
}
/// Everything the files say about an object: attributes, then associations as written, then what the
/// profiles do not declare. A property with several values or targets has one entry for each.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_object_values(
    dataset: *const cimhare_dataset,
    object: u32,
    out: *mut *const cimhare_part,
    count: *mut usize,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out, count) = unsafe { (get(dataset)?, result(out)?, result(count)?) };
        d.with(|ds| {
            let set = ds.profile_set();
            let o = ds.object_by_id(object_id(ds, object)?);
            let mut all = vec![];
            for said in binding::everything(set, o) {
                let value = match said.value {
                    SaidValue::Value(v) => keep.value(set, v)?,
                    SaidValue::Target(t) => cimhare_value {
                        value_type: cimhare_type::Object as u32,
                        object: t.index() as u32,
                        ..cimhare_value::NONE
                    },
                    SaidValue::Undeclared(v) => keep.undeclared(v)?,
                };
                all.push(cimhare_part {
                    name: keep.text(&said.name),
                    property: said.property.map_or(NO_ID, |p| number(set, p)),
                    value,
                });
            }
            count.write(all.len());
            out.write(keep.list(all));
            Ok(())
        })
    })
}
/// Every object that refers to this one, and the property it uses: `objects.ptr[i]` refers with
/// `properties.ptr[i]`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_referrers(
    dataset: *const cimhare_dataset,
    object: u32,
    properties: *mut cimhare_ids,
    objects: *mut cimhare_ids,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, properties, objects) =
            unsafe { (get(dataset)?, result(properties)?, result(objects)?) };
        d.with(|ds| {
            let o = ds.object_by_id(object_id(ds, object)?);
            let (ends, all): (Vec<_>, Vec<_>) = o
                .referrers()
                .map(|(e, r)| {
                    let end = number(ds.profile_set(), PropertyId::End(e));
                    (end, r.id().index() as u32)
                })
                .unzip();
            properties.write(keep.ids(ends));
            objects.write(keep.ids(all));
            Ok(())
        })
    })
}
/// A property for which files give different values.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_conflict {
    /// The object the files disagree on.
    pub object: u32,
    /// The property.
    pub property: u32,
    /// The files that have a value, the one that counts first.
    pub instances: cimhare_ids,
}
/// Values on which files disagree. Goes through the whole dataset.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_conflicts(
    dataset: *const cimhare_dataset,
    out: *mut *const cimhare_conflict,
    count: *mut usize,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out, count) = unsafe { (get(dataset)?, result(out)?, result(count)?) };
        d.with(|ds| {
            let all: Vec<_> = ds
                .conflicts()
                .map(|c| cimhare_conflict {
                    object: c.object.id().index() as u32,
                    property: number(ds.profile_set(), c.property),
                    instances: keep.ids(c.instances.iter().map(|i| i.index() as u32).collect()),
                })
                .collect();
            count.write(all.len());
            out.write(keep.list(all));
            Ok(())
        })
    })
}
/// Objects that are referred to, but that no file describes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_unresolved(
    dataset: *const cimhare_dataset,
    out: *mut cimhare_ids,
) -> cimhare_status {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { list_objects(dataset, out, |ds| ids(ds.unresolved())) }
}
/// Objects that files add to, but that none defines, for example because the EQ is not loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_undefined(
    dataset: *const cimhare_dataset,
    out: *mut cimhare_ids,
) -> cimhare_status {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { list_objects(dataset, out, |ds| ids(ds.undefined())) }
}
fn ids<'d>(all: impl Iterator<Item = Object<'d>>) -> Vec<u32> {
    all.map(|o| o.id().index() as u32).collect()
}
unsafe fn list_objects(
    dataset: *const cimhare_dataset,
    out: *mut cimhare_ids,
    find: impl FnOnce(&cimhare::store::Dataset) -> Vec<u32> + std::panic::UnwindSafe,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        d.with(|ds| {
            out.write(keep.ids(find(ds)));
            Ok(())
        })
    })
}

/// A reference from an object to another.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_link {
    /// The object that refers.
    pub object: u32,
    /// The property.
    pub property: u32,
    /// The object referred to.
    pub target: u32,
}
fn links(set: &ProfileSet, all: &[cimhare::store::Link]) -> Vec<cimhare_link> {
    let one = |l: &cimhare::store::Link| cimhare_link {
        object: l.object.index() as u32,
        property: number(set, PropertyId::End(l.end)),
        target: l.target.index() as u32,
    };
    all.iter().map(one).collect()
}
/// After a deletion was refused with `CIMHARE_STATUS_ERROR_EDIT`: the references that refused it, on
/// this thread. Empty if the edit was refused for another reason.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_refused_by(
    dataset: *const cimhare_dataset,
    out: *mut *const cimhare_link,
    count: *mut usize,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out, count) = unsafe { (get(dataset)?, result(out)?, result(count)?) };
        let by = REFUSED.with(|r| r.borrow().clone());
        d.with(|ds| {
            let all = links(ds.profile_set(), &by);
            count.write(all.len());
            out.write(keep.list(all));
            Ok(())
        })
    })
}
/// What a deletion would do. Valid until the next call on this thread.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_deletion_plan {
    /// The objects that would be deleted: those given, then the cascade.
    pub objects: cimhare_ids,
    /// Optional references to them, which would be removed.
    pub unlinked: *const cimhare_link,
    /// Number of `unlinked`.
    pub unlinked_count: usize,
    /// Mandatory references to them from objects that stay. If there are any, the deletion is refused.
    /// None with `cascade`.
    pub needed_by: *const cimhare_link,
    /// Number of `needed_by`.
    pub needed_by_count: usize,
}
/// What deleting objects would do, without changing anything.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_deletion(
    dataset: *const cimhare_dataset,
    objects: *const u32,
    count: usize,
    cascade: bool,
    out: *mut cimhare_deletion_plan,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, objects, out) = unsafe { (get(dataset)?, slice(objects, count)?, result(out)?) };
        let mode = match cascade {
            true => DeleteMode::Cascade,
            false => DeleteMode::Refuse,
        };
        d.with(|ds| {
            let plan = ds.deletion(&object_ids(ds, objects)?, mode);
            out.write(cimhare_deletion_plan {
                objects: keep.ids(plan.objects.iter().map(|o| o.index() as u32).collect()),
                unlinked: keep.list(links(ds.profile_set(), &plan.unlinked)),
                unlinked_count: plan.unlinked.len(),
                needed_by: keep.list(links(ds.profile_set(), &plan.needed_by)),
                needed_by_count: plan.needed_by.len(),
            });
            Ok(())
        })
    })
}

/// A new file and its header. Zero what you do not set.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_new_file_options {
    /// File name when written; if `ptr` is NULL, one is made from the profiles.
    pub name: cimhare_str,
    /// Keywords of its profiles, such as `SSH`.
    pub profiles: *const cimhare_str,
    /// Number of `profiles`.
    pub profile_count: usize,
    /// Model id; a new `urn:uuid:` if `ptr` is NULL.
    pub id: cimhare_str,
    /// Ids of the models it needs, which do not have to be loaded.
    pub dependent_on: *const cimhare_str,
    /// Number of `dependent_on`.
    pub dependent_on_count: usize,
    /// Ids of the models it replaces.
    pub supersedes: *const cimhare_str,
    /// Number of `supersedes`.
    pub supersedes_count: usize,
    /// The time it is for.
    pub scenario_time: cimhare_str,
    /// Version of the model.
    pub version: cimhare_str,
    /// Description of the model.
    pub description: cimhare_str,
    /// IRI of the modelling authority.
    pub modeling_authority_set: cimhare_str,
}
/// Adds an empty file at once, for example an SSH file, with a header. Gives the id of the instance.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_new_file(
    dataset: *mut cimhare_dataset,
    options: *const cimhare_new_file_options,
    out: *mut u32,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, o, out) = unsafe { (get(dataset)?, get(options)?, result(out)?) };
        // SAFETY: as above
        let (keywords, dependent_on, supersedes) = unsafe {
            (
                texts(o.profiles, o.profile_count)?,
                texts(o.dependent_on, o.dependent_on_count)?,
                texts(o.supersedes, o.supersedes_count)?,
            )
        };
        // SAFETY: as above
        let one = |t| unsafe { optional_text(t) }.map(|t| t.map(str::to_owned));
        let all = |t: Vec<&str>| t.into_iter().map(str::to_owned).collect();
        let (profiles, files) = d.with(|ds| {
            let ids = keywords
                .iter()
                .map(|k| profiles_of(ds.profile_set(), k))
                .collect::<Result<Vec<_>, _>>()?;
            Ok((ids.concat(), ds.next_instance().index()))
        })?;
        let model = io::NewModel {
            name: one(o.name)?
                .unwrap_or_else(|| format!("new-{}-{}.xml", files + 1, keywords.join("-"))),
            profiles,
            id: one(o.id)?,
            scenario_time: one(o.scenario_time)?,
            version: one(o.version)?,
            description: one(o.description)?,
            modeling_authority_set: one(o.modeling_authority_set)?,
            dependent_on: all(dependent_on),
            supersedes: all(supersedes),
            ..io::NewModel::default()
        };
        out.write(d.model.add_model(&model)?.index() as u32);
        Ok(())
    })
}
/// The profiles with a keyword; none is an error.
pub(crate) fn profiles_of(set: &ProfileSet, keyword: &str) -> Result<Vec<ProfileId>, Failure> {
    let found: Vec<_> = set.profiles_by_keyword(keyword).map(|p| p.id()).collect();
    match found.is_empty() {
        true => Err(argument("no profile has this keyword")),
        false => Ok(found),
    }
}

/// Sets an attribute of many objects, found by its name in the class of each. `value_count` is 1, to
/// give all objects the same value, or `object_count`; the type `NONE` leaves an object as it is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_set_many(
    edit: *mut cimhare_edit,
    objects: *const u32,
    object_count: usize,
    property: cimhare_str,
    values: *const cimhare_value,
    value_count: usize,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (e, objects, name, values) = unsafe {
            (
                get(edit)?,
                slice(objects, object_count)?,
                text(property)?,
                slice(values, value_count)?,
            )
        };
        if value_count != 1 && value_count != object_count {
            return Err(argument("give one value, or one per object"));
        }
        let values = values
            .iter()
            // SAFETY: as above
            .map(|v| unsafe { new_value(v) })
            .collect::<Result<Vec<_>, _>>()?;
        let each = objects.iter().enumerate().filter_map(|(i, o)| {
            let value = values[if value_count == 1 { 0 } else { i }].clone()?;
            Some((*o, value))
        });
        e.push(e.with(|ds| set_each(ds, name, each))?)
    })
}
/// The changes that set an attribute of many objects.
pub(crate) fn set_each(
    ds: &cimhare::store::Dataset,
    name: &str,
    values: impl Iterator<Item = (u32, NewValue)>,
) -> Result<Vec<Change>, Failure> {
    let mut known = HashMap::new();
    let mut changes = vec![];
    for (o, value) in values {
        let object = object_id(ds, o)?;
        let class = ds.object_by_id(object).class().map(|c| c.id());
        let attribute = match known.get(&class) {
            Some(a) => *a,
            None => {
                let a = binding::attribute_of(ds, object, name)?;
                known.insert(class, a);
                a
            }
        };
        changes.push(Change::Set {
            object,
            attribute,
            value: Some(value),
            instance: None,
        });
    }
    Ok(changes)
}

// --- difference models

/// Where a difference model does not fit the model it changes.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_difference_conflict {
    /// `missing`: it removes something, or changes an object, that is not there. `occupied`: it adds a value
    /// where another one stays. `left`: it removes an object, but not all that the model says about it.
    pub kind: cimhare_str,
    /// The file with the difference.
    pub file: cimhare_str,
    /// IRI of the object.
    pub object: cimhare_str,
    /// Qualified name of the property; NULL if it is about the object itself.
    pub property: cimhare_str,
    /// What the difference removes or adds; NULL if nothing.
    pub value: cimhare_str,
    /// What the model has instead; NULL if nothing.
    pub found: cimhare_str,
}
/// What `cimhare_apply` did. Valid until the next call on this thread.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_applied {
    /// The files that the differences are for.
    pub instances: cimhare_ids,
    /// What did not fit, with `ignore_conflicts`.
    pub conflicts: *const cimhare_difference_conflict,
    /// Number of `conflicts`.
    pub conflict_count: usize,
}
fn conflicts(keep: &mut Keep, all: &[DifferenceConflict]) -> *const cimhare_difference_conflict {
    let mut out = vec![];
    for c in all {
        let m = &c.misfit;
        let property = m.property.as_deref().map(cimhare::names::local);
        let mut text = |t: Option<&str>| t.map_or(cimhare_str::NONE, |t| keep.text(t));
        out.push(cimhare_difference_conflict {
            kind: cimhare_str::of(cimhare::binding::misfit_kind(m)),
            file: text(Some(&c.file)),
            object: text(Some(&m.object)),
            property: text(property),
            value: text(m.value.as_deref()),
            found: text(m.found.as_deref()),
        });
    }
    keep.list(out)
}
/// Applies difference models to the models of the dataset that they supersede, as one commit. If it fails,
/// the dataset is unchanged. The order of the inputs does not matter: a difference comes after those that it
/// supersedes or depends on. `options` can be NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_apply(
    dataset: *mut cimhare_dataset,
    inputs: *const cimhare_input,
    input_count: usize,
    options: *const cimhare_read_options,
    out: *mut cimhare_applied,
) -> cimhare_status {
    call(|keep| {
        support::no_misfits();
        // SAFETY: the caller follows the rules at the top of the header
        let (d, inputs, options, out) = unsafe {
            (
                get(dataset)?,
                support::inputs(inputs, input_count)?,
                read_options(options)?,
                result(out)?,
            )
        };
        let done = d.model.apply_differences(&inputs, &options)?;
        let ids = done.instances.iter().map(|i| i.index() as u32).collect();
        out.write(cimhare_applied {
            instances: keep.ids(ids),
            conflicts: conflicts(keep, &done.conflicts),
            conflict_count: done.conflicts.len(),
        });
        Ok(())
    })
}
/// After reading, adding or applying files failed on this thread: where a difference did not fit the
/// model. Empty if it failed for another reason. Valid until the next call on this thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_difference_conflicts(
    out: *mut *const cimhare_difference_conflict,
    count: *mut usize,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (out, count) = unsafe { (result(out)?, result(count)?) };
        let all = MISFITS.with(|m| m.borrow().clone());
        count.write(all.len());
        out.write(conflicts(keep, &all));
        Ok(())
    })
}
