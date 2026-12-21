// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Small files: what the writer produces, byte for byte.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use cimhare_io::*;
use cimhare_meta::*;
use cimhare_store::*;
use common::{compare, exact};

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

fn temp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("cimhare-write-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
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
