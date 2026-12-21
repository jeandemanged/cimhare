// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Copies values of many objects into arrays, one row per object.
//!
//! This joins everything that the store keeps apart: instances, subclasses and, with paths, associated
//! objects. To read one class in one instance without a copy, use [`crate::store::Table`].
//!
//! A path is a property name (see [`names`]), or associations and a property
//! separated by `/`, such as `Region/Region/name`. It can also go through compounds.

use crate::meta::{ClassId, Datatype, LiteralId, Primitive, ProfileSet, PropertyId};
use crate::names::{self, NameError};
use crate::store::{Dataset, Object, ObjectId, Value};

/// Values of one path. The type depends only on the profiles and the path.
#[derive(Clone, Debug)]
pub struct Column {
    /// The values, with one entry per row in every case.
    pub values: Values,
    /// Bit `i % 8` of byte `i / 8` is set if row `i` has a valid value, as in Arrow.
    pub validity: Vec<u8>,
    /// Rows with a value that is not valid for its type. They count as missing.
    pub invalid: usize,
}
impl Column {
    /// Whether the row has a valid value.
    pub fn is_valid(&self, row: usize) -> bool {
        self.validity
            .get(row / 8)
            .is_some_and(|b| b >> (row % 8) & 1 == 1)
    }
}

/// The arrays of a [`Column`].
#[derive(Clone, PartialEq, Debug)]
#[non_exhaustive]
pub enum Values {
    /// `Float` and `Decimal`; NaN if missing.
    Float(Vec<f64>),
    /// `Integer`; 0 if missing.
    Integer(Vec<i64>),
    /// `Boolean`; false if missing.
    Boolean(Vec<bool>),
    /// Text, without its language, and all types kept as text.
    Text {
        /// Row `i` is `bytes[offsets[i]..offsets[i + 1]]`, so there is one more entry than rows.
        offsets: Vec<i64>,
        /// UTF-8.
        bytes: Vec<u8>,
    },
    /// Enumeration.
    Literal(Vec<Option<LiteralId>>),
    /// Association.
    Object(Vec<Option<ObjectId>>),
}

/// Reads one column per path, with one row per object.
///
/// `class` is a class that all the objects have, such as the one used to list them. Without it, names
/// are looked up in the classes of the objects themselves, or in the whole set if there are none. A
/// property that only some of the classes have is missing for the others.
///
/// # Errors
/// If a path does not exist, goes through an association that allows several targets, or ends at a
/// compound.
///
/// # Panics
/// If an object is not from this dataset and out of range.
pub fn read(
    ds: &Dataset,
    class: Option<ClassId>,
    objects: &[ObjectId],
    paths: &[&str],
) -> Result<Vec<Column>, NameError> {
    let set = ds.profile_set();
    let start = start(ds, class, objects);
    let paths: Vec<Path> = paths
        .iter()
        .map(|p| Path::new(set, &start, p))
        .collect::<Result<_, _>>()?;
    Ok(paths.iter().map(|p| p.read(ds, objects)).collect())
}

/// Targets of an association for many objects.
#[derive(Clone, Debug)]
pub struct Links {
    /// Class of the targets according to the profiles, if there is a single one.
    pub class: Option<ClassId>,
    /// For each link, the position of its source in the given objects. Ascending.
    pub sources: Vec<u32>,
    /// For each link, the target.
    pub targets: Vec<ObjectId>,
}

/// Follows an association for many objects. `class` is as in [`read`].
///
/// # Errors
/// If the classes do not have the association.
///
/// # Panics
/// If an object is not from this dataset and out of range.
pub fn follow(
    ds: &Dataset,
    class: Option<ClassId>,
    objects: &[ObjectId],
    name: &str,
) -> Result<Links, NameError> {
    let set = ds.profile_set();
    let mut ends = vec![];
    for p in find(set, &start(ds, class, objects), name)? {
        match p {
            PropertyId::End(e) => ends.push(e),
            PropertyId::Attribute(_) => {
                return Err(NameError::WrongKind {
                    name: name.into(),
                    expected: "an association",
                });
            }
        }
    }
    let mut classes: Vec<_> = ends
        .iter()
        .map(|e| set.end(*e).target_class().id())
        .collect();
    classes.dedup();
    let mut links = Links {
        class: (classes.len() == 1).then(|| classes[0]),
        sources: vec![],
        targets: vec![],
    };
    for (i, o) in (0..).zip(objects) {
        let o = ds.object_by_id(*o);
        for t in ends.iter().flat_map(|e| o.targets(*e)) {
            links.sources.push(i);
            links.targets.push(t.id());
        }
    }
    Ok(links)
}

/// Classes in which to look up the first name.
fn start(ds: &Dataset, class: Option<ClassId>, objects: &[ObjectId]) -> Vec<ClassId> {
    if let Some(c) = class {
        return vec![c];
    }
    let mut seen = vec![false; ds.profile_set().classes().len()];
    for o in objects {
        if let Some(c) = ds.object_by_id(*o).class() {
            seen[c.id().index() as usize] = true;
        }
    }
    let all = !seen.contains(&true);
    (0..)
        .zip(seen)
        .filter(|(_, seen)| all || *seen)
        .map(|(i, _)| ClassId::from_index(i))
        .collect()
}

/// Properties with this name in the classes. Never empty.
fn find(set: &ProfileSet, classes: &[ClassId], name: &str) -> Result<Vec<PropertyId>, NameError> {
    let mut found: Vec<_> = classes
        .iter()
        .flat_map(|c| names::matching_below(set, *c, name))
        .collect();
    found.sort_unstable();
    found.dedup();
    if found.is_empty() {
        let near = |c: &ClassId| names::properties(set.class(*c)).map(|p| names::short(p.1));
        let place = match classes {
            [one] => set.class(*one).local_name().into(),
            _ => "none of the classes".into(),
        };
        return Err(NameError::Unknown {
            name: name.into(),
            place,
            similar: names::similar(name, classes.iter().flat_map(near)),
        });
    }
    Ok(found)
}

/// Splits off the first name. An IRI contains slashes itself, so the longest known one counts.
fn split<'p>(set: &ProfileSet, path: &'p str) -> (&'p str, Option<&'p str>) {
    if path.split('/').next().is_some_and(|s| s.ends_with(':')) {
        let ends = path.rmatch_indices('/').map(|m| m.0);
        let known = |n: &usize| set.property_by_iri(&path[..*n]).is_some();
        let end = [path.len()].into_iter().chain(ends).find(known);
        let end = end.unwrap_or(path.len());
        return (&path[..end], path.get(end + 1..));
    }
    path.split_once('/')
        .map_or((path, None), |(name, rest)| (name, Some(rest)))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Float,
    Integer,
    Boolean,
    Text,
    Literal,
    Object,
}

/// For each step the properties that can apply: usually one, but different classes can have different
/// properties with one short name.
struct Path {
    steps: Vec<Vec<PropertyId>>,
    kind: Kind,
}

impl Path {
    fn new(set: &ProfileSet, start: &[ClassId], path: &str) -> Result<Path, NameError> {
        let mut steps = vec![];
        let mut classes = start.to_vec();
        let mut rest = Some(path);
        while let Some(p) = rest {
            let (name, after) = split(set, p);
            rest = after;
            let wrong = |expected| NameError::WrongKind {
                name: name.into(),
                expected,
            };
            let found = find(set, &classes, name)?;
            let mut kinds = vec![];
            classes.clear();
            for p in &found {
                match p {
                    PropertyId::End(e) => {
                        if names::is_many(set, *e) {
                            return Err(NameError::Many { name: name.into() });
                        }
                        classes.push(set.end(*e).target_class().id());
                        kinds.push(Kind::Object);
                    }
                    PropertyId::Attribute(a) => kinds.push(match set.attribute(*a).datatype() {
                        Datatype::Compound(_) if rest.is_none() => {
                            return Err(wrong("a single value; add one of its parts to the path"));
                        }
                        Datatype::Compound(c) => {
                            classes.push(c);
                            Kind::Object
                        }
                        _ if rest.is_some() => {
                            return Err(wrong("an association or a compound"));
                        }
                        Datatype::Enumeration(_) => Kind::Literal,
                        Datatype::Primitive(Primitive::Float | Primitive::Decimal) => Kind::Float,
                        Datatype::Primitive(Primitive::Integer) => Kind::Integer,
                        Datatype::Primitive(Primitive::Boolean) => Kind::Boolean,
                        Datatype::Primitive(_) => Kind::Text,
                    }),
                }
            }
            classes.sort_unstable();
            classes.dedup();
            let kind = kinds[0];
            if kinds.iter().any(|k| *k != kind) {
                return Err(NameError::Ambiguous {
                    name: name.into(),
                    candidates: found.iter().map(|p| names::iri(set, *p).into()).collect(),
                });
            }
            steps.push(found);
            if rest.is_none() {
                return Ok(Path { steps, kind });
            }
        }
        // `rest` starts with a name, so the loop returns
        Err(NameError::Unknown {
            name: path.into(),
            place: "the profile set".into(),
            similar: vec![],
        })
    }

    fn read(&self, ds: &Dataset, objects: &[ObjectId]) -> Column {
        let n = objects.len();
        let mut validity = vec![0u8; n.div_ceil(8)];
        let mut invalid = 0;
        let values = objects.iter().map(|o| self.value(ds.object_by_id(*o)));
        let mut each = |fits: &mut dyn FnMut(Option<Found<'_>>) -> bool| {
            for (i, v) in values.clone().enumerate() {
                let given = v.is_some();
                if fits(v) {
                    validity[i / 8] |= 1 << (i % 8);
                } else {
                    invalid += usize::from(given);
                }
            }
        };
        /// Collects the matching values, and a filler for the others.
        macro_rules! collect {
            ($missing:expr_2021, $($pattern:pat => $value:expr_2021),+) => {{
                let mut out = Vec::with_capacity(n);
                each(&mut |v| {
                    let (value, fits) = match v {
                        $(Some($pattern) => ($value, true),)+
                        _ => ($missing, false),
                    };
                    out.push(value);
                    fits
                });
                out
            }};
        }
        use Found::Target;
        let values = match self.kind {
            Kind::Float => Values::Float(collect!(f64::NAN, Found::Value(Value::Float(x)) => x)),
            Kind::Integer => Values::Integer(collect!(0, Found::Value(Value::Integer(x)) => x)),
            Kind::Boolean => Values::Boolean(collect!(false, Found::Value(Value::Boolean(x)) => x)),
            Kind::Literal => {
                Values::Literal(collect!(None, Found::Value(Value::Literal(x)) => Some(x)))
            }
            Kind::Object => Values::Object(collect!(None, Target(o) => Some(o.id()))),
            Kind::Text => {
                let (mut offsets, mut bytes) = (Vec::with_capacity(n + 1), vec![]);
                offsets.push(0);
                each(&mut |v| {
                    let text = match v {
                        Some(Found::Value(Value::Text(t) | Value::LangText { text: t, .. })) => {
                            Some(t)
                        }
                        _ => None,
                    };
                    bytes.extend_from_slice(text.unwrap_or_default().as_bytes());
                    offsets.push(bytes.len() as i64);
                    text.is_some()
                });
                Values::Text { offsets, bytes }
            }
        };
        Column {
            values,
            validity,
            invalid,
        }
    }

    fn value<'d>(&self, object: Object<'d>) -> Option<Found<'d>> {
        let mut at = Found::Target(object);
        for step in &self.steps {
            at = step.iter().find_map(|p| match (at, p) {
                (Found::Target(o), PropertyId::End(e)) => o.target(*e).map(Found::Target),
                (Found::Target(o), PropertyId::Attribute(a)) => o.get(*a).map(Found::Value),
                (Found::Value(Value::Compound(c)), PropertyId::Attribute(a)) => {
                    c.get(*a).map(Found::Value)
                }
                _ => None,
            })?;
        }
        Some(at)
    }
}

/// Where a path has led so far.
#[derive(Clone, Copy)]
enum Found<'d> {
    Target(Object<'d>),
    Value(Value<'d>),
}
