// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Values, tables and messages as text and JSON.

use cimhare::io::{Loaded, Warning};
use cimhare::meta::PropertyId;
use cimhare::names;
use cimhare::store::{Dataset, Fragment, ObjectId, Problem, Statement, StatementValue, Value};
use serde_json::{Map, Value as Json, json};
use std::io::{self, Write};

/// Longest list in text output. JSON has everything.
pub(crate) const SHOWN: usize = 20;

/// An error with its causes, unless it has them already.
pub(crate) fn error(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut cause = e.source();
    while let Some(c) = cause {
        let more = c.to_string();
        if !text.contains(&more) {
            text = format!("{text}: {more}");
        }
        cause = c.source();
    }
    text
}

/// `1,234,567`.
pub(crate) fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
/// `1 file`, `2 files`.
pub(crate) fn count(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", number(n), if n == 1 { one } else { many })
}

/// Rows with aligned cells. `right` says which cells are numbers.
pub(crate) fn table(out: &mut dyn Write, rows: &[Vec<String>], right: &[usize]) -> io::Result<()> {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let width = |c: usize| {
        let cells = rows.iter().filter_map(|r| r.get(c));
        cells.map(|t| t.chars().count()).max().unwrap_or(0)
    };
    let widths: Vec<_> = (0..columns).map(width).collect();
    for r in rows {
        let cell = |(c, text): (usize, &String)| match right.contains(&c) {
            true => format!("{text:>0$}", widths[c]),
            false => format!("{text:<0$}", widths[c]),
        };
        let line: Vec<_> = r.iter().enumerate().map(cell).collect();
        writeln!(out, "  {}", line.join("  ").trim_end())?;
    }
    Ok(())
}
/// Says how many rows were left out.
pub(crate) fn more(out: &mut dyn Write, all: usize) -> io::Result<()> {
    match all.checked_sub(SHOWN) {
        None | Some(0) => Ok(()),
        Some(n) => writeln!(out, "  … and {} more; --json gives all", number(n)),
    }
}

pub(crate) fn json(out: &mut dyn Write, v: &impl serde::Serialize) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut *out, v)?;
    writeln!(out)
}

// --- warnings

/// All warnings as text: those of files, then those found when the files were put together.
pub(crate) fn warnings(l: &Loaded) -> Vec<String> {
    let of_files = l.warnings.iter().map(Warning::to_string);
    let of_all = l
        .problems
        .iter()
        .map(|p| format!("{}: {}", file(&l.dataset, p), p.message));
    let of_differences = l.conflicts.iter().map(ToString::to_string);
    of_files.chain(of_all).chain(of_differences).collect()
}
pub(crate) fn warnings_json(l: &Loaded) -> Json {
    let of_files = l.warnings.iter().map(|w| {
        json!({
            "kind": format!("{:?}", w.kind), "file": w.location.source, "line": w.location.line,
            "message": w.message, "count": w.count,
        })
    });
    let of_all = l.problems.iter().map(|p| {
        json!({
            "kind": format!("{:?}", p.kind), "file": file(&l.dataset, p), "line": null,
            "message": p.message, "count": 1,
        })
    });
    of_files.chain(of_all).collect()
}
fn file<'d>(ds: &'d Dataset, p: &Problem) -> &'d str {
    &ds.instance(p.instance).info().name
}
/// For commands whose result is something else.
pub(crate) fn print_warnings(l: &Loaded) {
    let all = warnings(l);
    for w in all.iter().take(SHOWN) {
        eprintln!("{w}");
    }
    if all.len() > SHOWN {
        eprintln!("… and {} more warnings", number(all.len() - SHOWN));
    }
}

// --- values

/// Qualified name of a property.
pub(crate) fn property(ds: &Dataset, p: PropertyId) -> String {
    names::local(names::iri(ds.profile_set(), p)).to_owned()
}
/// Class and identifier, such as `Terminal urn:uuid:…`.
pub(crate) fn object(ds: &Dataset, id: ObjectId) -> String {
    let o = ds.object_by_id(id);
    let class = match o.class() {
        Some(c) => c.local_name(),
        None if o.is_resolved() => "(unknown class)",
        None => "(unresolved)",
    };
    format!("{class} {}", o.iri())
}

pub(crate) fn value(ds: &Dataset, v: Value<'_>) -> Json {
    match v {
        // JSON has no NaN or infinity
        Value::Float(x) if !x.is_finite() => json!(x.to_string()),
        Value::Float(x) => json!(x),
        Value::Integer(x) => json!(x),
        Value::Boolean(x) => json!(x),
        Value::Text(t) => json!(t),
        Value::LangText { text, language } => json!({ "text": text, "language": language }),
        Value::Literal(l) => json!(ds.profile_set().literal(l).local_name()),
        Value::Invalid(t) => json!({ "invalid": t }),
        Value::Compound(c) => {
            let mut all = Map::new();
            for (a, v) in c.values() {
                push(
                    &mut all,
                    property(ds, PropertyId::Attribute(a)),
                    value(ds, v),
                );
            }
            for s in c.undeclared() {
                push(&mut all, s.predicate.into(), statement(ds, &s));
            }
            Json::Object(all)
        }
        v => json!(format!("{v:?}")),
    }
}
pub(crate) fn reference(ds: &Dataset, id: ObjectId) -> Json {
    let o = ds.object_by_id(id);
    json!({ "object": o.iri(), "class": o.class().map(|c| c.local_name()) })
}
pub(crate) fn statement(ds: &Dataset, s: &Statement<'_>) -> Json {
    match &s.value {
        StatementValue::Object(o) => reference(ds, *o),
        StatementValue::Iri(i) => json!(i),
        StatementValue::Text { text, language, .. } => match language {
            Some(l) => json!({ "text": text, "language": l }),
            None => json!(text),
        },
        StatementValue::Nested(inner) => {
            let mut all = Map::new();
            for s in inner {
                push(&mut all, s.predicate.into(), statement(ds, s));
            }
            Json::Object(all)
        }
        v => json!(format!("{v:?}")),
    }
}
/// Name and value of all that a file says about an object.
pub(crate) fn entries(ds: &Dataset, f: Fragment<'_>) -> Vec<(String, Json)> {
    let name = |p| property(ds, p);
    let mut all: Vec<_> = f
        .attributes()
        .map(|(a, v)| (name(PropertyId::Attribute(a)), value(ds, v)))
        .collect();
    all.extend(
        f.references()
            .map(|(e, o)| (name(PropertyId::End(e)), reference(ds, o))),
    );
    all.extend(
        f.undeclared()
            .map(|s| (s.predicate.to_owned(), statement(ds, &s))),
    );
    all
}
/// Adds a value; several with one name become a list.
pub(crate) fn push(map: &mut Map<String, Json>, name: String, v: Json) {
    match map.get_mut(&name) {
        None => {
            map.insert(name, v);
        }
        Some(Json::Array(all)) => all.push(v),
        Some(one) => *one = json!([one.take(), v]),
    }
}

/// A value for people.
pub(crate) fn text(v: &Json) -> String {
    let object = |v: &Json| {
        let target = v.get("object")?.as_str()?;
        Some(match v.get("class")?.as_str() {
            Some(class) => format!("→ {class} {target}"),
            None => format!("→ {target}"),
        })
    };
    let one = |key: &str| v.get(key).and_then(Json::as_str);
    match v {
        Json::String(s) => s.clone(),
        Json::Null => String::new(),
        _ => object(v)
            .or_else(|| one("invalid").map(|t| format!("{t} (not valid)")))
            .or_else(|| Some(format!("{} ({})", one("text")?, one("language")?)))
            .unwrap_or_else(|| v.to_string()),
    }
}
/// A field of a CSV file.
pub(crate) fn csv(text: &str) -> String {
    match text.contains([',', '"', '\n', '\r']) {
        true => format!("\"{}\"", text.replace('"', "\"\"")),
        false => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        let all = [0, 999, 1000, 1234567].map(number);
        assert_eq!(all, ["0", "999", "1,000", "1,234,567"]);
        assert_eq!(csv("a"), "a");
        assert_eq!(csv("a,\"b\""), "\"a,\"\"b\"\"\"");
        let mut m = Map::new();
        for i in 0..3 {
            push(&mut m, "x".into(), json!(i));
        }
        assert_eq!(Json::Object(m), json!({ "x": [0, 1, 2] }));
    }
}
