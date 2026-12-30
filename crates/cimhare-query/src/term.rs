// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! RDF terms as the view keeps them: small, and equal exactly if they are the same term.

use cimhare_meta::{ClassId, LiteralId, Primitive, PropertyId};
use cimhare_store::ObjectId;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::Arc;

pub(crate) const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub(crate) const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
pub(crate) const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
pub(crate) const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
pub(crate) const SUB_CLASS_OF: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";

/// Text of the dataset, or of the query.
#[derive(Clone, Debug)]
pub(crate) enum Str<'d> {
    Ref(&'d str),
    Own(Arc<str>),
}
impl Deref for Str<'_> {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Str::Ref(s) => s,
            Str::Own(s) => s,
        }
    }
}
impl PartialEq for Str<'_> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}
impl Eq for Str<'_> {}
impl Hash for Str<'_> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        (**self).hash(h);
    }
}
impl From<String> for Str<'_> {
    fn from(s: String) -> Self {
        Str::Own(s.into())
    }
}

/// An `xsd:float`: kept as the store has it, the same term if the 32 bits are that the type has. Also stands
/// for `xsd:double`, in which the evaluator calculates.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Float(pub f64);
impl Float {
    fn bits(self) -> u32 {
        let x = self.0 as f32;
        if x.is_nan() { f32::NAN } else { x }.to_bits()
    }
}
impl PartialEq for Float {
    fn eq(&self, other: &Self) -> bool {
        self.bits() == other.bits()
    }
}
impl Eq for Float {}
impl Hash for Float {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.bits().hash(h);
    }
}

/// An `xsd:decimal`: kept as the store has it, compared with the 18 digits after the point that the evaluator
/// has.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Decimal {
    Exact(oxsdatatypes::Decimal, f64),
    /// Too large for the other.
    Large(f64),
}
impl Decimal {
    /// `None` if it is not a number, or infinite.
    pub fn new(x: f64) -> Option<Decimal> {
        // the shortest text: 0.1 is one tenth
        x.is_finite().then(|| {
            let exact = x.to_string().parse();
            match exact.or_else(|_| format!("{x:.18}").parse()) {
                Ok(d) => Decimal::Exact(d, x),
                Err(_) => Decimal::Large(x),
            }
        })
    }
    fn parse(s: &str) -> Option<Decimal> {
        match s.parse::<oxsdatatypes::Decimal>() {
            Ok(d) => Some(d.into()),
            Err(_) if s.contains(['e', 'E']) => None,
            Err(_) => Decimal::new(parse_number(s)?),
        }
    }
    pub fn text(self) -> String {
        match self {
            Decimal::Exact(d, x) if Decimal::from(d).value() == x => d.to_string(),
            Decimal::Exact(_, x) | Decimal::Large(x) => number(x),
        }
    }
    pub fn value(self) -> f64 {
        match self {
            Decimal::Exact(_, x) | Decimal::Large(x) => x,
        }
    }
}
impl From<oxsdatatypes::Decimal> for Decimal {
    fn from(d: oxsdatatypes::Decimal) -> Self {
        Decimal::Exact(d, d.to_string().parse().unwrap_or(f64::NAN))
    }
}
impl PartialEq for Decimal {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Decimal::Exact(a, _), Decimal::Exact(b, _)) => a == b,
            (Decimal::Large(a), Decimal::Large(b)) => a == b,
            _ => false,
        }
    }
}
impl Eq for Decimal {}
impl Hash for Decimal {
    fn hash<H: Hasher>(&self, h: &mut H) {
        match self {
            Decimal::Exact(d, _) => d.hash(h),
            Decimal::Large(x) => x.to_bits().hash(h),
        }
    }
}

/// An `xsd:dateTime`: kept as written, the same term if it is the same time in the same time zone.
#[derive(Clone, Debug)]
pub(crate) struct DateTime<'d> {
    pub text: Str<'d>,
    pub value: oxsdatatypes::DateTime,
}
impl PartialEq for DateTime<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.value.is_identical_with(other.value)
    }
}
impl Eq for DateTime<'_> {}
impl Hash for DateTime<'_> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.value.hash(h);
    }
}

/// A language tag: as written, but equal in any case.
#[derive(Clone, Debug)]
pub(crate) struct Language<'d>(pub Str<'d>);
impl PartialEq for Language<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}
impl Eq for Language<'_> {}
impl Hash for Language<'_> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        for b in self.0.bytes() {
            b.to_ascii_lowercase().hash(h);
        }
    }
}

/// Where a blank node comes from. `path` leads to a nested element.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Blank {
    pub root: Root,
    pub path: Arc<[u32]>,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Root {
    /// The header of an instance; without a path, the model itself if it has no id.
    Header(u32),
    Compound(u32, u32),
    Fragment(u32, u32),
}
impl Blank {
    pub fn inside(&self, at: usize) -> Blank {
        let path = self.path.iter().copied().chain([at as u32]).collect();
        Blank { path, ..*self }
    }
    pub fn label(&self) -> String {
        let mut s = match self.root {
            Root::Header(i) => format!("h{i}"),
            Root::Compound(t, r) => format!("c{t}x{r}"),
            Root::Fragment(t, r) => format!("f{t}x{r}"),
        };
        for p in self.path.iter() {
            s += &format!("n{p}");
        }
        s
    }
    pub fn from_label(s: &str) -> Option<Blank> {
        let mut parts = s.get(1..)?.split('n');
        let root = parts.next()?;
        let pair = || {
            let (t, r) = root.split_once('x')?;
            Some((t.parse().ok()?, r.parse().ok()?))
        };
        let root = match s.as_bytes().first()? {
            b'h' => Root::Header(root.parse().ok()?),
            b'c' => pair().map(|(t, r)| Root::Compound(t, r))?,
            b'f' => pair().map(|(t, r)| Root::Fragment(t, r))?,
            _ => return None,
        };
        let path: Result<_, _> = parts.map(str::parse).collect();
        let blank = Blank {
            root,
            path: path.ok()?,
        };
        (blank.label() == s).then_some(blank)
    }
}

#[derive(PartialEq, Eq, Hash, Debug)]
pub(crate) enum Term<'d> {
    // IRIs: each one is always the first of these that it can be
    Object(ObjectId),
    /// A model, as its position among those of the view.
    Model(u32),
    Type,
    SubClassOf,
    Class(ClassId),
    Property(PropertyId),
    Literal(LiteralId),
    Iri(Str<'d>),

    Blank(Blank),

    Float(Float),
    Decimal(Decimal),
    Integer(i64),
    Boolean(bool),
    /// Not in place, as it would make all terms larger.
    DateTime(Arc<DateTime<'d>>),
    /// Text, and values that are not valid for their type. The primitive is one that has its own name in
    /// XSD: see [`xsd`].
    Text(Str<'d>, Primitive),
    Lang(Str<'d>, Language<'d>),
    /// Literals of other types, and blank nodes made by the query.
    Other(Arc<oxrdf::Term>),
}

/// Also looks at the time limit: see [`limit`](crate::limit).
impl Clone for Term<'_> {
    fn clone(&self) -> Self {
        crate::limit::check();
        match self {
            Term::Object(o) => Term::Object(*o),
            Term::Model(m) => Term::Model(*m),
            Term::Type => Term::Type,
            Term::SubClassOf => Term::SubClassOf,
            Term::Class(c) => Term::Class(*c),
            Term::Property(p) => Term::Property(*p),
            Term::Literal(l) => Term::Literal(*l),
            Term::Iri(i) => Term::Iri(i.clone()),
            Term::Blank(b) => Term::Blank(b.clone()),
            Term::Float(x) => Term::Float(*x),
            Term::Decimal(x) => Term::Decimal(*x),
            Term::Integer(i) => Term::Integer(*i),
            Term::Boolean(b) => Term::Boolean(*b),
            Term::DateTime(t) => Term::DateTime(Arc::clone(t)),
            Term::Text(t, p) => Term::Text(t.clone(), *p),
            Term::Lang(t, l) => Term::Lang(t.clone(), l.clone()),
            Term::Other(t) => Term::Other(Arc::clone(t)),
        }
    }
}

/// Name in XSD.
pub(crate) fn xsd(p: Primitive) -> &'static str {
    match p {
        Primitive::Float => "float",
        Primitive::Decimal => "decimal",
        Primitive::Integer => "integer",
        Primitive::Boolean => "boolean",
        Primitive::DateTime => "dateTime",
        Primitive::Date => "date",
        Primitive::Time => "time",
        Primitive::Duration => "duration",
        Primitive::MonthDay => "gMonthDay",
        Primitive::Iri => "anyURI",
        _ => "string",
    }
}
/// The other way.
fn primitive(datatype: &str) -> Option<Primitive> {
    Some(match datatype.strip_prefix(XSD)? {
        "float" | "double" => Primitive::Float,
        "decimal" => Primitive::Decimal,
        "integer" => Primitive::Integer,
        "boolean" => Primitive::Boolean,
        "dateTime" => Primitive::DateTime,
        "date" => Primitive::Date,
        "time" => Primitive::Time,
        "duration" => Primitive::Duration,
        "gMonthDay" => Primitive::MonthDay,
        "anyURI" => Primitive::Iri,
        "string" => Primitive::String,
        _ => return None,
    })
}

/// A number as XSD writes it.
pub(crate) fn number(x: f64) -> String {
    if x.is_infinite() {
        return if x > 0.0 { "INF" } else { "-INF" }.into();
    }
    x.to_string()
}
fn parse_number(s: &str) -> Option<f64> {
    match s {
        "INF" | "+INF" => Some(f64::INFINITY),
        "-INF" => Some(f64::NEG_INFINITY),
        "NaN" => Some(f64::NAN),
        // the words that Rust knows are not those of XSD
        _ if s.contains(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E')) => None,
        _ => s.parse().ok(),
    }
}

/// What `STR` gives for a value that is written like this. `None` for text that is not valid for the type.
pub(crate) fn str_of(text: &str, p: Primitive) -> Option<String> {
    Some(match Term::literal(Str::Ref(text), p) {
        Term::Float(x) => oxsdatatypes::Double::from(x.0).to_string(),
        Term::Decimal(Decimal::Exact(d, _)) => d.to_string(),
        Term::Integer(i) => i.to_string(),
        Term::Boolean(b) => b.to_string(),
        Term::DateTime(t) => t.value.to_string(),
        _ => return None,
    })
}

/// How a number or Boolean appears if all values are text. `None` for other values.
pub(crate) fn text_of(text: &str, p: Primitive) -> Option<String> {
    Some(match Term::literal(Str::Ref(text), p) {
        Term::Float(x) => number(x.0),
        Term::Decimal(x) => number(x.value()),
        Term::Integer(i) => i.to_string(),
        Term::Boolean(b) => b.to_string(),
        _ => return None,
    })
}

impl<'d> Term<'d> {
    /// A literal of a primitive type. Text that is not valid for the type stays as it is.
    pub fn literal(text: Str<'d>, p: Primitive) -> Term<'d> {
        let trimmed = text.trim();
        let value = match p {
            Primitive::Float => parse_number(trimmed).map(|x| Term::Float(Float(x))),
            Primitive::Decimal => Decimal::parse(trimmed).map(Term::Decimal),
            Primitive::Integer => trimmed.parse().ok().map(Term::Integer),
            Primitive::Boolean => match trimmed {
                "true" | "1" => Some(Term::Boolean(true)),
                "false" | "0" => Some(Term::Boolean(false)),
                _ => None,
            },
            Primitive::DateTime => trimmed.parse().ok().map(|value| {
                let text = text.clone();
                Term::DateTime(DateTime { text, value }.into())
            }),
            _ => None,
        };
        let named = primitive(&format!("{XSD}{}", xsd(p))).unwrap_or(Primitive::String);
        value.unwrap_or(Term::Text(text, named))
    }
    /// A literal with the IRI of its type.
    pub fn typed(text: Str<'d>, datatype: &str) -> Term<'d> {
        match primitive(datatype) {
            Some(p) => Term::literal(text, p),
            None => {
                let datatype = oxrdf::NamedNode::new_unchecked(datatype);
                let l = oxrdf::Literal::new_typed_literal(&*text, datatype);
                Term::Other(Arc::new(l.into()))
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn size() {
        // joins and sorts copy many
        assert!(size_of::<Term<'_>>() <= 48);
    }

    #[test]
    fn literals() {
        let t = |s: &'static str, d: &str| Term::typed(Str::Ref(s), &format!("{XSD}{d}"));
        assert_eq!(t("150.00", "float"), t("150", "float"));
        assert_ne!(t("150", "float"), t("150", "integer"));
        assert_eq!(t("0.1", "float"), t("0.10000000001", "float"));
        assert_ne!(t("0.1", "decimal"), t("0.10000000001", "decimal"));
        assert_eq!(t("007", "integer"), t("7", "integer"));
        assert_eq!(t("1", "boolean"), t("true", "boolean"));
        assert_eq!(t("NaN", "float"), t("NaN", "float"));
        for (s, d) in [("inf", "float"), ("1e3", "decimal"), ("abc", "float")] {
            assert!(matches!(t(s, d), Term::Text(..)), "{s}");
        }
        assert_eq!(t("1", "double"), t("1", "float"));
        assert!(matches!(t("1", "long"), Term::Other(_)));
        let digits = ["1234567890.123456789", "1234567890.123456788"].map(|s| t(s, "decimal"));
        assert_ne!(digits[0], digits[1]);
        for x in [0.1, -2.5, 1e30, 1e-30, 0.0] {
            assert_eq!(Decimal::new(x).map(Decimal::value), Some(x));
        }
        let price = Term::Decimal(Decimal::new(0.0033333333333333335).unwrap());
        assert_eq!(price, t("0.003333333333333334", "decimal"));
        let times = [
            "2021-03-25T15:30:00.000Z",
            "2021-03-25T15:30:00Z",
            "2021-03-25T16:30:00+01:00",
        ];
        let times = times.map(|s| t(s, "dateTime"));
        assert!(times[0] == times[1] && times[0] != times[2]);
        let long = format!("1{}", "0".repeat(30));
        assert_eq!(
            Term::Decimal(Decimal::new(1e30).unwrap()),
            t(long.leak(), "decimal")
        );
        let lang = |l| Term::Lang(Str::Ref("a"), Language(Str::Ref(l)));
        assert_eq!(lang("en-GB"), lang("en-gb"));
    }

    #[test]
    fn labels() {
        let mut b = Blank {
            root: Root::Compound(3, 41),
            path: [].into(),
        };
        for _ in 0..3 {
            assert_eq!(Blank::from_label(&b.label()), Some(b.clone()));
            b = b.inside(12);
        }
        for s in ["", "c", "c1", "h01", "f1x2n", "x1", "é"] {
            assert_eq!(Blank::from_label(s), None, "{s}");
        }
    }
}
