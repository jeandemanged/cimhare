// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! `cimhare profiles`

use crate::show::{self, number, SHOWN};
use crate::{Common, Failure, Outcome};
use serde_json::{json, Value as Json};
use std::io::Write;

pub(crate) fn run(common: &Common, out: &mut dyn Write) -> Result<Outcome, Failure> {
    let sets = common.profile_sets()?;
    if common.json {
        let mut all = vec![];
        for (set, diagnostics) in &sets {
            let mut description = vec![];
            set.write_json(&mut description)?;
            let description: Json = serde_json::from_slice(&description)?;
            let diagnostics: Vec<_> = diagnostics.iter().map(ToString::to_string).collect();
            all.push(json!({
                "name": set.name(), "diagnostics": diagnostics, "description": description,
            }));
        }
        show::json(out, &json!({ "profile_sets": all }))?;
        return Ok(Outcome::Fine);
    }
    for (set, diagnostics) in &sets {
        writeln!(
            out,
            "{}: {} classes, {} attributes, {} associations, {} enumerations",
            set.name(),
            number(set.classes().len()),
            number(set.attributes().len()),
            number(set.ends().len() / 2),
            number(set.enumerations().len()),
        )?;
        let text = |t: Option<&str>| t.unwrap_or("-").to_owned();
        let row = |p: cimhare::meta::Profile<'_>| {
            vec![text(p.keyword()), p.title().to_owned(), text(p.version())]
        };
        show::table(out, &set.profiles().map(row).collect::<Vec<_>>(), &[])?;
        if !diagnostics.is_empty() {
            writeln!(
                out,
                "Repaired in the RDFS files: {}",
                number(diagnostics.len())
            )?;
            for d in diagnostics.iter().take(SHOWN) {
                writeln!(out, "  {d}")?;
            }
            show::more(out, diagnostics.len())?;
        }
    }
    Ok(Outcome::Fine)
}
