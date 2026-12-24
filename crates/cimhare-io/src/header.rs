// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
use crate::read::read_head;
use crate::write::OwnedValue;
use crate::{Input, ReadError, input};
use cimhare_meta::ProfileId;
use cimhare_store::{
    EditError, Instance, InstanceId, InstanceInfo, Statement, StatementValue, Transaction,
};
use std::sync::Arc;

/// Namespace of `FullModel` and the `Model.` properties.
pub(crate) const MD: &str = "http://iec.ch/TC57/61970-552/ModelDescription/1#";
/// Namespace of `DifferenceModel`.
pub(crate) const DM: &str = "http://iec.ch/TC57/61970-552/DifferenceModel/1#";
/// Namespace of `DifferenceSet`, the difference model of the Network Codes.
pub(crate) const DCATCIM: &str = "https://cim4.eu/ns/dcatcim#";
/// Namespace of DCAT, whose `Dataset` is the other kind of header.
pub(crate) const DCAT: &str = "http://www.w3.org/ns/dcat#";
/// Namespace of Dublin Core terms, which DCAT headers use.
pub(crate) const DCT: &str = "http://purl.org/dc/terms/";

/// A field of the typed header, in either vocabulary.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Field {
    Created,
    ScenarioTime,
    Version,
    Description,
    Authority,
    Profile,
    DependentOn,
    Supersedes,
}

/// The vocabulary of a header: IEC 61970-552 `md:FullModel`, or `dcat:Dataset`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Vocabulary {
    FullModel,
    Dcat,
}

impl Vocabulary {
    const FIELDS: [Field; 8] = [
        Field::Created,
        Field::ScenarioTime,
        Field::Version,
        Field::Description,
        Field::Authority,
        Field::Profile,
        Field::DependentOn,
        Field::Supersedes,
    ];
    /// That of a header, from its statements: DCAT if one uses DCAT or Dublin Core and none uses
    /// `md:`.
    pub fn of<'s>(predicates: impl IntoIterator<Item = &'s str>) -> Vocabulary {
        let mut dcat = false;
        for p in predicates {
            if p.starts_with(MD) {
                return Vocabulary::FullModel;
            }
            dcat |= p.starts_with(DCAT) || p.starts_with(DCT);
        }
        if dcat {
            Vocabulary::Dcat
        } else {
            Vocabulary::FullModel
        }
    }
    /// That of the header of an instance.
    pub fn of_instance(instance: Instance<'_>) -> Vocabulary {
        Vocabulary::of(instance.header().map(|s| s.predicate))
    }
    /// Class of the header.
    pub fn class(self) -> String {
        match self {
            Vocabulary::FullModel => format!("{MD}FullModel"),
            Vocabulary::Dcat => format!("{DCAT}Dataset"),
        }
    }
    /// Predicate of a field.
    pub fn predicate(self, field: Field) -> String {
        match self {
            Vocabulary::FullModel => format!(
                "{MD}Model.{}",
                match field {
                    Field::Created => "created",
                    Field::ScenarioTime => "scenarioTime",
                    Field::Version => "version",
                    Field::Description => "description",
                    Field::Authority => "modelingAuthoritySet",
                    Field::Profile => "profile",
                    Field::DependentOn => "DependentOn",
                    Field::Supersedes => "Supersedes",
                }
            ),
            Vocabulary::Dcat => match field {
                Field::Created => format!("{DCT}issued"),
                Field::ScenarioTime => format!("{DCAT}startDate"),
                Field::Version => format!("{DCAT}version"),
                Field::Description => format!("{DCT}description"),
                Field::Authority => format!("{DCAT}isVersionOf"),
                Field::Profile => format!("{DCT}conformsTo"),
                Field::DependentOn => format!("{DCT}requires"),
                Field::Supersedes => format!("{DCT}replaces"),
            },
        }
    }
    /// Whether the field takes IRIs rather than text.
    pub fn takes_iri(self, field: Field) -> bool {
        match field {
            Field::DependentOn | Field::Supersedes => true,
            Field::Authority | Field::Profile => self == Vocabulary::Dcat,
            _ => false,
        }
    }
    /// The field of a predicate, in either vocabulary.
    pub fn field(predicate: &str) -> Option<Field> {
        // what the headers of the Network Codes can have for `dct:replaces`
        if predicate.strip_prefix(DCAT) == Some("previousVersion") {
            return Some(Field::Supersedes);
        }
        [Vocabulary::FullModel, Vocabulary::Dcat]
            .into_iter()
            .find_map(|v| {
                Self::FIELDS
                    .into_iter()
                    .find(|f| v.predicate(*f) == predicate)
            })
    }
}

/// The model header in typed form, whatever the format and header vocabulary of the file. Text is as
/// written.
///
/// The field docs give the names of IEC 61970-552 (`md:FullModel`), then those of DCAT
/// (`dcat:Dataset`), which NC data and the formats other than CIM/XML use. In DCAT, the scenario time
/// may also be the `dcat:startDate` of a `dct:temporal` period.
#[derive(Clone, PartialEq, Default, Debug)]
#[non_exhaustive]
pub struct Header<'d> {
    /// Model identifier, for example `urn:uuid:…`.
    pub id: &'d str,
    /// `Model.created`, `dct:issued`.
    pub created: Option<&'d str>,
    /// `Model.scenarioTime`, `dcat:startDate`.
    pub scenario_time: Option<&'d str>,
    /// `Model.version`, `dcat:version`. Text, because files write `001`.
    pub version: Option<&'d str>,
    /// `Model.description`, `dct:description`.
    pub description: Option<&'d str>,
    /// `Model.modelingAuthoritySet`, `dcat:isVersionOf`.
    pub modeling_authority_set: Option<&'d str>,
    /// `Model.profile`, `dct:conformsTo`: profile URIs, including those the profile set does not
    /// know. A `dct:conformsTo` that ends in `#` names a namespace, and stays in `other`.
    pub profiles: Vec<&'d str>,
    /// `Model.DependentOn`, `dct:requires`: identifiers of other models.
    pub dependent_on: Vec<&'d str>,
    /// `Model.Supersedes`, `dct:replaces`, `dcat:previousVersion`: identifiers of other models.
    pub supersedes: Vec<&'d str>,
    /// Anything else in the header.
    pub other: Vec<Statement<'d>>,
}

impl<'d> Header<'d> {
    /// Sorts statements into fields.
    pub(crate) fn new(id: &'d str, statements: impl Iterator<Item = Statement<'d>>) -> Header<'d> {
        let mut h = Header {
            id,
            ..Header::default()
        };
        let text = |v: &StatementValue<'d>| match *v {
            StatementValue::Text { text, .. } => Some(text.trim()),
            StatementValue::Iri(i) => Some(i),
            _ => None,
        };
        let temporal = format!("{DCT}temporal");
        let start = Vocabulary::Dcat.predicate(Field::ScenarioTime);
        let mut period = None;
        for s in statements {
            let t = text(&s.value);
            if s.predicate == temporal
                && let StatementValue::Nested(inner) = &s.value
            {
                let found = inner.iter().find(|i| i.predicate == start);
                period = period.or_else(|| found.and_then(|i| text(&i.value)));
            }
            let single = match Vocabulary::field(s.predicate) {
                Some(Field::Created) => &mut h.created,
                Some(Field::ScenarioTime) => &mut h.scenario_time,
                Some(Field::Version) => &mut h.version,
                Some(Field::Description) => &mut h.description,
                Some(Field::Authority) => &mut h.modeling_authority_set,
                field => {
                    match (field, t) {
                        (Some(Field::Profile), Some(t)) if !t.ends_with('#') => h.profiles.push(t),
                        (Some(Field::DependentOn), Some(t)) => h.dependent_on.push(t),
                        (Some(Field::Supersedes), Some(t)) => h.supersedes.push(t),
                        _ => h.other.push(s),
                    }
                    continue;
                }
            };
            if single.is_none() && t.is_some() {
                *single = t;
            } else {
                h.other.push(s);
            }
        }
        if h.scenario_time.is_none() {
            h.scenario_time = period;
        }
        h
    }

    /// The header of a loaded instance. `None` if its file had none.
    pub fn of(instance: Instance<'d>) -> Option<Header<'d>> {
        let id = instance.info().model.as_deref()?;
        Some(Header::new(id, instance.header()))
    }
}

/// Reads only the headers, for example to list the models in a zip. Calls `found` with the file
/// name and the header of each model; a file without a header gives `None`.
///
/// Stops reading as soon as the format allows. In CIM/XML that is right after the header. Also works
/// for difference models.
pub fn peek(
    inputs: &[Input],
    found: &mut dyn FnMut(&str, Option<Header<'_>>),
) -> Result<(), ReadError> {
    for s in input::collect(inputs, None)? {
        for head in read_head(&s, &[])? {
            let name = head.name.as_deref().unwrap_or(&s.name);
            found(name, head.header());
        }
    }
    Ok(())
}

/// What a new model says about itself, for [`add_model`]. Use `..NewModel::default()` for the rest, as
/// fields may be added.
#[derive(Clone, Default, Debug)]
pub struct NewModel {
    /// File name when written, for example `SSH.xml`.
    pub name: String,
    /// Profiles of the model. Their URIs go to the header.
    pub profiles: Vec<ProfileId>,
    /// Model IRI. A new random `urn:uuid:` if `None`.
    pub id: Option<String>,
    /// `Model.created`. The current time if `None`.
    pub created: Option<String>,
    /// `Model.scenarioTime`.
    pub scenario_time: Option<String>,
    /// `Model.version`.
    pub version: Option<String>,
    /// `Model.description`.
    pub description: Option<String>,
    /// `Model.modelingAuthoritySet`.
    pub modeling_authority_set: Option<String>,
    /// `Model.DependentOn`: for SSH, the EQ model it belongs to, which does not have to be loaded.
    pub dependent_on: Vec<String>,
    /// `Model.Supersedes`.
    pub supersedes: Vec<String>,
}

/// Adds an empty model with its header to a dataset, for example an SSH file. Fill it with
/// [`Transaction::describe_in`] and the other edits.
pub fn add_model(t: &mut Transaction<'_>, model: &NewModel) -> Result<InstanceId, EditError> {
    let set = Arc::clone(t.dataset().profile_set());
    let created = model.created.clone().unwrap_or_else(now);
    fn text(s: &str) -> StatementValue<'_> {
        StatementValue::Text {
            text: s,
            datatype: None,
            language: None,
        }
    }
    let name = |n: &str| format!("{MD}Model.{n}");
    let mut header: Vec<(String, StatementValue<'_>)> = vec![(name("created"), text(&created))];
    for (n, v) in [
        ("scenarioTime", &model.scenario_time),
        ("version", &model.version),
        ("description", &model.description),
        ("modelingAuthoritySet", &model.modeling_authority_set),
    ] {
        if let Some(v) = v {
            header.push((name(n), text(v)));
        }
    }
    for p in &model.profiles {
        let uris = set.profile(*p).uris();
        header.extend(uris.map(|u| (name("profile"), text(u))));
    }
    for (n, v) in [
        ("DependentOn", &model.dependent_on),
        ("Supersedes", &model.supersedes),
    ] {
        header.extend(v.iter().map(|m| (name(n), StatementValue::Iri(m))));
    }
    let info = InstanceInfo {
        name: model.name.clone(),
        model: model.id.clone(),
        profiles: model.profiles.clone(),
        ..InstanceInfo::default()
    };
    let header: Vec<_> = header
        .iter()
        .map(|(p, v)| (p.as_str(), v.clone()))
        .collect();
    t.add_instance(info, &header)
}

/// The current time in UTC, as `xsd:dateTime` without fractions.
pub(crate) fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rest) = ((secs / 86_400) as i64, secs % 86_400);
    // from days to a civil date (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (h, m, s) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

/// A field of a model header that callers may set. The model id and creation time are the writer's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum HeaderField {
    /// `Model.description`.
    Description,
    /// `Model.scenarioTime`.
    ScenarioTime,
    /// `Model.version`.
    Version,
    /// `Model.modelingAuthoritySet`.
    ModelingAuthoritySet,
    /// `Model.DependentOn`: model ids.
    DependentOn,
    /// `Model.Supersedes`: model ids.
    Supersedes,
}
impl HeaderField {
    fn name(self) -> &'static str {
        match self {
            HeaderField::Description => "description",
            HeaderField::ScenarioTime => "scenarioTime",
            HeaderField::Version => "version",
            HeaderField::ModelingAuthoritySet => "modelingAuthoritySet",
            HeaderField::DependentOn => "DependentOn",
            HeaderField::Supersedes => "Supersedes",
        }
    }
    fn field(self) -> Field {
        match self {
            HeaderField::Description => Field::Description,
            HeaderField::ScenarioTime => Field::ScenarioTime,
            HeaderField::Version => Field::Version,
            HeaderField::ModelingAuthoritySet => Field::Authority,
            HeaderField::DependentOn => Field::DependentOn,
            HeaderField::Supersedes => Field::Supersedes,
        }
    }
    fn many(self) -> bool {
        matches!(self, HeaderField::DependentOn | HeaderField::Supersedes)
    }
}

/// Replaces a field of the header of an instance; no value removes it. A text field takes at most one
/// value. The instance counts as changed, so it gets a new header when written.
pub fn set_header_field(
    t: &mut Transaction<'_>,
    instance: InstanceId,
    field: HeaderField,
    values: &[&str],
) -> Result<(), EditError> {
    let ds = t.dataset();
    let inst = ds.instance(instance);
    if ds.is_removed(instance) {
        return Err(EditError::Removed(inst.info().name.clone()));
    }
    let Some(model) = inst.info().model.clone() else {
        return Err(EditError::Header(format!(
            "{} has no header",
            inst.info().name
        )));
    };
    if !field.many() && values.len() > 1 {
        return Err(EditError::Header(format!(
            "{}: Model.{} takes one value",
            inst.info().name,
            field.name()
        )));
    }
    let vocabulary = Vocabulary::of_instance(inst);
    let predicate = vocabulary.predicate(field.field());
    let takes_iri = vocabulary.takes_iri(field.field());
    let other = |s: &Statement<'_>| Vocabulary::field(s.predicate) != Some(field.field());
    let kept: Vec<_> = inst.header().filter(other).collect();
    let mut header: Vec<(&str, StatementValue<'_>)> = kept
        .iter()
        .map(|s| (s.predicate, s.value.clone()))
        .collect();
    for v in values {
        let value = match takes_iri {
            true => StatementValue::Iri(v),
            false => StatementValue::Text {
                text: v,
                datatype: None,
                language: None,
            },
        };
        header.push((&predicate, value));
    }
    // owned, as the dataset is borrowed until here
    let header: Vec<(String, OwnedValue)> = header
        .into_iter()
        .map(|(p, v)| Some((p.to_owned(), OwnedValue::of(&v)?)))
        .collect::<Option<_>>()
        .ok_or_else(|| EditError::Header("a header value of an unknown kind".into()))?;
    let header: Vec<(&str, StatementValue<'_>)> =
        header.iter().map(|(p, v)| (p.as_str(), v.get())).collect();
    t.set_header(instance, Some(&model), &header);
    Ok(())
}
