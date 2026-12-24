// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
use crate::core::{Cell, Stmt, StmtValue, Tab, of_row};
use crate::{Dataset, ObjectId};
use cimhare_meta::{AttrId, ClassId, EndId, LiteralId, PropertyId};
use std::fmt;

/// One value of an attribute.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub enum Value<'d> {
    /// `Float` and `Decimal`. The spelling in the file is not kept.
    Float(f64),
    /// `Integer`.
    Integer(i64),
    /// `Boolean`.
    Boolean(bool),
    /// Text, and all datatypes kept as text: dates, durations, IRIs.
    Text(&'d str),
    /// Text with a language tag.
    LangText {
        /// The text.
        text: &'d str,
        /// Language tag, for example `en`.
        language: &'d str,
    },
    /// Enumeration literal.
    Literal(LiteralId),
    /// Compound value, for example a street address.
    Compound(Compound<'d>),
    /// Text that is not valid for the datatype, such as `abc` for a float. For an enumeration it is the
    /// IRI of the unknown literal.
    Invalid(&'d str),
}

/// A compound value. It has attributes but no identity. Two are equal if their values are.
#[derive(Clone, Copy)]
pub struct Compound<'d> {
    pub(crate) ds: &'d Dataset,
    pub(crate) table: u32,
    pub(crate) row: u32,
}

impl<'d> Compound<'d> {
    fn tab(self) -> &'d Tab {
        &self.ds.core.compounds[self.table as usize]
    }
    /// The compound class, as declared by the attribute.
    pub fn class(self) -> Option<ClassId> {
        self.tab().class
    }
    /// Value of one attribute, possibly a nested compound.
    pub fn get(self, attribute: AttrId) -> Option<Value<'d>> {
        let c = self.tab().col(PropertyId::Attribute(attribute))?;
        c.cells(self.row).next().map(|x| self.ds.value(x))
    }
    /// All values present. An attribute with several values comes several times.
    pub fn values(self) -> impl Iterator<Item = (AttrId, Value<'d>)> {
        self.tab()
            .attributes(self.row)
            .map(move |(a, c)| (a, self.ds.value(c)))
    }
    /// Properties that the profile set does not declare.
    pub fn undeclared(self) -> impl Iterator<Item = Statement<'d>> {
        of_row(&self.tab().undeclared, self.row)
            .iter()
            .map(move |(_, s)| self.ds.statement(s))
    }
    /// Everything in the compound, for writers.
    pub fn entries(self) -> impl Iterator<Item = Entry<'d>> {
        self.ds.entries(self.tab(), self.row)
    }
}

impl PartialEq for Compound<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.class() == other.class()
            && same_values(self.values().collect(), other.values().collect())
            && same_in_any_order(
                &self.undeclared().collect::<Vec<_>>(),
                &other.undeclared().collect::<Vec<_>>(),
                |a, b| a == b,
            )
    }
}

impl fmt::Debug for Compound<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let set = self.ds.profile_set();
        f.debug_map()
            .entries(
                self.values()
                    .map(|(a, v)| (set.attribute(a).local_name(), v)),
            )
            .finish()
    }
}

/// Whether each one of `a` has one of its own in `b`, and the other way round.
pub(crate) fn same_in_any_order<T>(a: &[T], b: &[T], same: impl Fn(&T, &T) -> bool) -> bool {
    let mut rest: Vec<&T> = b.iter().collect();
    a.len() == b.len()
        && a.iter().all(|x| {
            let at = rest.iter().position(|y| same(x, y));
            at.map(|at| rest.remove(at)).is_some()
        })
}

/// Same values whatever their order. Two NaN are the same.
pub(crate) fn same_values(
    mut a: Vec<(AttrId, Value<'_>)>,
    mut b: Vec<(AttrId, Value<'_>)>,
) -> bool {
    a.sort_by_key(|x| x.0);
    b.sort_by_key(|x| x.0);
    a.len() == b.len()
        && a.iter().all(|x| {
            b.iter().filter(|y| same(x, y)).count() == a.iter().filter(|y| same(x, y)).count()
        })
}
fn same(a: &(AttrId, Value<'_>), b: &(AttrId, Value<'_>)) -> bool {
    a.0 == b.0
        && match (a.1, b.1) {
            (Value::Float(x), Value::Float(y)) => x == y || (x.is_nan() && y.is_nan()),
            (x, y) => x == y,
        }
}

impl Dataset {
    pub(crate) fn value(&self, c: Cell) -> Value<'_> {
        let s = |i| self.core.strings.get(i);
        match c {
            Cell::Float(x) => Value::Float(x),
            Cell::Integer(x) => Value::Integer(x),
            Cell::Boolean(x) => Value::Boolean(x),
            Cell::Text(i) => Value::Text(s(i)),
            Cell::Lang(t, l) => Value::LangText {
                text: s(t),
                language: s(l),
            },
            Cell::Literal(l) => Value::Literal(l),
            Cell::Invalid(i) => Value::Invalid(s(i)),
            Cell::Compound { table, row } => Value::Compound(Compound {
                ds: self,
                table,
                row,
            }),
            // attribute columns have no such cells
            Cell::Empty | Cell::Object(_) => Value::Invalid(""),
        }
    }
    pub(crate) fn statement<'d>(&'d self, x: &'d Stmt) -> Statement<'d> {
        let s = |i| self.core.strings.get(i);
        let value = match &x.value {
            StmtValue::Object(o) => StatementValue::Object(*o),
            StmtValue::Iri(i) => StatementValue::Iri(s(*i)),
            StmtValue::Text(t, d, l) => StatementValue::Text {
                text: s(*t),
                datatype: d.map(s),
                language: l.map(s),
            },
            StmtValue::Nested(v) => {
                StatementValue::Nested(v.iter().map(|x| self.statement(x)).collect())
            }
        };
        Statement {
            predicate: s(x.predicate),
            value,
        }
    }
}

impl Tab {
    pub(crate) fn attributes(&self, row: u32) -> impl Iterator<Item = (AttrId, Cell)> + '_ {
        self.cols
            .iter()
            .filter_map(|c| match c.property {
                PropertyId::Attribute(a) => Some((a, c)),
                PropertyId::End(_) => None,
            })
            .flat_map(move |(a, c)| c.cells(row).map(move |x| (a, x)))
    }
}

/// One thing a fragment or compound says, as it was written.
#[derive(Clone, PartialEq, Debug)]
#[non_exhaustive]
pub enum Entry<'d> {
    /// A value of an attribute.
    Attribute {
        /// The attribute.
        attribute: AttrId,
        /// The value.
        value: Value<'d>,
        /// Text of an integer or boolean that is not written the usual way, such as `007`.
        source_text: Option<&'d str>,
    },
    /// A reference to another object.
    Reference {
        /// The end as written.
        end: EndId,
        /// The target, possibly unresolved.
        target: ObjectId,
    },
    /// A property that the profile set does not declare.
    Undeclared(Statement<'d>),
}

impl Dataset {
    pub(crate) fn entries<'d>(&'d self, tab: &'d Tab, row: u32) -> impl Iterator<Item = Entry<'d>> {
        let declared = tab.cols.iter().flat_map(move |c| {
            let source = move || of_row(&c.source, row).first();
            (0..)
                .zip(c.cells(row))
                .filter_map(move |(i, x)| match (c.property, x) {
                    (PropertyId::End(end), Cell::Object(target)) => {
                        Some(Entry::Reference { end, target })
                    }
                    (PropertyId::End(_), _) => None,
                    (PropertyId::Attribute(attribute), x) => Some(Entry::Attribute {
                        attribute,
                        value: self.value(x),
                        source_text: source()
                            .filter(|_| i == 0 && matches!(x, Cell::Integer(_) | Cell::Boolean(_)))
                            .map(|(_, s)| self.core.strings.get(*s)),
                    }),
                })
        });
        let undeclared = of_row(&tab.undeclared, row).iter();
        declared.chain(undeclared.map(|(_, s)| Entry::Undeclared(self.statement(s))))
    }
}

/// A property that the profile set does not declare, or a header property.
#[derive(Clone, PartialEq, Debug)]
pub struct Statement<'d> {
    /// Full IRI of the property.
    pub predicate: &'d str,
    /// Its value.
    pub value: StatementValue<'d>,
}

/// Value of a [`Statement`]. Nested elements are equal if they have the same properties in any order.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum StatementValue<'d> {
    /// `rdf:resource` to an object. The object may be unresolved.
    Object(ObjectId),
    /// `rdf:resource` to anything else, such as an unknown enumeration literal.
    Iri(&'d str),
    /// Text, with its datatype or language if the file gives one.
    Text {
        /// The text.
        text: &'d str,
        /// Datatype IRI.
        datatype: Option<&'d str>,
        /// Language tag.
        language: Option<&'d str>,
    },
    /// Nested element without identity.
    Nested(Vec<Statement<'d>>),
}
impl PartialEq for StatementValue<'_> {
    fn eq(&self, other: &Self) -> bool {
        use StatementValue::*;
        match (self, other) {
            (Object(a), Object(b)) => a == b,
            (Iri(a), Iri(b)) => a == b,
            (
                Text {
                    text,
                    datatype,
                    language,
                },
                Text {
                    text: t,
                    datatype: d,
                    language: l,
                },
            ) => (text, datatype, language) == (t, d, l),
            (Nested(a), Nested(b)) => same_in_any_order(a, b, |x, y| x == y),
            _ => false,
        }
    }
}
