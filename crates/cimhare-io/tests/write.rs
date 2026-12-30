// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Small files: what the writer produces, byte for byte.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use cimhare_io::*;
use cimhare_meta::*;
use cimhare_store::*;
use common::{compare, exact, temp};

const NS: &str = "http://example.org/cim#";
const U: &str = "17086487-56ba-4979-b8de-064025a6b4da";
const EQ: &str = include_str!("../../../tests/data/rdfs/new-eq.rdf");

fn registry() -> Registry {
    let f = |name: &str, data: &str| Source::Bytes {
        name: name.into(),
        data: data.as_bytes().to_vec(),
    };
    let mut r = Registry::new();
    r.load(
        "test",
        &[
            f("eq", EQ),
            f("ssh", include_str!("../../../tests/data/rdfs/old-ssh.rdf")),
        ],
    )
    .unwrap();
    r
}
fn file(body: &str) -> String {
    format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{NS}" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
  <md:FullModel rdf:about="urn:uuid:aaaaaaaa-56ba-4979-b8de-064025a6b4da">
    <md:Model.version>001</md:Model.version>
    <md:Model.profile>http://example.org/EQ/1.2</md:Model.profile>
    <md:Model.DependentOn rdf:resource="urn:uuid:b"/>
  </md:FullModel>
{body}</rdf:RDF>
"##
    )
}
fn load(files: &[(&str, &str)]) -> Dataset {
    let i: Vec<_> = files
        .iter()
        .map(|(n, d)| Input::Bytes {
            name: (*n).into(),
            data: d.as_bytes().to_vec(),
        })
        .collect();
    read(
        &registry(),
        &i,
        &ReadOptions {
            profile_set: Some("test".into()),
            ..Default::default()
        },
    )
    .unwrap()
    .dataset
}
fn text(ds: &Dataset, style: Style) -> String {
    let mut out = vec![];
    let i = ds.instances().next().unwrap().id();
    write_instance(
        ds,
        i,
        &mut out,
        &WriteOptions {
            style,
            ..Default::default()
        },
    )
    .unwrap();
    String::from_utf8(out).unwrap()
}
fn written(source: &str) -> String {
    text(&load(&[("f.xml", source)]), Style::Source)
}
/// Writes the body back and compares the bytes.
fn same(body: &str) {
    let f = file(body);
    assert_eq!(written(&f), f);
}

#[test]
fn source_style_gives_the_same_bytes() {
    same(&format!(
        r##"  <c:Line rdf:ID="_1">
    <c:Line.r>1.5</c:Line.r>
    <c:Thing.name>a &lt;b&gt; &amp; "é"&#13;
 end</c:Thing.name>
    <x:Thing.color rdf:resource="{NS}Color.red"/>
    <x:other xml:lang="de" rdf:datatype="http://a?b&amp;c">ü</x:other>
    <x:link rdf:resource="http://nowhere/&quot;&#9;"/>
  </c:Line>
  <c:Line rdf:about="#_2">
    <c:Line.r>-INF</c:Line.r>
    <c:Thing.name/>
    <x:deep>
      <x:Note>
        <x:by rdf:resource="#_1"/>
        <x:er rdf:parseType="Resource">
          <x:er>1</x:er>
        </x:er>
      </x:Note>
    </x:deep>
  </c:Line>
  <c:Line rdf:about="urn:uuid:{U}"/>
  <c:Line rdf:ID="_{}"/>
  <c:Line rdf:ID="5"/>
  <c:Line rdf:about="http://a/b"/>
  <c:Line rdf:about="urn:uuid:bench"/>
"##,
        U.replace('1', "2")
    ));
}

#[test]
fn unknown_names() {
    // an object without class, a class that is no XML name, and namespaces the root does not declare
    let body = r##"  <x:Gadget rdf:ID="_1">
    <x:a>1</x:a>
  </x:Gadget>
  <rdf:Description rdf:about="#_2">
    <x:a>1</x:a>
  </rdf:Description>
  <rdf:Description rdf:about="#_3">
    <rdf:type rdf:resource="http://example.org/1/"/>
    <x:a>1</x:a>
  </rdf:Description>
  <ns:Far xmlns:ns="http://far/" rdf:ID="_4">
    <ns:a xmlns:ns="http://further/">1</ns:a>
    <x:b>
      <ns:C xmlns:ns="http://c#">
        <x:a>1</x:a>
      </ns:C>
    </x:b>
  </ns:Far>
"##;
    // a namespace that is a name itself
    let word = file("<w:Far xmlns:w=\"h9\" rdf:ID=\"_1\"/>");
    assert!(written(&word).contains("<ns:Far xmlns:ns=\"h9\" rdf:ID=\"_1\"/>"));
    let f = file(body);
    let w = written(&f);
    let set = registry();
    let set = set.get("test").unwrap();
    compare("f", &exact(set, f.as_bytes()), &exact(set, w.as_bytes()));
    for line in body.lines() {
        assert!(w.contains(line), "{line} not in {w}");
    }
}

#[test]
fn numbers() {
    let values = [
        ("1.50", "1.5"),
        ("150.00", "150"),
        ("0e+000", "0"),
        ("-0", "-0"),
        ("1e-7", "1e-7"),
        ("0.00001", "0.00001"),
        ("12345678901234567", "1.2345678901234568e16"),
        ("1E300", "1e300"),
        ("NaN", "NaN"),
        ("+INF", "INF"),
        (" 7 ", "7"),
        ("abc ", "abc "),
    ];
    for (from, to) in values {
        let f = |v: &str| {
            file(&format!(
                "  <c:Line rdf:ID=\"_1\">\n    <c:Line.r>{v}</c:Line.r>\n  </c:Line>\n"
            ))
        };
        assert_eq!(written(&f(from)), f(to));
    }
}

#[test]
fn references_keep_their_form() {
    let f = |p: &str| {
        file(&format!(
            "  <c:Pin rdf:about=\"#_p\">\n    <c:Pin.Line rdf:resource=\"{p}{U}\"/>\n  </c:Pin>\n"
        ))
    };
    assert_eq!(written(&f("urn:uuid:")), f("urn:uuid:"));
    assert_eq!(written(&f("#_")), f("#_"));
    let canonical = |p| text(&load(&[("f.xml", &f(p))]), Style::Canonical);
    assert_eq!(canonical("urn:uuid:"), canonical("#_"));
}

/// Case counts in an IRI, so a UUID with capitals is written as it was read, in every form.
#[test]
fn uuids_with_capitals() {
    let id = "2C897906-9B7F-460c-B132-74EA3EE1D3B0";
    for (line, reference) in [
        (format!("rdf:ID=\"_{id}\""), format!("#_{id}")),
        (format!("rdf:about=\"#_{id}\""), format!("#_{id}")),
        (
            format!("rdf:about=\"urn:uuid:{id}\""),
            format!("urn:uuid:{id}"),
        ),
    ] {
        let f = file(&format!(
            "  <c:Line {line}/>\n  <c:Pin rdf:ID=\"_p\">\n    <c:Pin.Line rdf:resource=\"{reference}\"/>\n  </c:Pin>\n"
        ));
        assert_eq!(written(&f), f);
        let ds = load(&[("f.xml", &f)]);
        let o = ds.object(id).unwrap();
        assert_eq!(
            (o.iri(), o.mrid()),
            (format!("urn:uuid:{id}"), id.to_owned())
        );
        assert!(o.is_resolved());
    }
}

#[test]
fn canonical_style_depends_on_content_only() {
    let a = file(&format!(
        r##"  <c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_l"/><c:Thing.name>n</c:Thing.name></c:Pin>
  <c:Line rdf:about="#_l"><x:b>2</x:b><x:b>1</x:b><x:n><x:N><x:d>1</x:d><x:c>1</x:c></x:N></x:n><c:Line.r>1.0</c:Line.r></c:Line>
  <c:Line rdf:about="urn:uuid:{U}"/>
"##
    ));
    let b = format!(
        r##"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="{NS}" xmlns:q="http://example.org/ext#" xmlns:m="http://iec.ch/TC57/61970-552/ModelDescription/1#">
<Line r:ID="_{U}"></Line><!-- other order, prefixes and spelling -->
<Line r:ID="_l"><q:n r:parseType="Resource"><q:c>1</q:c><r:type r:resource="http://example.org/ext#N"/><q:d>1</q:d></q:n><Line.r>1</Line.r><q:b>1</q:b><q:b>2</q:b></Line>
<Pin r:about="#_p"><Thing.name>n</Thing.name><Pin.Line r:resource="#_l"/></Pin>
<m:FullModel r:about="urn:uuid:aaaaaaaa-56ba-4979-b8de-064025a6b4da"><m:Model.profile>http://example.org/EQ/1.2</m:Model.profile><m:Model.DependentOn r:resource="urn:uuid:b"/><m:Model.version>001</m:Model.version></m:FullModel>
</r:RDF>"##
    );
    let [a, b] = [&a, &b].map(|f| text(&load(&[("f.xml", f)]), Style::Canonical));
    assert_eq!(a, b);
    let objects = &a[a.find("</md:FullModel>").unwrap()..];
    let at = |s: &str| {
        let found = objects.find(s);
        found.unwrap_or_else(|| panic!("{s} not in {a}"))
    };
    // by class, identifier, property and value; the IRI of a UUID starts with `urn`
    let order = [
        "rdf:ID=\"_l\"",
        &format!("rdf:ID=\"_{U}\""),
        "rdf:ID=\"_p\"",
    ]
    .map(at);
    assert!(order.is_sorted(), "{a}");
    assert!([":b>1<", ":b>2<"].map(at).is_sorted(), "{a}");
}

#[test]
fn compounds_and_repairs() {
    let get = |body: &str| {
        let w = written(&file(body));
        let start = w.find("</md:FullModel>\n").unwrap() + 16;
        w[start..w.len() - 11].to_owned()
    };
    let line = |inner: &str| format!("  <c:Line rdf:ID=\"_1\">\n{inner}  </c:Line>\n");
    let typed = line(
        "    <c:Line.address>\n      <c:Address>\n        <c:Thing.name>n</c:Thing.name>\n      </c:Address>\n    </c:Line.address>\n",
    );
    assert_eq!(get(&typed), typed);
    assert_eq!(
        get(&line(
            "<c:Line.address rdf:parseType=\"Resource\"><c:Thing.name>n</c:Thing.name></c:Line.address>"
        )),
        typed
    );
    // another class than declared, and a nested value where text belongs
    let odd = typed.replace("c:Address>", "x:Place>");
    assert_eq!(get(&odd), odd);
    let odd =
        line("    <c:Line.r>\n      <x:N>\n        <x:a>1</x:a>\n      </x:N>\n    </c:Line.r>\n");
    assert_eq!(get(&odd), odd);
    // wrong kinds of values keep their form if they cannot be repaired
    for odd in [
        "    <x:Thing.color rdf:resource=\"http://a#b\"/>\n",
        "    <x:Thing.color>pink</x:Thing.color>\n",
        "    <c:Line.r rdf:resource=\"http://a#b\"/>\n",
        "    <c:Line.address rdf:resource=\"#_a\"/>\n",
        "    <c:Line.address>text</c:Line.address>\n",
        "    <c:Pin.Line>text</c:Pin.Line>\n",
    ] {
        assert_eq!(get(&line(odd)), line(odd));
    }
    // these are repaired
    assert_eq!(
        get(&line("<c:Line.Pins rdf:resource=\"#_a#_b\"/>")),
        line("    <c:Line.Pins rdf:resource=\"#_a\"/>\n    <c:Line.Pins rdf:resource=\"#_b\"/>\n")
    );
    let inline = "<c:Pin rdf:ID=\"_4\"><c:Pin.Line><c:Line rdf:ID=\"_5\"/></c:Pin.Line></c:Pin>";
    let w = get(inline);
    assert!(
        w.contains("<c:Pin.Line rdf:resource=\"#_5\"/>") && w.contains("<c:Line rdf:ID=\"_5\"/>")
    );
}

#[test]
fn edits_are_written() {
    let mut ds = load(&[(
        "f.xml",
        &file("  <c:Line rdf:ID=\"_1\">\n    <c:Line.r>1</c:Line.r>\n  </c:Line>\n"),
    )]);
    let Some(PropertyId::Attribute(r)) = ds.profile_set().property_by_iri(&format!("{NS}Line.r"))
    else {
        panic!()
    };
    let o = ds.object("_1").unwrap().id();
    let mut t = ds.edit();
    t.set(o, r, Value::Float(2.5)).unwrap();
    t.commit().unwrap();
    assert!(text(&ds, Style::Source).contains("<c:Line.r>2.5</c:Line.r>"));
}

#[test]
fn a_dataset_made_without_a_file() {
    let r = registry();
    let set = r.get("test").unwrap();
    let mut b = InstanceBuilder::new(
        set.clone(),
        InstanceInfo {
            name: "new".into(),
            ..Default::default()
        },
    );
    let class = |n: &str| set.class_by_iri(&format!("{NS}{n}")).unwrap().id();
    let row = b.object("_1", Spelling::Id, class("Line"));
    b.undeclared(
        row,
        "http://x/y",
        StatementValue::Text {
            text: "t",
            datatype: None,
            language: None,
        },
    );
    let make = |b| {
        let mut l = Loader::new(set.clone());
        l.add(b);
        l.finish().0
    };
    let ds = make(b);
    let t = text(&ds, Style::Source);
    assert_eq!(text(&load(&[("a", &t)]), Style::Source), t);
    assert!(
        !t.contains("FullModel") && t.contains("<ns:y xmlns:ns=\"http://x/\">t</ns:y>"),
        "{t}"
    );

    // what XML cannot say is an error that names the object, and leaves no file
    for (predicate, value, message) in [
        ("http://x/y", "\u{1}", "http://x/y"),
        ("http://x/1", "a", "http://x/1"),
    ] {
        let mut b = InstanceBuilder::new(
            set.clone(),
            InstanceInfo {
                name: "new".into(),
                ..Default::default()
            },
        );
        let row = b.object("_1", Spelling::Id, class("Line"));
        b.undeclared(
            row,
            predicate,
            StatementValue::Text {
                text: value,
                datatype: None,
                language: None,
            },
        );
        let dir = temp("bad");
        let e = write_dir(&mut make(b), &dir, &WriteOptions::default()).unwrap_err();
        assert!(
            matches!(&e, WriteError::NotRepresentable { object, message: m } if object == "_1" && m.contains(message)),
            "{e}"
        );
        assert_eq!(list(&dir), [""; 0]);
        std::fs::remove_dir(&dir).unwrap();
    }
}

fn list(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    v.sort();
    v
}

#[test]
fn names_for_all_systems() {
    let f = |n: u32| file(&format!("  <c:Line rdf:ID=\"_{n}\"/>\n"));
    let names = [
        "contexts:network-id_EQ.xml",
        r#"C:\in\a<b>"|?*.xml"#,
        "NUL.xml",
        "com1.EQ.xml",
        "COM10.xml",
        "Console été.xml",
        "tab\there.xml",
    ];
    let texts: Vec<_> = (0..names.len() as u32).map(f).collect();
    let all: Vec<_> = names
        .iter()
        .zip(&texts)
        .map(|(n, t)| (*n, &t[..]))
        .collect();
    let dir = temp("names");
    write_dir(&mut load(&all), &dir, &WriteOptions::default()).unwrap();
    let mut want = [
        "contexts_network-id_EQ.xml",
        "a_b_____.xml",
        "_NUL.xml",
        "_com1.EQ.xml",
        "COM10.xml",
        "Console été.xml",
        "tab_here.xml",
    ];
    want.sort_unstable();
    assert_eq!(list(&dir), want);
    std::fs::remove_dir_all(&dir).unwrap();
    // not one over the other
    let e = write_dir(
        &mut load(&[("a:b", &texts[0]), ("a?b", &texts[1])]),
        &dir,
        &WriteOptions::default(),
    );
    assert!(matches!(e, Err(WriteError::SameName(n)) if n == "a_b.xml"));
}

#[test]
fn directories_and_zips() {
    let f = |n: u32| file(&format!("  <c:Line rdf:ID=\"_{n}\"/>\n"));
    let (a, b, c) = (f(1), f(2), f(3));
    let mut ds = load(&[("in/z.XML", &a), ("grid.zip/a.v1", &b), ("", &c)]);
    let dir = temp("dir");
    let o = WriteOptions::default();
    write_dir(&mut ds, &dir, &o).unwrap();
    assert_eq!(list(&dir), ["a.v1.xml", "instance-3.xml", "z.xml"]);
    assert_eq!(std::fs::read_to_string(dir.join("z.xml")).unwrap(), a);
    // nothing is overwritten, and nothing is written if one file exists
    std::fs::remove_file(dir.join("a.v1.xml")).unwrap();
    std::fs::write(dir.join("z.xml"), "mine").unwrap();
    assert!(
        matches!(write_dir(&mut ds, &dir, &o), Err(WriteError::Exists(p)) if p.ends_with("z.xml"))
    );
    assert_eq!(std::fs::read_to_string(dir.join("z.xml")).unwrap(), "mine");
    assert_eq!(list(&dir), ["instance-3.xml", "z.xml"]);
    let ids: Vec<_> = ds.instances().map(|i| i.id()).collect();
    let one = WriteOptions {
        instances: Some(vec![ids[1], ids[1]]),
        ..o.clone()
    };
    write_dir(&mut ds, &dir, &one).unwrap();
    assert_eq!(list(&dir).len(), 3);

    let canonical = WriteOptions {
        style: Style::Canonical,
        ..o.clone()
    };
    let mut other_order = load(&[("", &c), ("z.xml", &a), ("a.v1", &b)]);
    let [p, q] = ["p.zip", "q.zip"].map(|n| dir.join(n));
    write_zip(&mut ds, &p, &canonical).unwrap();
    assert!(matches!(
        write_zip(&mut ds, &p, &canonical),
        Err(WriteError::Exists(_))
    ));
    let again = read(
        &registry(),
        &[Input::path(&p)],
        &ReadOptions {
            profile_set: Some("test".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(again.dataset.objects().count(), 3);
    // the nameless instance is numbered by position, so leave it out
    let pick = |d: &Dataset| {
        d.instances()
            .filter(|i| !i.info().name.is_empty())
            .map(|i| i.id())
            .collect::<Vec<_>>()
    };
    std::fs::remove_file(&p).unwrap();
    for (d, path) in [(&mut ds, &p), (&mut other_order, &q)] {
        let instances = Some(pick(d));
        write_zip(
            d,
            path,
            &WriteOptions {
                instances,
                ..canonical.clone()
            },
        )
        .unwrap();
    }
    assert_eq!(std::fs::read(&p).unwrap(), std::fs::read(&q).unwrap());

    let mut twice = load(&[("a/EQ.xml", &a), ("b/eq.xml", &b)]);
    assert!(matches!(
        write_dir(&mut twice, dir.join("new"), &o),
        Err(WriteError::SameName(_))
    ));
    assert!(!dir.join("new").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// After an intended change, run with `UPDATE=1` and check the difference.
#[test]
fn canonical_snapshot() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/cimxml/");
    let source = std::fs::read_to_string(format!("{dir}forms.xml")).unwrap();
    let got = text(&load(&[("forms.xml", &source)]), Style::Canonical);
    let path = format!("{dir}forms.canonical.xml");
    if std::env::var_os("UPDATE").is_some() {
        std::fs::write(&path, &got).unwrap();
    }
    assert_eq!(got, std::fs::read_to_string(&path).unwrap());
}

/// References that the files written and their dependencies do not define.
#[test]
fn reference_check() {
    let bare = |body: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:c=\"{NS}\">\n{body}</rdf:RDF>\n"
        )
    };
    let pins = bare("  <c:Pin rdf:ID=\"_p\"><c:Pin.Line rdf:resource=\"#_l\"/></c:Pin>\n");
    let lines = bare("  <c:Line rdf:ID=\"_l\"/>\n");
    let mut ds = load(&[("pins.xml", &pins), ("lines.xml", &lines)]);
    let ids: Vec<_> = ds.instances().map(|i| i.id()).collect();
    let pins_only = WriteOptions {
        instances: Some(vec![ids[0]]),
        check: Check::Fail,
        ..WriteOptions::default()
    };
    let report = plan(&ds, &pins_only).unwrap();
    assert_eq!(report.missing.len(), 1);
    let l = ds.object("_l").unwrap().id();
    assert_eq!(report.missing[0].target, l);
    let dir = temp("check");
    let e = write_dir(&mut ds, &dir, &pins_only).unwrap_err();
    assert!(matches!(e, WriteError::Missing(m) if m.len() == 1));
    assert!(!dir.exists());
    let warn = WriteOptions {
        check: Check::Warn,
        ..pins_only.clone()
    };
    assert_eq!(write_dir(&mut ds, &dir, &warn).unwrap().missing.len(), 1);
    let both = WriteOptions {
        check: Check::Fail,
        ..WriteOptions::default()
    };
    let report = write_dir(&mut ds, dir.join("both"), &both).unwrap();
    assert!(report.missing.is_empty() && report.files.iter().all(|f| f.id.is_none()));
    std::fs::remove_dir_all(&dir).unwrap();
}

// --- difference models

const M: &str = "urn:uuid:aaaaaaaa-56ba-4979-b8de-064025a6b4da";
const BODY: &str = r##"  <c:Line rdf:ID="_a"><c:Thing.name>A</c:Thing.name><c:Line.r>1.50</c:Line.r><x:note>old</x:note></c:Line>
  <c:Line rdf:ID="_b"><c:Thing.name>B</c:Thing.name><c:Line.address><c:Address><c:Thing.name>street</c:Thing.name></c:Address></c:Line.address></c:Line>
  <c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_b"/><x:see rdf:resource="#_a"/></c:Pin>
  <x:Odd rdf:ID="_o"><x:note>1</x:note></x:Odd>
"##;
fn attribute(ds: &Dataset, name: &str) -> AttrId {
    let mut all = ds.profile_set().attributes();
    all.find(|a| a.local_name() == name).unwrap().id()
}
fn class(ds: &Dataset, name: &str) -> ClassId {
    let mut all = ds.profile_set().classes();
    all.find(|a| a.local_name() == name).unwrap().id()
}
fn set_r(ds: &mut Dataset, object: &str, r: f64) {
    let (o, a) = (ds.object(object).unwrap().id(), attribute(ds, "Line.r"));
    let mut t = ds.edit();
    t.set(o, a, Value::Float(r)).unwrap();
    t.commit().unwrap();
}
fn same_objects(a: &Dataset, b: &Dataset) {
    let plain = |ds: &Dataset| -> Vec<_> {
        let all = common::loaded(ds).into_iter();
        let objects = |t: common::Triples| -> Vec<_> {
            let mut all: Vec<_> = t.into_iter().collect();
            all.retain(|x| {
                !x.0.1.contains("ModelDescription") && !x.0.2.contains("ModelDescription")
            });
            // how often a file says it does not matter
            all.iter_mut().for_each(|x| x.1 = 1);
            all.sort();
            all
        };
        all.map(objects).collect()
    };
    assert_eq!(plain(a), plain(b));
}
/// Writes the differences, applies them to the base, and compares. Returns the text of the first.
fn round(ds: &mut Dataset, from: Base<'_>, base: &mut Dataset) -> (String, WriteReport) {
    let dir = temp("round");
    let report = write_differences(ds, from, &dir, &WriteOptions::default()).unwrap();
    let paths: Vec<_> = report.files.iter().map(|f| dir.join(&f.name)).collect();
    let text = std::fs::read_to_string(&paths[0]).unwrap();
    let inputs: Vec<_> = paths.into_iter().map(Input::Path).collect();
    apply(base, &inputs, &ReadOptions::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    same_objects(ds, base);
    std::fs::remove_dir_all(&dir).unwrap();
    (text, report)
}

#[test]
fn a_difference_byte_for_byte() {
    let _alone = lock();
    let f = file(BODY);
    let mut ds = load(&[("in/eq.xml", &f)]);
    let c = ds.checkpoint(None);
    set_r(&mut ds, "_a", 9.0);
    set_r(&mut ds, "_a", 2.0);
    let [a, b, p] = ["_a", "_b", "_p"].map(|o| ds.object(o).unwrap().id());
    let name = attribute(&ds, "Thing.name");
    let pin = class(&ds, "Pin");
    let end = ds
        .profile_set()
        .ends()
        .find(|e| e.local_name() == "Pin.Line");
    let end = end.unwrap().id();
    let mut t = ds.edit();
    let new = t.create(pin, Some("_n")).unwrap();
    t.set(new, name, Value::Text("N")).unwrap();
    t.link(new, end, a).unwrap();
    t.delete(&[p], DeleteMode::Refuse);
    t.set(b, name, Value::Text("changed")).unwrap();
    t.commit().unwrap();
    let mut t = ds.edit();
    t.set(b, name, Value::Text("B")).unwrap();
    t.commit().unwrap();

    let (text, report) = round(&mut ds, Base::Since(c), &mut load(&[("eq.xml", &f)]));
    let file = &report.files[0];
    let id = file.id.clone().unwrap();
    assert!(file.new_header && id != M);
    assert_eq!(
        (&*file.name, file.supersedes.as_deref()),
        ("eq_diff.xml", Some(M))
    );
    let at = text.find("<md:Model.created>").unwrap();
    let end = text[at..].find('\n').unwrap();
    let text = format!("{}NOW{}", &text[..at], &text[at + end..]);
    assert_eq!(
        text,
        format!(
            r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{NS}" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#" xmlns:dm="http://iec.ch/TC57/61970-552/DifferenceModel/1#">
  <dm:DifferenceModel rdf:about="{id}">
    NOW
    <md:Model.version>002</md:Model.version>
    <md:Model.profile>http://example.org/EQ/1.2</md:Model.profile>
    <md:Model.DependentOn rdf:resource="urn:uuid:b"/>
    <md:Model.Supersedes rdf:resource="{M}"/>
    <dm:reverseDifferences rdf:parseType="Statements">
      <rdf:Description rdf:about="#_a">
        <c:Line.r>1.5</c:Line.r>
      </rdf:Description>
      <c:Pin rdf:ID="_p">
        <c:Pin.Line rdf:resource="#_b"/>
        <x:see rdf:resource="#_a"/>
      </c:Pin>
    </dm:reverseDifferences>
    <dm:forwardDifferences rdf:parseType="Statements">
      <rdf:Description rdf:about="#_a">
        <c:Line.r>2</c:Line.r>
      </rdf:Description>
      <c:Pin rdf:ID="_n">
        <c:Thing.name>N</c:Thing.name>
        <c:Pin.Line rdf:resource="#_a"/>
      </c:Pin>
    </dm:forwardDifferences>
  </dm:DifferenceModel>
</rdf:RDF>
"##
        )
    );
    // the dataset now is that model
    let eq = ds.instances().next().unwrap();
    assert_eq!(eq.info().model.as_ref(), Some(&id));
    assert!(!eq.is_changed() && eq.is_published());
}

/// Tests that use the directory of `round` one after the other.
fn lock() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[test]
fn differences_in_a_row_and_back() {
    let _alone = lock();
    let f = file(BODY);
    let mut ds = load(&[("eq.xml", &f)]);
    let mut other = load(&[("eq.xml", &f)]);
    let start = ds.checkpoint(None);
    set_r(&mut ds, "_a", 2.0);
    let (_, one) = round(&mut ds, Base::Since(start), &mut other);
    let middle = ds.checkpoint(None);
    // nothing changed since
    let none = write_differences(
        &mut ds,
        Base::Since(middle),
        temp("none"),
        &WriteOptions::default(),
    );
    assert!(none.unwrap().files.is_empty());
    set_r(&mut ds, "_a", 3.0);
    let (_, two) = round(&mut ds, Base::Since(middle), &mut other);
    assert_eq!(two.files[0].supersedes, one.files[0].id);
    // both in one
    let (_, all) = round(&mut ds, Base::Since(start), &mut load(&[("eq.xml", &f)]));
    assert_eq!(all.files[0].supersedes.as_deref(), Some(M));
    // unchanged since the second, so the same model
    assert_eq!(all.files[0].id, two.files[0].id);
    assert!(!all.files[0].new_header);

    let last = ds.checkpoint(None);
    ds.undo_to(start).unwrap();
    let (text, back) = round(&mut ds, Base::Since(last), &mut other);
    assert!(text.contains("<c:Line.r>3<") && text.contains("<c:Line.r>1.5<"));
    let file = &back.files[0];
    assert_eq!(file.supersedes, two.files[0].id);
    // 001 again after the undo, but it comes after two others
    assert!(text.contains("<md:Model.version>004<"), "{text}");
    // not the id of the first file again: programs that had it would take the difference as known
    assert!(file.new_header && file.id.as_deref() != Some(M));
    same_objects(&other, &load(&[("eq.xml", &f)]));
}

#[test]
fn differences_that_only_apply_makes() {
    let _alone = lock();
    let f = file(BODY);
    let part = |name: &str, body: &str| {
        format!("<dm:{name}Differences rdf:parseType=\"Statements\">{body}</dm:{name}Differences>")
    };
    let about = |o: &str, body: &str| {
        format!("<rdf:Description rdf:about=\"#_{o}\">{body}</rdf:Description>")
    };
    // undeclared statements, classes that the profiles do not have, another class, a compound value
    let cases = [
        (
            about("a", "<x:note>old</x:note>"),
            about("a", "<x:note>new</x:note><x:more>1</x:more>"),
        ),
        (
            "<x:Odd rdf:ID=\"_o\"><x:note>1</x:note></x:Odd>".into(),
            "<x:New rdf:ID=\"_q\"><x:note>2</x:note></x:New>".into(),
        ),
        (
            "<c:Line rdf:about=\"#_a\"/>".into(),
            "<c:Pin rdf:about=\"#_a\"/>".into(),
        ),
        (
            about(
                "b",
                "<c:Line.address><c:Address><c:Thing.name>street</c:Thing.name></c:Address></c:Line.address>",
            ),
            about(
                "b",
                "<c:Line.address><c:Address><c:Thing.name>road</c:Thing.name></c:Address></c:Line.address>",
            ),
        ),
    ];
    for (i, (reverse, forward)) in cases.iter().enumerate() {
        let d = format!(
            r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{NS}" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#" xmlns:dm="http://iec.ch/TC57/61970-552/DifferenceModel/1#">
            <dm:DifferenceModel rdf:about="urn:uuid:d"><md:Model.Supersedes rdf:resource="{M}"/>{}{}</dm:DifferenceModel></rdf:RDF>"##,
            part("reverse", reverse),
            part("forward", forward),
        );
        let input = Input::Bytes {
            name: "d.xml".into(),
            data: d.into_bytes(),
        };
        let mut ds = load(&[("eq.xml", &f)]);
        let c = ds.checkpoint(None);
        apply(&mut ds, &[input], &ReadOptions::default()).unwrap();
        let (text, _) = round(&mut ds, Base::Since(c), &mut load(&[("eq.xml", &f)]));
        let old = load(&[("eq.xml", &f)]);
        let (between, _) = round(&mut ds, Base::Dataset(&old), &mut load(&[("eq.xml", &f)]));
        let sorted = |t: &str| {
            let mut all: Vec<_> = t.lines().map(str::to_owned).collect();
            all.sort();
            all
        };
        assert_eq!(sorted(&text), sorted(&between), "{i}");
        // and back
        let after = ds.checkpoint(None);
        ds.undo_to(c).unwrap();
        let mut other = load(&[("eq.xml", &f)]);
        let undone = apply(
            &mut other,
            &[Input::Bytes {
                name: "d.xml".into(),
                data: text.into_bytes(),
            }],
            &ReadOptions::default(),
        );
        undone.unwrap();
        round(&mut ds, Base::Since(after), &mut other);
    }
}

#[test]
fn between_two_datasets() {
    let _alone = lock();
    let f = file(BODY);
    // another order, spelling and prefix, and another model
    let id = "urn:uuid:bbbbbbbb-56ba-4979-b8de-064025a6b4da";
    let mut lines: Vec<_> = BODY.lines().collect();
    lines.reverse();
    let g = file(&(lines.join("\n") + "\n"))
        .replace(M, id)
        .replace("1.50", "1.5e0");
    let g = g
        .replace("xmlns:c=", "xmlns:k=")
        .replace("<c:", "<k:")
        .replace("</c:", "</k:");
    let old = load(&[("eq.xml", &f)]);
    let options = WriteOptions::default();
    let same = write_differences(
        &mut load(&[("x.xml", &g)]),
        Base::Dataset(&old),
        temp("same"),
        &options,
    );
    assert!(same.unwrap().files.is_empty());

    let g = g.replace("1.5e0", "7");
    let mut new = load(&[("x.xml", &g)]);
    let (text, report) = round(&mut new, Base::Dataset(&old), &mut load(&[("eq.xml", &f)]));
    // it is the difference to exactly that model
    let one = &report.files[0];
    assert_eq!(
        (one.id.as_deref(), one.supersedes.as_deref()),
        (Some(id), Some(M))
    );
    assert!(!one.new_header && one.name == "x_diff.xml");
    assert!(text.contains("<md:Model.version>001<"));
    let i = new.instances().next().unwrap();
    assert!(Header::of(i).unwrap().supersedes.is_empty());

    // changed since it was read: a new model
    set_r(&mut new, "_a", 8.0);
    let (_, report) = round(&mut new, Base::Dataset(&old), &mut load(&[("eq.xml", &f)]));
    let one = &report.files[0];
    assert!(one.new_header && one.id.as_deref() != Some(id));
    assert_eq!(one.supersedes.as_deref(), Some(M));
    let i = new.instances().next().unwrap();
    assert_eq!(Header::of(i).unwrap().supersedes, [id]);
}

#[test]
fn differences_that_are_refused() {
    let f = file(BODY);
    let g = f.replace(M, "urn:uuid:bbbbbbbb-56ba-4979-b8de-064025a6b4da");
    let o = WriteOptions::default();
    let fails = |ds: &mut Dataset, from: Base<'_>, o: &WriteOptions, why: &str| {
        let dir = temp("refused");
        let before = common::loaded(ds);
        let e = write_differences(ds, from, &dir, o)
            .unwrap_err()
            .to_string();
        assert!(e.contains(why), "{e}");
        assert!(!dir.exists() && common::loaded(ds) == before);
    };
    // changed before the checkpoint
    let mut ds = load(&[("eq.xml", &f)]);
    set_r(&mut ds, "_a", 2.0);
    let c = ds.checkpoint(None);
    set_r(&mut ds, "_a", 3.0);
    fails(
        &mut ds,
        Base::Since(c),
        &o,
        "already changed at the checkpoint",
    );
    fails(
        &mut load(&[("eq.xml", &g)]),
        Base::Dataset(&ds),
        &o,
        "changed since it was read",
    );
    ds.release(c);
    fails(&mut ds, Base::Since(c), &o, "checkpoint");

    // files that come and go
    let mut ds = load(&[("eq.xml", &f)]);
    let c = ds.checkpoint(None);
    set_r(&mut ds, "_a", 2.0);
    let input = Input::Bytes {
        name: "more.xml".into(),
        data: g.clone().into_bytes(),
    };
    let mut ds = read_more(ds, &[input], &ReadOptions::default())
        .unwrap()
        .dataset;
    fails(&mut ds, Base::Since(c), &o, "more.xml: it was added after");
    let ids: Vec<_> = ds.instances().map(|i| i.id()).collect();
    let only = |i: usize| WriteOptions {
        instances: Some(vec![ids[i]]),
        ..WriteOptions::default()
    };
    let p = temp("only");
    let zip = p.with_extension("zip");
    let _ = std::fs::remove_file(&zip);
    let r = write_differences(&mut ds, Base::Since(c), &zip, &only(0)).unwrap();
    assert_eq!(r.files.len(), 1);
    // the zip is read as any other
    let mut other = load(&[("eq.xml", &f)]);
    apply(
        &mut other,
        &[Input::Path(zip.clone())],
        &ReadOptions::default(),
    )
    .unwrap();
    let e = write_differences(&mut ds, Base::Since(c), &zip, &only(0)).unwrap_err();
    assert!(matches!(e, WriteError::Exists(_)));
    std::fs::remove_file(&zip).unwrap();

    let mut ds = load(&[("eq.xml", &f), ("more.xml", &g)]);
    let c = ds.checkpoint(None);
    let mut t = ds.edit();
    t.remove_instance(ids[1]).unwrap();
    t.commit().unwrap();
    fails(
        &mut ds,
        Base::Since(c),
        &o,
        "more.xml: it was removed after",
    );
    let r = write_differences(&mut ds, Base::Since(c), temp("left"), &only(0)).unwrap();
    assert!(r.files.is_empty());

    // pairs
    let two = load(&[("one.xml", &f), ("two.xml", &g)]);
    let changed = |x: &str| x.replace("1.50", "4");
    fails(
        &mut load(&[("eq.xml", &changed(&g))]),
        Base::Dataset(&two),
        &o,
        "several files of the base",
    );
    let mut both = load(&[("one.xml", &changed(&f)), ("two.xml", &g)]);
    let one = load(&[("eq.xml", &f)]);
    fails(
        &mut both,
        Base::Dataset(&one),
        &o,
        "another file has the same profiles",
    );
    let by = |who: &str, x: &str| {
        x.replace("<md:Model.version>", &format!("<md:Model.modelingAuthoritySet>{who}</md:Model.modelingAuthoritySet><md:Model.version>"))
    };
    let old = load(&[("a.xml", &by("A", &f)), ("b.xml", &by("B", &g))]);
    let mut new = load(&[("b.xml", &by("B", &changed(&g)))]);
    fails(
        &mut new,
        Base::Dataset(&old),
        &o,
        "a.xml: only the base has such a file",
    );
    fails(
        &mut load(&[("c.xml", &by("C", &f))]),
        Base::Dataset(&old),
        &o,
        "no file of the base",
    );
    let dir = temp("pair");
    let r = write_differences(&mut new, Base::Dataset(&old), &dir, &only(0)).unwrap();
    // the model id is that of the base, so there has to be a new one
    assert!(r.files[0].new_header);
    std::fs::remove_dir_all(dir).unwrap();

    // no header
    let bare = |r: &str| {
        let (start, end) = (
            f.find("  <md:FullModel").unwrap(),
            f.find("</md:FullModel>\n").unwrap(),
        );
        format!("{}{}", &f[..start], &f[end + 16..]).replace("1.50", r)
    };
    fails(
        &mut load(&[("eq.xml", &bare("2"))]),
        Base::Dataset(&load(&[("eq.xml", &bare("1"))])),
        &only(0),
        "no model id",
    );
}

#[test]
fn a_difference_set() {
    let _alone = lock();
    let dcat = |id: &str, r: &str| {
        format!(
            r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{NS}" xmlns:dcat="http://www.w3.org/ns/dcat#" xmlns:dcterms="http://purl.org/dc/terms/">
  <dcat:Dataset rdf:about="{id}">
    <dcterms:conformsTo rdf:resource="http://example.org/EQ/1.2"/>
    <dcterms:identifier>{}</dcterms:identifier>
    <dcat:previousVersion rdf:resource="urn:uuid:zero"/>
  </dcat:Dataset>
  <c:Line rdf:about="urn:uuid:{U}"><c:Line.r>{r}</c:Line.r></c:Line>
  <c:Pin rdf:about="urn:uuid:27086487-56ba-4979-b8de-064025a6b4da"><c:Pin.Line rdf:resource="urn:uuid:{U}"/></c:Pin>
</rdf:RDF>
"##,
            &id[9..]
        )
    };
    let f = dcat(M, "1");
    let mut ds = load(&[("ra.xml", &f)]);
    let c = ds.checkpoint(None);
    set_r(&mut ds, U, 2.0);
    let (text, report) = round(&mut ds, Base::Since(c), &mut load(&[("ra.xml", &f)]));
    let id = report.files[0].id.clone().unwrap();
    for part in [
        &format!("<dcatcim:DifferenceSet rdf:about=\"{id}\">"),
        &format!("<dcterms:identifier>{}</dcterms:identifier>", &id[9..]),
        &format!("<dcterms:replaces rdf:resource=\"{M}\"/>"),
        "<dcatcim:reverseDifference rdf:parseType=\"Statements\">",
        "<dcatcim:forwardDifference rdf:parseType=\"Statements\">",
        &format!("<rdf:Description rdf:about=\"urn:uuid:{U}\">"),
        "xmlns:dcatcim=\"https://cim4.eu/ns/dcatcim#\"",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(!text.contains("zero") && !text.contains("http://iec.ch"));
}

#[test]
fn canonical_differences() {
    let f = file(BODY);
    let write = |f: &str, name: &str| {
        let old = load(&[("eq.xml", f)]);
        let g = f
            .replace(M, "urn:uuid:n")
            .replace("1.50", "3")
            .replace(">B<", ">C<");
        let dir = temp(name);
        let o = WriteOptions {
            style: Style::Canonical,
            ..WriteOptions::default()
        };
        write_differences(&mut load(&[("eq.xml", &g)]), Base::Dataset(&old), &dir, &o).unwrap();
        let text = std::fs::read_to_string(dir.join("eq_diff.xml")).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        text
    };
    let mut lines: Vec<_> = BODY.lines().collect();
    lines.reverse();
    let g = file(&(lines.join("\n") + "\n"));
    assert_eq!(write(&f, "canonical-1"), write(&g, "canonical-2"));
}

/// The model of `BODY`, with these lines after it.
fn with(more: &str) -> String {
    file(&format!("{BODY}{more}\n"))
}
/// The difference between two files, applied.
fn from_to(old: &str, new: &str) -> String {
    let base = load(&[("eq.xml", old)]);
    let mut ds = load(&[("eq.xml", new)]);
    round(&mut ds, Base::Dataset(&base), &mut load(&[("eq.xml", old)])).0
}
fn refused(ds: &mut Dataset, from: Base<'_>, options: &WriteOptions) -> String {
    let dir = temp("not-written");
    let e = write_differences(ds, from, &dir, options);
    assert!(!dir.exists());
    e.unwrap_err().to_string()
}

#[test]
fn statements_said_twice() {
    let _alone = lock();
    let link = r##"<c:Pin.Line rdf:resource="#_b"/>"##;
    let twice = file(BODY).replace(link, &format!("{link}{link}"));
    let note = "<x:note>old</x:note>";
    let twice = twice.replace(note, &format!("{note}{note}"));
    let changed = |x: &str| x.replace("1.50", "2");
    for (old, new) in [
        (&twice, changed(&file(BODY))),
        (&file(BODY), changed(&twice)),
    ] {
        let text = from_to(old, &new);
        assert!(
            !text.contains("Pin.Line") && !text.contains("note"),
            "{text}"
        );
    }
    // long lists, in another order
    let notes = |all: &mut dyn Iterator<Item = u32>| {
        let all: Vec<_> = all
            .map(|i| format!("<x:note>{i}</x:note><x:to rdf:resource=\"#_n{i}\"/>"))
            .collect();
        file(BODY).replace(note, &all.concat())
    };
    let text = from_to(&notes(&mut (0..200)), &notes(&mut (1..=200).rev()));
    let found: Vec<_> = text
        .lines()
        .filter(|l| l.contains("<x:"))
        .map(str::trim)
        .collect();
    let line = |i: u32| {
        [
            format!("<x:note>{i}</x:note>"),
            format!("<x:to rdf:resource=\"#_n{i}\"/>"),
        ]
    };
    assert_eq!(found, [line(0), line(200)].concat());
    // a second class that says the same
    let again = r##"  <x:Odd rdf:about="#_a"><c:Thing.name>A</c:Thing.name></x:Odd>"##;
    let text = from_to(&with(again), &changed(&file(BODY)));
    assert!(!text.contains("Thing.name"), "{text}");
}

#[test]
fn one_object_with_two_classes() {
    let _alone = lock();
    let dm = "http://iec.ch/TC57/61970-552/DifferenceModel/1#";
    let edit = |ds: &mut Dataset, reverse: &str, forward: &str| {
        let d = format!(
            r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{NS}" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#" xmlns:dm="{dm}">
            <dm:DifferenceModel rdf:about="urn:uuid:d"><md:Model.Supersedes rdf:resource="{M}"/>
            <dm:reverseDifferences rdf:parseType="Statements">{reverse}</dm:reverseDifferences>
            <dm:forwardDifferences rdf:parseType="Statements">{forward}</dm:forwardDifferences></dm:DifferenceModel></rdf:RDF>"##
        );
        let input = Input::Bytes {
            name: "d.xml".into(),
            data: d.into_bytes(),
        };
        apply(ds, &[input], &ReadOptions::default()).unwrap();
    };
    let about = |x: &str| format!(r##"<rdf:Description rdf:about="#_a">{x}</rdf:Description>"##);
    let name = |x: &str| about(&format!("<c:Thing.name>{x}</c:Thing.name>"));
    for other in ["x:Odd", "c:Pin"] {
        let f = with(&format!(
            r##"  <{other} rdf:about="#_a"><c:Thing.name>A</c:Thing.name></{other}>"##
        ));
        let mut ds = load(&[("eq.xml", &f)]);
        let c = ds.checkpoint(None);
        edit(&mut ds, &name("A"), &name("M"));
        let (text, _) = round(&mut ds, Base::Since(c), &mut load(&[("eq.xml", &f)]));
        assert!(
            text.contains("name>A<") && text.contains("name>M<"),
            "{text}"
        );

        // gone, with two names
        let f = f.replace(
            "<c:Thing.name>A</c:Thing.name></",
            "<c:Thing.name>P</c:Thing.name></",
        );
        let mut ds = load(&[("eq.xml", &f)]);
        let c = ds.checkpoint(None);
        let a = ds.object("_a").unwrap().id();
        let mut t = ds.edit();
        t.delete(&[a], DeleteMode::Refuse);
        t.commit().unwrap();
        let (text, _) = round(&mut ds, Base::Since(c), &mut load(&[("eq.xml", &f)]));
        assert!(
            text.contains("name>A<") && text.contains("name>P<"),
            "{text}"
        );

        // it loses the second class, but does not get it
        from_to(&f, &file(BODY));
        let base = load(&[("eq.xml", &file(BODY))]);
        let e = refused(
            &mut load(&[("eq.xml", &f)]),
            Base::Dataset(&base),
            &WriteOptions::default(),
        );
        assert!(e.contains("_a: an object with several classes"), "{e}");
    }
}

#[test]
fn objects_without_a_class_and_other_types() {
    let _alone = lock();
    let o = WriteOptions::default();
    let note = |id: &str, n: &str| {
        format!(r##"  <rdf:Description rdf:about="#{id}"><x:note>{n}</x:note></rdf:Description>"##)
    };
    let (none, one) = (file(BODY), with(&note("_z", "1")));
    for (old, new) in [(&none, &one), (&one, &none)] {
        let base = load(&[("eq.xml", old)]);
        let e = refused(&mut load(&[("eq.xml", new)]), Base::Dataset(&base), &o);
        assert!(
            e.contains("_z: a new or removed object without a class"),
            "{e}"
        );
    }
    // it says more about an object that has a class
    from_to(&none, &with(&note("_a", "more")));

    let typed = |t: &str| {
        let line = r##"<c:Line rdf:ID="_b">"##;
        none.replace(line, &format!(r#"{line}<rdf:type rdf:resource="{t}"/>"#))
    };
    let (a, b) = (
        typed("http://example.org/ext#A"),
        typed("http://example.org/ext#B"),
    );
    for (old, new) in [(&none, &a), (&a, &none), (&a, &b)] {
        let text = from_to(old, new);
        assert!(text.contains(r##"<c:Line rdf:about="#_b""##), "{text}");
    }
}

#[test]
fn files_that_came_back() {
    let _alone = lock();
    let o = WriteOptions::default();
    let (f, other) = (file(BODY), "urn:uuid:bbbbbbbb-56ba-4979-b8de-064025a6b4da");
    let g = f.replace(M, other);
    let mut ds = load(&[("eq.xml", &f), ("more.xml", &g)]);
    let more = ds.instances().nth(1).unwrap().id();
    let before = ds.checkpoint(None);
    let mut t = ds.edit();
    t.remove_instance(more).unwrap();
    t.commit().unwrap();
    let after = ds.checkpoint(None);
    ds.undo_to(before).unwrap();
    let e = refused(&mut ds, Base::Since(after), &o);
    assert!(e.contains("more.xml: it was added after"), "{e}");

    // another file with the number of one whose load was undone
    let mut ds = load(&[("a.xml", &f)]);
    let start = ds.checkpoint(None);
    let input = |name: &str, data: &str| Input::Bytes {
        name: name.into(),
        data: data.as_bytes().to_vec(),
    };
    let first = ds.next_instance();
    let mut ds = read_more(ds, &[input("b.xml", &g)], &ReadOptions::default())
        .unwrap()
        .dataset;
    ds.record_load(first, None);
    let later = ds.checkpoint(None);
    ds.undo_to(start).unwrap();
    let g = g.replace(other, "urn:uuid:g");
    let mut ds = read_more(ds, &[input("g.xml", &g)], &ReadOptions::default())
        .unwrap()
        .dataset;
    assert_eq!(ds.instances().len(), 2);
    let e = refused(&mut ds, Base::Since(later), &o);
    assert!(e.contains("files were read after"), "{e}");
    assert!(ds.changes_since(later).is_err());
}

#[test]
fn model_ids_of_differences() {
    let _alone = lock();
    let o = WriteOptions::default();
    let f = file(BODY);
    let changed = f.replace("1.50", "2");
    let bare = |x: &str| x.replace(&format!(r#" rdf:about="{M}""#), "");
    for (old, new) in [(&f, &bare(&changed)), (&bare(&f), &changed)] {
        let base = load(&[("eq.xml", old)]);
        let e = refused(&mut load(&[("eq.xml", new)]), Base::Dataset(&base), &o);
        assert!(e.contains("it has no model id"), "{e}");
    }

    // the same id, spelled in another way
    let spelled = f.replace(M, "#_aaaaaaaa-56ba-4979-b8de-064025a6b4da");
    let base = load(&[("eq.xml", &spelled)]);
    let mut ds = load(&[("eq.xml", &changed)]);
    let (_, r) = round(
        &mut ds,
        Base::Dataset(&base),
        &mut load(&[("eq.xml", &spelled)]),
    );
    assert!(r.files[0].new_header && r.files[0].id.as_deref() != Some(M));

    // an id given to a file that was not written yet
    let base = load(&[("eq.xml", &f)]);
    let mut ds = load(&[("eq.xml", &f)]);
    let first = ds.instances().next().unwrap();
    let profiles = first.info().profiles.clone();
    let model = NewModel {
        name: "made.xml".into(),
        profiles,
        id: Some(M.into()),
        ..NewModel::default()
    };
    let name = attribute(&ds, "Thing.name");
    let line = class(&ds, "Line");
    let mut t = ds.edit();
    let made = add_model(&mut t, &model).unwrap();
    let new = t.create_in(made, line, Some("_new")).unwrap();
    t.set(new, name, Value::Text("N")).unwrap();
    t.commit().unwrap();
    let only = WriteOptions {
        instances: Some(vec![made]),
        ..o
    };
    let dir = temp("given");
    let r = write_differences(&mut ds, Base::Dataset(&base), &dir, &only).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(r.files[0].supersedes.as_deref(), Some(M));
    assert!(r.files[0].id.as_deref() != Some(M));
}

fn bytes(name: &str, data: &str) -> Input {
    Input::Bytes {
        name: name.into(),
        data: data.as_bytes().to_vec(),
    }
}

#[test]
fn files_read_since_the_checkpoint() {
    let _alone = lock();
    let f = file(BODY);
    let g = f.replace(M, "urn:uuid:g");
    let add = |ds: Dataset| {
        let o = ReadOptions::default();
        read_more(ds, &[bytes("more.xml", &g)], &o).unwrap().dataset
    };
    let o = WriteOptions::default();
    // added and removed again: as it was
    let mut ds = load(&[("eq.xml", &f)]);
    let c = ds.checkpoint(None);
    set_r(&mut ds, "_a", 2.0);
    let more = ds.next_instance();
    let mut ds = add(ds);
    let mut t = ds.edit();
    t.remove_instance(more).unwrap();
    t.commit().unwrap();
    let dir = temp("again");
    let r = write_differences(&mut ds, Base::Since(c), &dir, &o).unwrap();
    assert_eq!(r.files.len(), 1);
    std::fs::remove_dir_all(dir).unwrap();

    // reading it was undone
    let mut ds = load(&[("eq.xml", &f)]);
    let eq = ds.instances().next().unwrap().id();
    let c = ds.checkpoint(None);
    set_r(&mut ds, "_a", 2.0);
    let more = ds.next_instance();
    let mut ds = add(ds);
    ds.record_load(more, None);
    let later = ds.checkpoint(None);
    ds.undo_to(c).unwrap();
    let e = refused(&mut ds, Base::Since(later), &o);
    assert!(e.contains("a file: it was removed after"), "{e}");
    let only = WriteOptions {
        instances: Some(vec![eq]),
        ..o
    };
    let e = refused(&mut ds, Base::Since(later), &only);
    assert!(e.contains("eq.xml: it was already changed"), "{e}");
}

#[test]
fn files_with_unknown_profiles() {
    let _alone = lock();
    let o = WriteOptions::default();
    let f = file(BODY);
    let eq = "http://example.org/EQ/1.2";
    let of = |kind: &str| f.replace(eq, &format!("http://unknown/{kind}"));
    let (dl, gl) = (
        of("DL").replace(M, "urn:uuid:dl"),
        of("GL").replace(M, "urn:uuid:gl"),
    );
    let base = load(&[("eq.xml", &f), ("dl.xml", &dl)]);
    let e = refused(
        &mut load(&[("eq.xml", &f), ("gl.xml", &gl)]),
        Base::Dataset(&base),
        &o,
    );
    assert!(
        e.contains("gl.xml: no file of the base has the same profiles"),
        "{e}"
    );
    // each with its own
    let base = load(&[("dl.xml", &dl), ("gl.xml", &gl), ("eq.xml", &f)]);
    let new = gl
        .replace("urn:uuid:gl", "urn:uuid:new")
        .replace("1.50", "2");
    let mut ds = load(&[("eq.xml", &f), ("gl.xml", &new), ("dl.xml", &dl)]);
    let dir = temp("unknown");
    let r = write_differences(&mut ds, Base::Dataset(&base), &dir, &o).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(r.files.len(), 1);
    assert_eq!(r.files[0].supersedes.as_deref(), Some("urn:uuid:gl"));
    // none at all
    let bare = f.replace(&format!("<md:Model.profile>{eq}</md:Model.profile>"), "");
    let base = load(&[("eq.xml", &bare)]);
    let mut ds = load(&[("eq.xml", &bare.replace("1.50", "2"))]);
    let e = refused(&mut ds, Base::Dataset(&base), &o);
    assert!(e.contains("names no profile"), "{e}");
}

#[test]
fn nested_values_in_any_order() {
    let _alone = lock();
    let nested = r##"<x:n rdf:parseType="Resource"><x:z>1</x:z><x:b>2</x:b></x:n>"##;
    let note = "<x:note>old</x:note>";
    let address = "<c:Thing.name>street</c:Thing.name>";
    let old = file(BODY).replace(note, nested);
    let old = old.replace(address, "<x:z>1</x:z><x:b>2</x:b>");
    let canonical = WriteOptions {
        style: Style::Canonical,
        ..WriteOptions::default()
    };
    let base = load(&[("eq.xml", &old)]);
    let mut ds = load(&[("eq.xml", &file(BODY))]);
    let dir = temp("nested");
    write_differences(&mut ds, Base::Dataset(&base), &dir, &canonical).unwrap();
    let mut other = load(&[("eq.xml", &old)]);
    apply(
        &mut other,
        &[Input::Path(dir.clone())],
        &ReadOptions::default(),
    )
    .unwrap();
    same_objects(&ds, &other);
    std::fs::remove_dir_all(dir).unwrap();
    // the order alone is no difference
    let turned = old.replace("<x:z>1</x:z><x:b>2</x:b>", "<x:b>2</x:b><x:z>1</x:z>");
    let mut ds = load(&[("eq.xml", &turned)]);
    let r = write_differences(&mut ds, Base::Dataset(&base), temp("turned"), &canonical);
    assert!(r.unwrap().files.is_empty());
}

#[test]
fn two_values_where_one_is_allowed() {
    let _alone = lock();
    let r = "<c:Line.r>1.50</c:Line.r>";
    let twice = file(BODY).replace(r, &format!("{r}<c:Line.r>2</c:Line.r>"));
    from_to(&twice, &file(BODY));
    let base = load(&[("eq.xml", &file(BODY))]);
    let e = refused(
        &mut load(&[("eq.xml", &twice)]),
        Base::Dataset(&base),
        &WriteOptions::default(),
    );
    assert!(e.contains("_a: a second value"), "{e}");
}
