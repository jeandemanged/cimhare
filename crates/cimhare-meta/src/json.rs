// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Canonical JSON dump.

use crate::{Datatype, Multiplicity, ProfileSet, PropertyId};
use serde_json::{Map, Value, json};
use std::io::{self, Write};

fn many(m: Multiplicity) -> String {
    format!(
        "{}..{}",
        m.min,
        m.max.map_or_else(|| "n".to_owned(), |x| x.to_string())
    )
}

/// `serde_json` maps are sorted by key, so the output does not depend on load order.
pub(crate) fn write(s: &ProfileSet, out: &mut dyn Write) -> io::Result<()> {
    let iris = |i: &mut dyn Iterator<Item = &str>| -> Value { i.collect() };
    let classes: Map<_, _> = s
        .classes()
        .map(|c| {
            let v = json!({
                "superclasses": iris(&mut c.superclasses().map(|x| x.iri())),
                "compound": c.is_compound(),
                "stereotypes": iris(&mut c.stereotypes()),
                "documentation": c.documentation(),
            });
            (c.iri().to_owned(), v)
        })
        .collect();
    let attributes: Map<_, _> = s
        .attributes()
        .map(|a| {
            let ty = match a.datatype() {
                Datatype::Primitive(p) => format!("{p:?}"),
                Datatype::Enumeration(e) => s.enumeration(e).iri().to_owned(),
                Datatype::Compound(c) => s.class(c).iri().to_owned(),
            };
            let v = json!({
                "class": a.declaring_class().iri(),
                "type": ty,
                "unit": a.unit().map(|u| json!({ "symbol": u.symbol, "multiplier": u.multiplier })),
                "fixed": a.fixed_value(),
                "default": a.default_value(),
                "stereotypes": iris(&mut a.stereotypes()),
                "documentation": a.documentation(),
            });
            (a.iri().to_owned(), v)
        })
        .collect();
    let ends: Map<_, _> = s
        .ends()
        .map(|e| {
            let v = json!({
                "class": e.declaring_class().iri(),
                "target": e.target_class().iri(),
                "inverse": e.opposite().iri(),
                "exchanged": e.is_exchanged(),
                "aggregate": e.is_aggregate(),
                "stereotypes": iris(&mut e.stereotypes()),
                "documentation": e.documentation(),
            });
            (e.iri().to_owned(), v)
        })
        .collect();
    let enumerations: Map<_, _> = s
        .enumerations()
        .map(|e| (e.iri().to_owned(), iris(&mut e.literals().map(|l| l.iri()))))
        .collect();
    let profiles: Vec<Value> = s
        .profiles()
        .map(|p| {
            let usage: Map<_, _> = p
                .classes()
                .map(|(c, u)| (c.iri().to_owned(), format!("{u:?}").into()))
                .collect();
            let attrs = s
                .attributes()
                .map(|a| (a.iri(), PropertyId::Attribute(a.id())));
            let props = attrs.chain(s.ends().map(|e| (e.iri(), PropertyId::End(e.id()))));
            let mult: Map<_, _> = props
                .filter_map(|(i, id)| Some((i.to_owned(), many(p.multiplicity(id)?).into())))
                .collect();
            let resources: Vec<Value> = p
                .resources()
                .map(|r| {
                    json!({
                        "iri": r.iri(),
                        "role": r.role_iri(),
                        "artifacts": iris(&mut r.artifacts()),
                    })
                })
                .collect();
            json!({
                "iri": p.iri(),
                "keyword": p.keyword(),
                "title": p.title(),
                "version": p.version(),
                "uris": iris(&mut p.uris()),
                "vocabularies": iris(&mut p.vocabularies().map(|v| v.iri())),
                "resources": resources,
                "dependencies": iris(&mut p.dependencies().map(|d| d.title())),
                "classes": usage,
                "multiplicity": mult,
            })
        })
        .collect();
    let namespaces: Map<_, _> = s
        .namespaces()
        .map(|(p, n)| (n.to_owned(), p.into()))
        .collect();
    let all = json!({
        "name": s.name(),
        "namespaces": namespaces,
        "profiles": profiles,
        "classes": classes,
        "attributes": attributes,
        "associationEnds": ends,
        "enumerations": enumerations,
    });
    serde_json::to_writer_pretty(&mut *out, &all)?;
    writeln!(out)
}
