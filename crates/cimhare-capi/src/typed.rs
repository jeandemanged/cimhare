// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Typed access for generated code: one value of a known type, without a `cimhare_value` and without
//! allocating. A property of another type is an error, also when the object has no value.

use crate::support::*;
use crate::*;
use cimhare::store::Value;

/// What a typed call expects of the property.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Float,
    Integer,
    Boolean,
}
fn expect(set: &ProfileSet, property: u32, kind: Kind) -> Result<cimhare::meta::AttrId, Failure> {
    let PropertyId::Attribute(a) = property_id(set, property)? else {
        return Err(argument(
            "the property is an association: use cimhare_get_object",
        ));
    };
    let found = match set.attribute(a).datatype() {
        Datatype::Primitive(Primitive::Float | Primitive::Decimal) => Some(Kind::Float),
        Datatype::Primitive(Primitive::Integer) => Some(Kind::Integer),
        Datatype::Primitive(Primitive::Boolean) => Some(Kind::Boolean),
        _ => None,
    };
    match found == Some(kind) {
        true => Ok(a),
        false => Err(argument("the attribute has another type: use cimhare_get")),
    }
}
/// Text that is not valid for the type: an error, since nothing typed can be given.
fn invalid() -> Failure {
    Failure {
        status: cimhare_status::ErrorFormat,
        message: "the value in the file is not valid for its type: read it with cimhare_get".into(),
    }
}

/// Reads one value of a known type. `present` is false, and `out` left as it is, if no file gives one.
unsafe fn read<T>(
    dataset: *const cimhare_dataset,
    object: u32,
    property: u32,
    kind: Kind,
    out: *mut T,
    present: *mut bool,
    pick: impl Fn(Value<'_>) -> Option<T>,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out, present) = unsafe { (get(dataset)?, result(out)?, result(present)?) };
        d.with(|ds| {
            let a = expect(ds.profile_set(), property, kind)?;
            match ds.object_by_id(object_id(ds, object)?).get(a) {
                None => {
                    present.write(false);
                }
                Some(v) => {
                    out.write(pick(v).ok_or_else(invalid)?);
                    present.write(true);
                }
            }
            Ok(())
        })
    })
}

/// A Float or Decimal attribute. `present` says whether a file gives a value; if not, `out` is left
/// as it is. NaN and infinities are values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_get_float(
    dataset: *const cimhare_dataset,
    object: u32,
    property: u32,
    out: *mut f64,
    present: *mut bool,
) -> cimhare_status {
    let pick = |v: Value<'_>| match v {
        Value::Float(x) => Some(x),
        _ => None,
    };
    // SAFETY: passed on
    unsafe { read(dataset, object, property, Kind::Float, out, present, pick) }
}
/// An Integer attribute, as `cimhare_get_float`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_get_integer(
    dataset: *const cimhare_dataset,
    object: u32,
    property: u32,
    out: *mut i64,
    present: *mut bool,
) -> cimhare_status {
    let pick = |v: Value<'_>| match v {
        Value::Integer(x) => Some(x),
        _ => None,
    };
    // SAFETY: passed on
    unsafe { read(dataset, object, property, Kind::Integer, out, present, pick) }
}
/// A Boolean attribute, as `cimhare_get_float`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_get_boolean(
    dataset: *const cimhare_dataset,
    object: u32,
    property: u32,
    out: *mut bool,
    present: *mut bool,
) -> cimhare_status {
    let pick = |v: Value<'_>| match v {
        Value::Boolean(x) => Some(x),
        _ => None,
    };
    // SAFETY: passed on
    unsafe { read(dataset, object, property, Kind::Boolean, out, present, pick) }
}
/// The target of an association end that allows one target. `present` is false if there is none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_get_object(
    dataset: *const cimhare_dataset,
    object: u32,
    property: u32,
    out: *mut u32,
    present: *mut bool,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out, present) = unsafe { (get(dataset)?, result(out)?, result(present)?) };
        d.with(|ds| {
            let set = ds.profile_set();
            let e = match property_id(set, property)? {
                PropertyId::End(e) if !names::is_many(set, e) => e,
                PropertyId::End(_) => {
                    return Err(argument(
                        "the association can have several targets: use cimhare_targets",
                    ));
                }
                PropertyId::Attribute(_) => return Err(argument("the property is an attribute")),
            };
            match ds.object_by_id(object_id(ds, object)?).target(e) {
                None => {
                    present.write(false);
                }
                Some(t) => {
                    out.write(t.id().index() as u32);
                    present.write(true);
                }
            }
            Ok(())
        })
    })
}

/// Sets one value of a known type, as `cimhare_edit_set` with the instance it chooses.
unsafe fn set(
    edit: *mut cimhare_edit,
    object: u32,
    property: u32,
    kind: Kind,
    value: NewValue,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let e = unsafe { get(edit)? };
        let change = e.with(|ds| {
            Ok(Change::Set {
                object: object_id(ds, object)?,
                attribute: expect(ds.profile_set(), property, kind)?,
                value: Some(value),
                instance: None,
            })
        })?;
        e.push(vec![change])
    })
}
/// Sets a Float or Decimal attribute.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_set_float(
    edit: *mut cimhare_edit,
    object: u32,
    property: u32,
    value: f64,
) -> cimhare_status {
    // SAFETY: passed on
    unsafe { set(edit, object, property, Kind::Float, NewValue::Float(value)) }
}
/// Sets an Integer attribute.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_set_integer(
    edit: *mut cimhare_edit,
    object: u32,
    property: u32,
    value: i64,
) -> cimhare_status {
    // SAFETY: passed on
    unsafe {
        set(
            edit,
            object,
            property,
            Kind::Integer,
            NewValue::Integer(value),
        )
    }
}
/// Sets a Boolean attribute.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_set_boolean(
    edit: *mut cimhare_edit,
    object: u32,
    property: u32,
    value: bool,
) -> cimhare_status {
    // SAFETY: passed on
    unsafe {
        set(
            edit,
            object,
            property,
            Kind::Boolean,
            NewValue::Boolean(value),
        )
    }
}
