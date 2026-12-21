// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! `cimhare inspect`

use crate::show::{self, SHOWN, count, number};
use crate::{Common, Failure, Outcome};
use cimhare::columns::{self, Column, Values};
use cimhare::io::{self, Header, Input, Loaded};
use cimhare::meta::{ClassId, PropertyId};
use cimhare::names;
use cimhare::store::{Dataset, ObjectId};
use clap::Args;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

/// The property shown next to an identifier, if the class has it.
const LABEL: &str = "name";

#[derive(Args)]
pub(crate) struct Options {
    /// Files, zips or directories
    #[arg(required = true, value_name = "INPUT")]
    inputs: Vec<PathBuf>,
    /// Only the headers; needs no profiles and also works for difference models
    #[arg(long, group = "view")]
    header: bool,
    /// One object: its values by file, and what refers to it
    #[arg(long, group = "view", value_name = "ID")]
    object: Option<String>,
    /// The objects of a class and its subclasses
    #[arg(long, group = "view", value_name = "NAME")]
    class: Option<String>,
    /// With --class: a CSV table of these properties, such as name,r,BaseVoltage/nominalVoltage
    #[arg(
        long,
        requires = "class",
        value_name = "PATHS",
        value_delimiter = ',',
        conflicts_with_all = ["header", "object", "unresolved", "conflicts"]
    )]
    columns: Vec<String>,
    /// Objects that are referred to but missing
    #[arg(long, group = "view")]
    unresolved: bool,
    /// Values on which files disagree
    #[arg(long, group = "view")]
    conflicts: bool,
}

pub(crate) fn run(o: &Options, common: &Common, out: &mut dyn Write) -> Result<Outcome, Failure> {
    if o.header {
        headers(&o.inputs, common.json, out)?;
        return Ok(Outcome::Fine);
    }
    let l = common.read(&o.inputs)?;
    let ds = &l.dataset;
    let summary = o.object.is_none() && o.class.is_none() && !o.unresolved && !o.conflicts;
    if !summary {
        show::print_warnings(&l);
    }
    if let Some(id) = &o.object {
        object(ds, id, common.json, out)?;
    } else if let Some(name) = &o.class {
        class(ds, name, &o.columns, common.json, out)?;
    } else if o.unresolved {
        unresolved(ds, common.json, out)?;
    } else if o.conflicts {
        conflicts(ds, common.json, out)?;
    } else if common.json {
        show::json(out, &summary_json(&l))?;
    } else {
        summary_text(&l, out)?;
    }
    Ok(Outcome::Fine)
}

// --- headers

fn header_json(h: Option<&Header<'_>>) -> Json {
    h.map_or(Json::Null, |h| {
        json!({
            "id": h.id, "created": h.created, "scenario_time": h.scenario_time, "version": h.version,
            "description": h.description, "modeling_authority_set": h.modeling_authority_set,
            "profiles": h.profiles, "dependent_on": h.dependent_on, "supersedes": h.supersedes,
        })
    })
}
fn headers(inputs: &[PathBuf], json: bool, out: &mut dyn Write) -> Result<(), Failure> {
    let inputs: Vec<_> = inputs.iter().map(Input::path).collect();
    let mut files = vec![];
    io::peek(&inputs, &mut |name, h| {
        files.push((name.to_owned(), header_json(h.as_ref())));
    })?;
    if json {
        let file = |(name, header): &(String, Json)| json!({ "name": name, "header": header });
        let files: Vec<_> = files.iter().map(file).collect();
        return Ok(show::json(out, &json!({ "files": files }))?);
    }
    for (name, header) in &files {
        writeln!(out, "{name}")?;
        let Json::Object(fields) = header else {
            writeln!(out, "  no header")?;
            continue;
        };
        let mut rows = vec![];
        for (field, v) in fields {
            let field = field.replace('_', " ");
            match v {
                Json::Null => {}
                Json::Array(all) => {
                    rows.extend(all.iter().map(|v| vec![field.clone(), show::text(v)]));
                }
                v => rows.push(vec![field, show::text(v)]),
            }
        }
        show::table(out, &rows, &[])?;
    }
    Ok(())
}

// --- summary

/// Number of objects by most specific class, the largest first. `None` if the profiles do not have it.
fn classes(ds: &Dataset) -> Vec<(Option<ClassId>, usize)> {
    let mut all: BTreeMap<Option<ClassId>, usize> = BTreeMap::new();
    for o in ds.objects() {
        *all.entry(o.class().map(|c| c.id())).or_default() += 1;
    }
    let mut all: Vec<_> = all.into_iter().collect();
    all.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    all
}
fn summary_json(l: &Loaded) -> Json {
    let ds = &l.dataset;
    let set = ds.profile_set();
    let files: Vec<_> = ds
        .instances()
        .map(|i| {
            let keywords: Vec<_> = i
                .profiles()
                .map(|p| p.keyword().unwrap_or(p.title()))
                .collect();
            json!({
                "name": i.info().name, "profiles": keywords,
                "header": header_json(Header::of(i).as_ref()), "objects": i.fragments().count(),
            })
        })
        .collect();
    let classes = classes(ds).into_iter().map(|(c, n)| {
        let c = c.map(|c| set.class(c));
        json!({ "name": c.map(|c| c.local_name()), "iri": c.map(|c| c.iri()), "objects": n })
    });
    json!({
        "profile_set": set.name(),
        "files": files,
        "objects": ds.objects().count(),
        "unresolved": ds.unresolved().count(),
        "conflicts": ds.conflicts().count(),
        "classes": classes.collect::<Vec<_>>(),
        "warnings": show::warnings_json(l),
    })
}
fn summary_text(l: &Loaded, out: &mut dyn Write) -> Result<(), Failure> {
    let ds = &l.dataset;
    let set = ds.profile_set();
    writeln!(out, "Profile set   {}", set.name())?;
    writeln!(out, "Files         {}", number(ds.instances().len()))?;
    let file = |i: cimhare::store::Instance<'_>| {
        let keywords: Vec<_> = i
            .profiles()
            .map(|p| p.keyword().unwrap_or(p.title()))
            .collect();
        let header = Header::of(i).unwrap_or_default();
        let version = header
            .version
            .map_or(String::new(), |v| format!("version {v}"));
        vec![
            i.info().name.clone(),
            keywords.join(", "),
            version,
            header.scenario_time.unwrap_or_default().to_owned(),
            count(i.fragments().count(), "object", "objects"),
        ]
    };
    show::table(out, &ds.instances().map(file).collect::<Vec<_>>(), &[4])?;
    writeln!(
        out,
        "Objects       {}   ({} unresolved, {})",
        number(ds.objects().count()),
        number(ds.unresolved().count()),
        count(
            ds.conflicts().count(),
            "value on which files disagree",
            "values on which files disagree"
        ),
    )?;
    writeln!(out, "Classes")?;
    let class = |(c, n): (Option<ClassId>, usize)| {
        let name = c.map_or("(not in the profiles)", |c| set.class(c).local_name());
        vec![name.to_owned(), number(n)]
    };
    let rows: Vec<_> = classes(ds).into_iter().map(class).collect();
    show::table(out, &rows, &[1])?;
    let warnings = show::warnings(l);
    writeln!(out, "Warnings      {}", number(warnings.len()))?;
    for w in warnings.iter().take(SHOWN) {
        writeln!(out, "  {w}")?;
    }
    Ok(show::more(out, warnings.len())?)
}

// --- one object

fn object(ds: &Dataset, id: &str, json: bool, out: &mut dyn Write) -> Result<(), Failure> {
    let o = ds.object(id).ok_or_else(|| format!("no object {id}"))?;
    let files: Vec<_> = o
        .fragments()
        .map(|f| (&f.instance().info().name, show::entries(ds, f)))
        .collect();
    let referrers: Vec<_> = o
        .referrers()
        .map(|(e, r)| (show::property(ds, PropertyId::End(e)), r))
        .collect();
    if json {
        let file = |(name, entries): (&String, Vec<(String, Json)>)| {
            let mut values = Map::new();
            for (name, v) in entries {
                show::push(&mut values, name, v);
            }
            json!({ "name": name, "values": values })
        };
        let referrers = referrers.iter().map(|(name, r)| {
            json!({ "property": name, "object": r.iri(), "class": r.class().map(|c| c.local_name()) })
        });
        let v = json!({
            "object": o.iri(), "class": o.class().map(|c| c.local_name()),
            "files": files.into_iter().map(file).collect::<Vec<_>>(),
            "referrers": referrers.collect::<Vec<_>>(),
        });
        return Ok(show::json(out, &v)?);
    }
    writeln!(out, "{}", show::object(ds, o.id()))?;
    for (name, entries) in &files {
        writeln!(out, "In {name}")?;
        let row = |(name, v): &(String, Json)| vec![name.clone(), show::text(v)];
        show::table(out, &entries.iter().map(row).collect::<Vec<_>>(), &[])?;
    }
    writeln!(
        out,
        "Referred to by {}",
        count(referrers.len(), "object", "objects")
    )?;
    let row = |(name, r): &(String, cimhare::store::Object<'_>)| {
        vec![name.clone(), show::object(ds, r.id())]
    };
    let rows: Vec<_> = referrers.iter().take(SHOWN).map(row).collect();
    show::table(out, &rows, &[])?;
    Ok(show::more(out, referrers.len())?)
}

// --- objects of a class

fn class(
    ds: &Dataset,
    name: &str,
    paths: &[String],
    json: bool,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let set = ds.profile_set();
    let class = names::class(set, name)?;
    let ids: Vec<_> = ds.objects_of(class.id()).map(|o| o.id()).collect();
    let mut paths: Vec<_> = paths.iter().map(|p| p.trim()).collect();
    let csv = !paths.is_empty();
    if !csv && columns::read(ds, Some(class.id()), &[], &[LABEL]).is_ok() {
        paths.push(LABEL);
    }
    let columns = columns::read(ds, Some(class.id()), &ids, &paths)?;
    let iri = |id: &ObjectId| ds.object_by_id(*id).iri();
    if json {
        let object = |(row, id): (usize, &ObjectId)| {
            let mut v = Map::new();
            v.insert("object".into(), iri(id).into());
            for (path, c) in paths.iter().zip(&columns) {
                v.insert((*path).into(), cell(ds, c, row));
            }
            Json::Object(v)
        };
        let objects: Vec<_> = ids.iter().enumerate().map(object).collect();
        let v = json!({ "class": class.local_name(), "objects": objects });
        return Ok(show::json(out, &v)?);
    }
    if csv {
        let header: Vec<_> = ["object"]
            .iter()
            .chain(&paths)
            .map(|p| show::csv(p))
            .collect();
        writeln!(out, "{}", header.join(","))?;
    }
    for (row, id) in ids.iter().enumerate() {
        write!(out, "{}", if csv { show::csv(&iri(id)) } else { iri(id) })?;
        for c in &columns {
            let text = show::text(&cell(ds, c, row));
            match csv {
                true => write!(out, ",{}", show::csv(&text))?,
                false if text.is_empty() => {}
                false => write!(out, "  {text}")?,
            }
        }
        writeln!(out)?;
    }
    Ok(())
}
fn cell(ds: &Dataset, c: &Column, row: usize) -> Json {
    if !c.is_valid(row) {
        return Json::Null;
    }
    match &c.values {
        Values::Float(v) if !v[row].is_finite() => json!(v[row].to_string()),
        Values::Float(v) => json!(v[row]),
        Values::Integer(v) => json!(v[row]),
        Values::Boolean(v) => json!(v[row]),
        Values::Text { offsets, bytes } => {
            let range = offsets[row] as usize..offsets[row + 1] as usize;
            json!(String::from_utf8_lossy(&bytes[range]))
        }
        Values::Literal(v) => json!(v[row].map(|l| ds.profile_set().literal(l).local_name())),
        Values::Object(v) => json!(v[row].map(|o| ds.object_by_id(o).iri())),
        _ => Json::Null,
    }
}

// --- problems

fn unresolved(ds: &Dataset, json: bool, out: &mut dyn Write) -> Result<(), Failure> {
    let mut all: Vec<(String, usize, BTreeMap<String, usize>)> = ds
        .unresolved()
        .map(|o| {
            let mut by: BTreeMap<_, usize> = BTreeMap::new();
            for (e, _) in o.referrers() {
                *by.entry(show::property(ds, PropertyId::End(e)))
                    .or_default() += 1;
            }
            (o.iri(), by.values().sum(), by)
        })
        .collect();
    all.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
    if json {
        let one = |(iri, n, by): &(String, usize, BTreeMap<String, usize>)| json!({ "object": iri, "referrers": n, "properties": by });
        let objects: Vec<_> = all.iter().map(one).collect();
        return Ok(show::json(out, &json!({ "objects": objects }))?);
    }
    writeln!(out, "{} missing", count(all.len(), "object", "objects"))?;
    let row = |(iri, n, by): &(String, usize, BTreeMap<String, usize>)| {
        let by: Vec<_> = by.keys().cloned().collect();
        let n = count(*n, "reference", "references");
        vec![iri.clone(), n, by.join(", ")]
    };
    Ok(show::table(
        out,
        &all.iter().map(row).collect::<Vec<_>>(),
        &[1],
    )?)
}

fn conflicts(ds: &Dataset, json: bool, out: &mut dyn Write) -> Result<(), Failure> {
    let mut all = vec![];
    for c in ds.conflicts() {
        let name = show::property(ds, c.property);
        let mut values = vec![];
        for f in c.object.fragments() {
            let file = &f.instance().info().name;
            let found = show::entries(ds, f).into_iter().filter(|e| e.0 == name);
            values.extend(found.map(|(_, v)| (file, v)));
        }
        all.push((c.object.id(), name, values));
    }
    if json {
        let one = |(id, name, values): &(ObjectId, String, Vec<(&String, Json)>)| {
            let value = |(file, v): &(&String, Json)| json!({ "file": file, "value": v });
            let values: Vec<_> = values.iter().map(value).collect();
            let o = ds.object_by_id(*id);
            let class = o.class().map(|c| c.local_name());
            json!({ "object": o.iri(), "class": class, "property": name, "values": values })
        };
        let conflicts: Vec<_> = all.iter().map(one).collect();
        return Ok(show::json(out, &json!({ "conflicts": conflicts }))?);
    }
    let n = count(all.len(), "value", "values");
    writeln!(out, "{n} on which files disagree")?;
    for (id, name, values) in &all {
        writeln!(out, "{} {name}", show::object(ds, *id))?;
        let row = |(file, v): &(&String, Json)| vec![(*file).clone(), show::text(v)];
        show::table(out, &values.iter().map(row).collect::<Vec<_>>(), &[])?;
    }
    Ok(())
}
