// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Small files: RDF/XML forms, repairs, errors, inputs.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;
use cimhare_io::WarningKind::*;
use cimhare_io::*;
use cimhare_meta::*;
use cimhare_store::*;
use common::{compare, expected, loaded};
use std::io::{Cursor, Write};

const NS: &str = "http://example.org/cim#";
const U: &str = "17086487-56ba-4979-b8de-064025a6b4da";

fn registry() -> Registry {
    let f = |name: &str, data: &str| Source::Bytes {
        name: name.into(),
        data: data.as_bytes().to_vec(),
    };
    let mut r = Registry::new();
    let eq = include_str!("../../../tests/data/rdfs/new-eq.rdf");
    r.load(
        "test",
        &[
            f("eq", eq),
            f("ssh", include_str!("../../../tests/data/rdfs/old-ssh.rdf")),
        ],
    )
    .unwrap();
    let other = eq
        .replace("example.org/cim", "example.org/other")
        .replace("example.org/EQ/1.2", "example.org/EQ/2");
    r.load("other", &[f("eq", &other)]).unwrap();
    r
}
const HEADER: &str = r##"<md:FullModel rdf:about="urn:uuid:aaaaaaaa-56ba-4979-b8de-064025a6b4da"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>"##;
fn bare(body: &str) -> String {
    format!(
        r##"<?xml version="1.0" encoding="UTF-8"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{NS}" xmlns:x="http://example.org/ext#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
{body}
</rdf:RDF>"##
    )
}
fn file(body: &str) -> String {
    bare(&format!("{HEADER}\n{body}"))
}
fn bytes(name: &str, data: impl Into<Vec<u8>>) -> Input {
    Input::Bytes {
        name: name.into(),
        data: data.into(),
    }
}
fn load(text: &str) -> Loaded {
    read(
        &registry(),
        &[bytes("f.xml", text)],
        &ReadOptions::default(),
    )
    .unwrap()
}
fn fail(data: impl Into<Vec<u8>>) -> String {
    read(
        &registry(),
        &[bytes("f.xml", data)],
        &ReadOptions::default(),
    )
    .unwrap_err()
    .to_string()
}
/// Kind, line and count of the warnings.
fn warnings(l: &Loaded) -> Vec<(WarningKind, u32, usize)> {
    l.warnings
        .iter()
        .map(|w| (w.kind, w.location.line, w.count))
        .collect()
}
fn attr(s: &ProfileSet, n: &str) -> AttrId {
    match s.property_by_iri(&format!("{NS}{n}")) {
        Some(PropertyId::Attribute(a)) => a,
        x => panic!("{x:?}"),
    }
}
/// Reads the body, compares it with a plain RDF parser, and returns it.
fn same(body: &str) -> Loaded {
    let text = file(body);
    let l = load(&text);
    compare(
        "f.xml",
        &expected(l.dataset.profile_set(), text.as_bytes()),
        &loaded(&l.dataset)[0],
    );
    l
}

#[test]
fn plain_forms() {
    let l = same(&format!(
        r##"<c:Line rdf:ID="_l"><c:Line.r>1.50</c:Line.r>
          <c:Thing.name>a &lt;b&gt; &amp;&#233;<![CDATA[<c&]]><!-- no --> d</c:Thing.name>
          <x:Thing.color rdf:resource="{NS}Color.red"/></c:Line>
        <c:Pin rdf:about="#_p"><c:Pin.Line rdf:resource="#_l"></c:Pin.Line><c:Thing.name/></c:Pin>
        <c:Pin rdf:about="urn:uuid:{U}"/>"##
    ));
    assert_eq!(warnings(&l), []);
    let s = l.dataset.profile_set();
    let o = l.dataset.object("_l").unwrap();
    assert_eq!(
        o.get(attr(s, "Thing.name")),
        Some(Value::Text("a <b> &é<c& d"))
    );
    assert_eq!(
        l.dataset.object("_p").unwrap().get(attr(s, "Thing.name")),
        Some(Value::Text(""))
    );
    let spelled = |n: &str| {
        l.dataset
            .object(n)
            .unwrap()
            .fragments()
            .next()
            .unwrap()
            .spelling()
    };
    assert_eq!(
        [spelled("_l"), spelled("_p"), spelled(U)],
        [Spelling::Id, Spelling::AboutFragment, Spelling::AboutUrn]
    );
    let i = l.dataset.instances().next().unwrap();
    assert!(!i.info().urn_references);
    assert_eq!(
        i.info()
            .prefixes
            .iter()
            .map(|p| p.0.as_str())
            .collect::<Vec<_>>(),
        ["rdf", "c", "x", "md"]
    );
    assert_eq!(
        i.profiles().map(|p| p.keyword()).collect::<Vec<_>>(),
        [Some("EQ")]
    );
}

#[test]
fn nested_forms() {
    let l = same(&format!(
        r##"<c:Line rdf:ID="_1"><c:Line.address><c:Address><c:Thing.name>typed</c:Thing.name></c:Address></c:Line.address></c:Line>
        <c:Line rdf:ID="_2"><c:Line.address rdf:parseType="Resource"><c:Thing.name>untyped</c:Thing.name><x:deep rdf:parseType="Resource"><x:er>1</x:er></x:deep></c:Line.address></c:Line>
        <rdf:Description rdf:about="#_3"><c:Thing.name>late</c:Thing.name><rdf:type rdf:resource="{NS}Line"/></rdf:Description>
        <c:Pin rdf:ID="_4"><c:Pin.Line><c:Line rdf:ID="_5"><c:Line.r>5</c:Line.r></c:Line></c:Pin.Line></c:Pin>
        <c:Line rdf:ID="_6" c:Line.r="6"><x:note><x:Note><x:by rdf:resource="#_1"/><x:see><c:Line rdf:about="#_7"/></x:see></x:Note></x:note></c:Line>
        <c:Line rdf:ID="_8" xmlns:c="http://example.org/ext#"><c:Thing.color rdf:resource="{NS}Color.red"/></c:Line>
        <c:Line rdf:ID="_9"><c:Line.r>9</c:Line.r><x:note xml:lang="de">Hallo</x:note></c:Line>"##
    ));
    let s = l.dataset.profile_set();
    let get = |o: &str, a: &str| l.dataset.object(o).unwrap().get(attr(s, a));
    let Some(Value::Compound(c)) = get("_2", "Line.address") else {
        panic!()
    };
    assert_eq!(c.get(attr(s, "Thing.name")), Some(Value::Text("untyped")));
    assert_eq!(
        l.dataset
            .object("_3")
            .unwrap()
            .class()
            .unwrap()
            .local_name(),
        "Line"
    );
    assert_eq!(get("_5", "Line.r"), Some(Value::Float(5.0)));
    assert_eq!(get("_6", "Line.r"), Some(Value::Float(6.0)));
    // the prefix means something else inside object 8 only
    assert_eq!(
        l.dataset
            .object("_8")
            .unwrap()
            .fragments()
            .next()
            .unwrap()
            .class_iri(),
        "http://example.org/ext#Line"
    );
    assert_eq!(get("_9", "Line.r"), Some(Value::Float(9.0)));
    assert!(l.dataset.object("_7").unwrap().is_resolved());
}

#[test]
fn repairs() {
    let l = load(&file(&format!(
        r##"<c:Line rdf:ID="_1"><c:Line.r>abc</c:Line.r></c:Line>
<c:Line rdf:ID="_2"><c:Line.r>x</c:Line.r><c:Nothing>1</c:Nothing></c:Line>
<c:Gadget rdf:ID="_3"><c:Nothing>2</c:Nothing></c:Gadget>
<c:Pin rdf:ID="_4"><c:Line.r>1</c:Line.r></c:Pin>
<c:Line rdf:ID="5"><c:Line.Pins rdf:resource="#_4"/></c:Line>
<c:Pin rdf:about="urn:uuid:_{U}"><c:Pin.Line rdf:resource="urn:uuid:{U}"/></c:Pin>
<c:Line><c:Line.r>7</c:Line.r></c:Line>
<c:Line><c:Line.r>8</c:Line.r></c:Line>
<c:Line rdf:ID="_9"><x:Thing.color>{NS}Color.red</x:Thing.color><x:Thing.color rdf:resource="{NS}Color.pink"/></c:Line>
<c:Line rdf:ID="_10"><x:Thing.color>pink</x:Thing.color><c:Line.Pins rdf:resource="#_4#_11"/></c:Line>"##
    )));
    let ds = &l.dataset;
    assert_eq!(
        warnings(&l),
        [
            (InvalidValue, 4, 2),
            (UndeclaredProperty, 5, 2),
            (UnknownClass, 6, 1),
            (WrongClass, 7, 1),
            (OddIdentifier, 8, 1),
            (WrongEnd, 8, 2),
            (OddIdentifier, 9, 1),
            (OddIdentifier, 9, 1),
            (NoIdentifier, 10, 2),
            (InvalidValue, 12, 3),
            (JoinedReferences, 13, 1),
        ]
    );
    let text = l.warnings[0].to_string();
    assert_eq!(
        text,
        format!("f.xml:4: \"abc\" is not a valid value of {NS}Line.r (2 times)")
    );
    let s = ds.profile_set();
    let color = match s.property_by_iri("http://example.org/ext#Thing.color") {
        Some(PropertyId::Attribute(a)) => a,
        _ => panic!(),
    };
    assert_eq!(
        ds.object("_1").unwrap().get(attr(s, "Line.r")),
        Some(Value::Invalid("abc"))
    );
    assert!(matches!(
        ds.object("_9").unwrap().get(color),
        Some(Value::Literal(_))
    ));
    let nine: Vec<_> = ds
        .object("_9")
        .unwrap()
        .get_all(color)
        .map(|v| v.1)
        .collect();
    assert_eq!(nine[1], Value::Invalid("http://example.org/cim#Color.pink"));
    let ten = ds.object("_10").unwrap();
    assert_eq!(ten.fragments().next().unwrap().undeclared().count(), 1);
    let PropertyId::End(pins) = s.property_by_iri(&format!("{NS}Line.Pins")).unwrap() else {
        panic!()
    };
    assert_eq!(
        ten.targets(pins).map(|o| o.iri()).collect::<Vec<_>>().len(),
        2
    );
    // objects 7 and 8 exist, with the same identifiers each time
    let sevens = |ds: &Dataset| {
        ds.objects().filter(|o| matches!(o.get(attr(ds.profile_set(), "Line.r")), Some(Value::Float(x)) if x > 6.0)).map(|o| o.iri()).collect::<Vec<_>>()
    };
    assert_eq!(sevens(ds).len(), 2);
}

/// More values than the profiles allow.
#[test]
fn too_many_values() {
    let line = |body: &str| format!(r##"<c:Line rdf:ID="_a">{body}</c:Line>"##);
    let pin = |body: &str| format!(r##"<c:Pin rdf:ID="_p">{body}</c:Pin>"##);
    let to = |id: &str| format!(r##"<c:Pin.Line rdf:resource="#{id}"/>"##);
    let color = r##"<c:Thing.color rdf:resource="http://example.org/cim#Color.red"/>"##;
    let blue = color.replace("red", "blue");
    let many = |body: &str| -> Vec<(u32, usize, String)> {
        let l = load(&file(body));
        let all = l.warnings.iter().filter(|w| w.kind == TooManyValues);
        all.map(|w| (w.location.line, w.count, w.message.clone()))
            .collect()
    };
    let r = |x: &str| format!("<c:Line.r>{x}</c:Line.r>");
    let two = many(&pin(&(to("_a") + "\n" + &to("_b"))));
    assert_eq!(two.len(), 1);
    assert_eq!((two[0].0, two[0].1), (5, 1), "{two:?}");
    assert_eq!(
        two[0].2,
        format!("_p has more values of {NS}Pin.Line than the profiles allow, which is 1")
    );
    // three are two too many, also in another element of the same object
    let three =
        pin(&(to("_a") + &to("_b"))) + &pin(&to("_c")).replace("rdf:ID=\"", "rdf:about=\"#");
    assert_eq!(many(&three)[0].1, 2);
    // attributes, also if one of the values is not valid
    for (a, b) in [("1", "2"), ("abc", "2"), ("1", "abc")] {
        assert_eq!(many(&line(&(r(a) + &r(b)))).len(), 1, "{a} {b}");
    }
    let compound = "<c:Line.address><c:Address/></c:Line.address>".repeat(2);
    assert_eq!(many(&line(&compound)).len(), 1);
    // the same value again is no other value, and some have many
    for body in [
        line(&(r("1") + &r("1.0"))),
        pin(&(to("_a") + &to("_a"))),
        pin(&to("_a")) + &pin(&to("_b")).replace("_p", "_q"),
        line(&(color.to_owned() + &blue)),
    ] {
        assert!(many(&body).is_empty(), "{body} {:?}", many(&body));
    }
    // all are kept
    let l = load(&file(&pin(&(to("_a") + &to("_b")))));
    let p = l.dataset.object("_p").unwrap();
    assert_eq!(p.referrers().count(), 0);
    let end = p
        .class()
        .unwrap()
        .all_ends()
        .find(|e| e.local_name() == "Pin.Line");
    let end = end.unwrap().id();
    assert_eq!(p.targets(end).count(), 2);
    let iris = |all: Vec<(InstanceId, Object<'_>)>| -> Vec<String> {
        all.into_iter().map(|t| t.1.iri()).collect()
    };
    assert_eq!(iris(p.targets_all(end).collect()), ["_a", "_b"]);
    let a = l.dataset.object("_b").unwrap();
    assert_eq!(iris(a.targets_all(end.opposite()).collect()), ["_p"]);
}

/// Files with one model id, which is a mistake.
#[test]
fn same_model() {
    let text = file("");
    let read = |names: &[&str]| {
        let all: Vec<_> = names.iter().map(|n| bytes(n, text.clone())).collect();
        cimhare_io::read(&registry(), &all, &ReadOptions::default()).unwrap()
    };
    let l = read(&["a.xml", "b.xml", "c.xml"]);
    let found = |l: &Loaded| -> Vec<String> {
        let all = l.warnings.iter().filter(|w| w.kind == SameModel);
        all.map(ToString::to_string).collect()
    };
    let all = found(&l);
    assert_eq!(all.len(), 2, "{all:?}");
    let want = "a.xml has the same model id, urn:uuid:aaaaaaaa-56ba-4979-b8de-064025a6b4da";
    assert!(all[0].contains("b.xml") && all[0].contains(want), "{all:?}");
    // with one that is there already
    let l = read_more(
        read(&["a.xml"]).dataset,
        &[bytes("b.xml", text.clone())],
        &ReadOptions::default(),
    );
    let l = l.unwrap();
    assert_eq!(found(&l).len(), 1);
    // but not with one that was removed
    let mut ds = read(&["a.xml"]).dataset;
    let a = ds.instances().next().unwrap().id();
    let mut e = ds.edit();
    e.remove_instance(a).unwrap();
    e.commit().unwrap();
    let l = read_more(ds, &[bytes("b.xml", text.clone())], &ReadOptions::default()).unwrap();
    assert!(found(&l).is_empty());
}

#[test]
fn strict_mode_stops_at_the_first_repair() {
    let o = ReadOptions {
        mode: Mode::Strict,
        ..ReadOptions::default()
    };
    let r = registry();
    let good = file("<c:Line rdf:ID=\"_1\"/>");
    assert!(read(&r, &[bytes("f.xml", good)], &o).is_ok());
    let bad = file("<c:Line rdf:ID=\"_1\"/>\n<c:Line rdf:ID=\"1\"/><c:X rdf:ID=\"_2\"/>");
    let e = read(&r, &[bytes("f.xml", bad)], &o).unwrap_err();
    assert!(
        matches!(&e, ReadError::Strict(w) if w.kind == OddIdentifier && w.location.line == 5),
        "{e}"
    );
}

#[test]
fn headers() {
    let text = file("<c:Line rdf:ID=\"_1\"/>").replace(
        "</md:FullModel>",
        "<md:Model.version> 001 </md:Model.version><md:Model.DependentOn rdf:resource=\"urn:uuid:_x\"/><x:mood>good</x:mood><md:Model.profile>http://nobody/1</md:Model.profile></md:FullModel>",
    );
    let check = |h: &Header<'_>| {
        assert_eq!(h.id, "urn:uuid:aaaaaaaa-56ba-4979-b8de-064025a6b4da");
        assert_eq!((h.version, h.created), (Some("001"), None));
        assert_eq!(h.profiles, ["http://example.org/EQ/1.2", "http://nobody/1"]);
        assert_eq!(h.dependent_on, ["urn:uuid:_x"]);
        assert_eq!(h.other.len(), 1);
    };
    let l = load(&text);
    assert_eq!(warnings(&l), [(UnknownProfile, 3, 1)]);
    let i = l.dataset.instances().next().unwrap();
    check(&Header::of(i).unwrap());
    // the header is not an object
    assert_eq!(l.dataset.objects().count(), 1);
    let mut n = 0;
    peek(&[bytes("a", text)], &mut |_, h| {
        check(&h.unwrap());
        n += 1;
    })
    .unwrap();
    assert_eq!(n, 1);

    let l = load(&bare("<c:Line rdf:ID=\"_1\"/>"));
    assert_eq!(warnings(&l), [(NoHeader, 1, 1)]);
    assert!(Header::of(l.dataset.instances().next().unwrap()).is_none());
    // a header at the end is found, and a second one is kept as an object
    let l = load(&bare(&format!(
        "<c:Line rdf:ID=\"_1\"/>{HEADER}{}",
        HEADER.replace("aaaaaaaa", "bbbbbbbb")
    )));
    assert_eq!(l.dataset.objects().count(), 2);
    assert!(
        Header::of(l.dataset.instances().next().unwrap())
            .unwrap()
            .id
            .contains("aaaaaaaa")
    );
}

#[test]
fn choice_of_profile_set() {
    let r = registry();
    let a = file("<c:Line rdf:ID=\"_1\"/>");
    let b = a
        .replace("example.org/EQ/1.2", "example.org/EQ/2")
        .replace("example.org/cim", "example.org/other");
    let o = ReadOptions::default();
    let set = |i: &[Input], o: &ReadOptions| {
        read(&r, i, o).map(|l| l.dataset.profile_set().name().to_owned())
    };
    assert_eq!(set(&[bytes("a.xml", &*a)], &o).unwrap(), "test");
    assert_eq!(set(&[bytes("b.xml", &*b)], &o).unwrap(), "other");
    assert!(matches!(
        set(&[bytes("a.xml", &*a), bytes("b.xml", &*b)], &o),
        Err(ReadError::MixedProfileSets { .. })
    ));
    let silent = "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"/>";
    assert_eq!(
        set(&[bytes("s.xml", silent), bytes("b.xml", &*b)], &o).unwrap(),
        "other"
    );
    assert!(matches!(
        set(&[bytes("s.xml", silent)], &o),
        Err(ReadError::ProfileSet { .. })
    ));
    let named = |n: &str| ReadOptions {
        profile_set: Some(n.into()),
        ..ReadOptions::default()
    };
    assert_eq!(
        set(&[bytes("s.xml", silent)], &named("test")).unwrap(),
        "test"
    );
    assert!(matches!(
        set(&[bytes("s.xml", silent)], &named("no")),
        Err(ReadError::UnknownProfileSet(_))
    ));
}

#[test]
fn aliases() {
    let wrong = file(&format!("<c:Line rdf:ID=\"_1\"><c:Line.r>1</c:Line.r><x:Thing.color rdf:resource=\"{NS}Color.red\"/></c:Line>")).replace(NS, "http://wrong#");
    let o = ReadOptions {
        namespace_aliases: vec![("http://wrong#".into(), NS.into())],
        ..ReadOptions::default()
    };
    let l = read(&registry(), &[bytes("f.xml", wrong)], &o).unwrap();
    assert_eq!(warnings(&l), [(NamespaceAlias, 2, 1)]);
    let s = l.dataset.profile_set();
    let o = l.dataset.object("_1").unwrap();
    assert_eq!(o.get(attr(s, "Line.r")), Some(Value::Float(1.0)));
    assert!(
        o.fragments()
            .next()
            .unwrap()
            .attributes()
            .any(|(_, v)| matches!(v, Value::Literal(_)))
    );
}

#[test]
fn broken_files() {
    let line = "<c:Line rdf:ID=\"_1\"/>";
    let in_name = |t: &str| {
        file(&format!(
            "<c:Line rdf:ID=\"_1\">\n<c:Thing.name>{t}</c:Thing.name></c:Line>"
        ))
    };
    let cases = [
        (&*file("<c:Li@ne rdf:ID='_1'/>"), "is not a valid name"),
        ("", "no element"),
        ("<a/>", "a has no namespace"),
        ("<a xmlns='http://a'/>", "root element is http://aa"),
        (
            &file(line).replace("</rdf:RDF>", ""),
            "f.xml:5: the file ends inside",
        ),
        (&(file(line) + "<rdf:RDF/>"), "rdf:RDF has no namespace"),
        (&(file(line) + "<x xmlns='http://a#'/>"), "second root"),
        (&(file(line) + "more"), "unexpected text \"more\""),
        (
            &file("text <c:Line rdf:ID=\"_1\"/>"),
            "unexpected text \"text\"",
        ),
        (
            &file("<c:Line rdf:ID='_1'>text</c:Line>"),
            "unexpected text",
        ),
        (
            &file("<q:Line rdf:ID='_1'/>"),
            "f.xml:4: q:Line has no namespace",
        ),
        (&file("<c:Line rdf:ID='_1' rdf:ID='_2'/>"), "f.xml:4"),
        (&file("<c:Line rdf:ID='_\u{1}'/>"), "control character"),
        (&in_name("a\u{1}"), "f.xml:5: control character"),
        (&in_name("&#1;"), "control character"),
        (&in_name("&boom;"), "entity &boom;"),
        (&in_name("a <c:Line/> b"), "unexpected text"),
        (&in_name("<c:Line/><c:Line/>"), "several values"),
        (
            &file(
                "<c:Line rdf:ID='_1'><c:Thing.name rdf:parseType='Literal'>a</c:Thing.name></c:Line>",
            ),
            "Literal",
        ),
        (
            &file(&("<c:Line rdf:ID='_1'>".to_owned() + &"<x:a><x:B>".repeat(60))),
            "nested too deeply",
        ),
    ];
    for (text, want) in cases {
        let e = fail(text);
        assert!(e.contains(want), "{e:?} for {want:?}");
    }
    assert!(fail(&b"<?xml version='1.0'?><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#' a='\xff'/>"[..]).contains("f.xml:1"));
    let dm = bare(
        "<dm:DifferenceModel xmlns:dm=\"http://iec.ch/TC57/61970-552/DifferenceModel/1#\" rdf:about=\"urn:uuid:a\"><dm:forwardDifferences rdf:parseType=\"Statements\"><c:Line rdf:ID=\"_1\"/></dm:forwardDifferences></dm:DifferenceModel>",
    );
    assert!(fail(dm).contains("which model it supersedes"));
}

#[test]
fn encodings() {
    let text = file("<c:Line rdf:ID=\"_1\"><c:Thing.name>Zürich</c:Thing.name></c:Line>");
    let utf16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(
            text.replace("UTF-8", "UTF-16")
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        )
        .collect();
    let latin1: Vec<u8> = text
        .replace("UTF-8", "ISO-8859-1")
        .chars()
        .map(|c| c as u8)
        .collect();
    let bom = [b"\xEF\xBB\xBF", text.as_bytes()].concat();
    for data in [text.into_bytes(), bom, utf16, latin1] {
        let l = read(&registry(), &[bytes("f", data)], &ReadOptions::default()).unwrap();
        let o = l.dataset.object("_1").unwrap();
        assert_eq!(
            o.get(attr(l.dataset.profile_set(), "Thing.name")),
            Some(Value::Text("Zürich"))
        );
        assert_eq!(l.warnings, []);
    }
}

fn zip(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (n, d) in files {
        z.start_file(*n, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap().into_inner()
}
fn names(l: &Loaded) -> Vec<String> {
    l.dataset
        .instances()
        .map(|i| i.info().name.clone())
        .collect()
}

#[test]
fn inputs() {
    let r = registry();
    let o = ReadOptions::default();
    let f = |n: u32| file(&format!("<c:Line rdf:ID=\"_{n}\"/>")).into_bytes();
    let inner = zip(&[("sub/c.XML", f(3))]);
    let outer = zip(&[
        ("b.xml", f(2)),
        ("notes.txt", b"hi".to_vec()),
        ("__MACOSX/._b.xml", b"junk".to_vec()),
        ("in.zip", inner),
    ]);
    let l = read(&r, &[bytes("a", f(1)), bytes("o.zip", outer.clone())], &o).unwrap();
    assert_eq!(names(&l), ["a", "o.zip/b.xml", "o.zip/in.zip/sub/c.XML"]);

    let dir = std::env::temp_dir().join(format!("cimhare-io-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("deeper")).unwrap();
    std::fs::write(dir.join("z.xml"), f(4)).unwrap();
    std::fs::write(dir.join("o.zip"), &outer).unwrap();
    std::fs::write(dir.join("readme.md"), "x").unwrap();
    std::fs::write(dir.join("deeper/no.xml"), "x").unwrap();
    let l = read(&r, &[Input::path(&dir)], &o).unwrap();
    let readme = read(&r, &[Input::path(dir.join("readme.md"))], &o);
    let empty = read(&r, &[Input::path(dir.join("deeper"))], &o);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        names(&l)
            .iter()
            // the file part is a native path (`\` on Windows); names inside zips use `/`
            .map(|n| n
                .trim_start_matches(dir.to_str().unwrap())
                .replace('\\', "/"))
            .collect::<Vec<_>>(),
        ["/o.zip/b.xml", "/o.zip/in.zip/sub/c.XML", "/z.xml"]
    );
    assert!(matches!(readme, Err(ReadError::UnknownFormat(_))));
    assert!(matches!(empty, Err(ReadError::Syntax { .. })));
    assert!(matches!(read(&r, &[], &o), Err(ReadError::NoModel)));
    assert!(matches!(
        read(&r, &[Input::path("/no/such")], &o),
        Err(ReadError::Io { .. })
    ));
    assert!(matches!(
        read(&r, &[bytes("x.zip", "PK nonsense")], &o),
        Err(ReadError::Zip { .. })
    ));
    let mut damaged = zip(&[("b.xml", f(2).repeat(50))]);
    let middle = 60;
    damaged[middle..middle + 8].fill(0xAA);
    assert!(matches!(
        read(&r, &[bytes("x.zip", damaged)], &o),
        Err(ReadError::Zip { .. } | ReadError::Syntax { .. })
    ));
}

#[test]
fn zip_bomb() {
    let mut text = file("<c:Line rdf:ID=\"_1\"/>").into_bytes();
    text.resize(text.len() + (300 << 20), b' ');
    let z = zip(&[("b.xml", text)]);
    assert!(z.len() < 1 << 20);
    let e = read(&registry(), &[bytes("x.zip", z)], &ReadOptions::default()).unwrap_err();
    assert!(
        matches!(&e, ReadError::Zip { message, .. } if message.contains("implausible")),
        "{e}"
    );
}

#[test]
fn more_files_and_threads() {
    let r = registry();
    let f = |n: u32| {
        bytes(
            &format!("{n}.xml"),
            file(&format!(
                "<c:Pin rdf:ID=\"_{n}\"><c:Pin.Line rdf:resource=\"#_{}\"/><c:Bad>1</c:Bad></c:Pin>",
                n / 2
            )),
        )
    };
    let files: Vec<_> = (0..40).map(f).collect();
    let dump = |threads| {
        let o = ReadOptions {
            threads,
            ..ReadOptions::default()
        };
        let l = read(&r, &files, &o).unwrap();
        (
            names(&l),
            l.warnings.clone(),
            loaded(&l.dataset),
            l.dataset.objects().map(|o| o.iri()).collect::<Vec<_>>(),
        )
    };
    let one = dump(1);
    assert!(one == dump(8) && one == dump(0));

    let o = ReadOptions::default();
    let first = read(&r, &files[..5], &o).unwrap().dataset;
    let id = first.object("_3").unwrap().id();
    let error = read_more(first, &[bytes("bad.xml", "<")], &o).unwrap_err();
    let (first, e) = *error;
    assert!(matches!(e, ReadError::Syntax { .. }));
    let l = read_more(first, &files[5..7], &o).unwrap();
    assert_eq!(
        (
            l.dataset.instances().count(),
            l.warnings.len(),
            l.dataset.objects().count()
        ),
        // the property and the model id, which all these files have
        (7, 4, 7)
    );
    assert_eq!(l.dataset.object_by_id(id).iri(), "_3");
}

const MODEL: &str = r##"<md:FullModel rdf:about="urn:uuid:aaaaaaaa-0000-4979-b8de-000000000001"><md:Model.version>1</md:Model.version><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>"##;
const LINES: &str = r##"<c:Line rdf:ID="_a"><c:Line.r>1.5</c:Line.r><c:Thing.name>A</c:Thing.name><x:note>old</x:note></c:Line>
<c:Line rdf:ID="_b"><c:Thing.name>B</c:Thing.name></c:Line>
<c:Pin rdf:ID="_p"><c:Pin.Line rdf:resource="#_b"/></c:Pin>"##;
fn id(n: u32) -> String {
    format!("urn:uuid:aaaaaaaa-0000-4979-b8de-00000000000{n}")
}
/// Difference `n`, which supersedes `base` and depends on others.
fn difference(n: u32, base: u32, needs: &[u32], reverse: &str, forward: &str) -> Input {
    let link = |p: &str, n: &u32| format!("<md:Model.{p} rdf:resource=\"{}\"/>", id(*n));
    let needs: String = needs.iter().map(|n| link("DependentOn", n)).collect();
    let text = bare(&format!(
        r##"<dm:DifferenceModel xmlns:dm="http://iec.ch/TC57/61970-552/DifferenceModel/1#" rdf:about="{}">
        <md:Model.version>{n}</md:Model.version>{}{needs}<dm:preconditions rdf:parseType="Statements"/>
        <dm:reverseDifferences parseType="Statements">{reverse}</dm:reverseDifferences>
        <dm:forwardDifferences parseType="Statements">{forward}</dm:forwardDifferences></dm:DifferenceModel>"##,
        id(n),
        link("Supersedes", &base),
    ));
    bytes(&format!("d{n}.xml"), text)
}
fn about(object: &str, body: &str) -> String {
    format!("<rdf:Description rdf:about=\"#_{object}\">{body}</rdf:Description>")
}
fn r(x: &str) -> String {
    format!("<c:Line.r>{x}</c:Line.r>")
}
fn base() -> Input {
    bytes("eq.xml", bare(&format!("{MODEL}{LINES}")))
}
fn line_r(ds: &Dataset, object: &str) -> Option<f64> {
    let r = attr(ds.profile_set(), "Line.r");
    match ds.object(object)?.get(r)? {
        Value::Float(x) => Some(x),
        x => panic!("{x:?}"),
    }
}

#[test]
fn differences_in_order() {
    let set = registry();
    let o = ReadOptions::default();
    // given in the wrong order; all but the first supersede what it makes, or the model itself
    let all = [
        difference(4, 1, &[3], &about("a", &r("3.5")), &about("a", &r("4.5"))),
        difference(3, 2, &[9], &about("a", &r("2.5")), &about("a", &r("3.5"))),
        difference(2, 1, &[], &about("a", &r("1.50")), &about("a", &r("2.5"))),
        base(),
    ];
    let l = read(&set, &all, &o).unwrap();
    assert_eq!(line_r(&l.dataset, "_a"), Some(4.5));
    // the warning is about the model
    assert_eq!(l.warnings.len(), 1, "{:?}", l.warnings);
    assert!(l.conflicts.is_empty() && l.warnings[0].location.source == "eq.xml");
    let eq = l.dataset.instances().next().unwrap();
    assert_eq!(l.dataset.instances().count(), 1);
    assert_eq!(eq.info().model.as_deref(), Some(id(4).as_str()));
    assert!(!eq.is_changed());
    let header: Vec<_> = eq.header().map(|s| s.predicate.to_owned()).collect();
    let has = |n: &str| header.iter().filter(|p| p.ends_with(n)).count();
    assert_eq!(
        ["version", "profile", "Supersedes", "DependentOn"].map(has),
        [1, 1, 1, 1]
    );
    // the model it needs, not the differences before
    let needs = eq.header().find(|s| s.predicate.ends_with("DependentOn"));
    assert_eq!(needs.unwrap().value, StatementValue::Iri(&id(9)));

    let circle = [
        base(),
        difference(2, 3, &[], "", ""),
        difference(3, 2, &[], "", ""),
    ];
    let e = read(&set, &circle, &o).unwrap_err();
    assert!(matches!(e, ReadError::DifferenceCycle(n) if n == ["d2.xml", "d3.xml"]));
    let e = read(&set, &[base(), difference(2, 7, &[], "", "")], &o).unwrap_err();
    assert!(e.to_string().contains("which no file has"), "{e}");

    // the caller names the file
    let mut to = ReadOptions::default();
    to.difference.to = vec!["eq.xml".into()];
    let d = difference(2, 7, &[], "", &about("b", &r("7")));
    let l = read(&set, &[base(), d.clone()], &to).unwrap();
    assert_eq!(line_r(&l.dataset, "_b"), Some(7.0));
    to.difference.to = vec!["other.xml".into()];
    let e = read(&set, &[base(), d], &to).unwrap_err();
    assert!(e.to_string().contains("no file is named other.xml"), "{e}");
}

#[test]
fn difference_of_objects() {
    let set = registry();
    let o = ReadOptions::default();
    let load = || read(&set, &[base()], &o).unwrap().dataset;
    let note = |t: &str| format!("<x:note>{t}</x:note>");
    let mut ds = load();
    let mark = ds.checkpoint(None);
    let before = loaded(&ds);
    let d = difference(
        2,
        1,
        &[],
        &format!(
            "<c:Line rdf:ID=\"_b\"><c:Thing.name>B</c:Thing.name></c:Line>{}",
            about("a", &note("old"))
        ),
        &format!(
            "<c:Line rdf:ID=\"_n\">{}</c:Line>{}",
            r("9"),
            about("a", &note("new"))
        ),
    );
    let done = apply(&mut ds, &[d], &o).unwrap();
    assert_eq!((done.conflicts.len(), done.instances.len()), (0, 1));
    // the pin keeps its link to the line that is gone
    assert!(ds.object("_b").unwrap().class().is_none());
    assert_eq!(ds.unresolved().map(|o| o.iri()).collect::<Vec<_>>(), ["_b"]);
    assert_eq!(line_r(&ds, "_n"), Some(9.0));
    let notes = |ds: &Dataset| {
        let f = ds.object("_a").unwrap().fragments().next().unwrap();
        f.undeclared()
            .map(|s| format!("{:?}", s.value))
            .collect::<Vec<_>>()
    };
    assert!(notes(&ds)[0].contains("new"), "{:?}", notes(&ds));
    let after = loaded(&ds);
    assert_eq!(ds.history(mark).unwrap().count(), 1);
    ds.undo().unwrap().unwrap();
    assert_eq!(loaded(&ds), before);
    ds.redo().unwrap().unwrap();
    assert_eq!(loaded(&ds), after);

    let mut ds = load();
    let kinds = |d: Input, ds: &mut Dataset| match apply(ds, &[d], &o) {
        Err(ReadError::Conflicts { conflicts, .. }) => {
            assert_eq!(loaded(ds), before);
            conflicts.iter().map(|c| c.kind).collect::<Vec<_>>()
        }
        x => panic!("{x:?}"),
    };
    use MisfitKind::{Left, Missing, Occupied};
    let wrong = difference(2, 1, &[], &about("a", &r("8")), &about("a", &r("9")));
    assert_eq!(kinds(wrong.clone(), &mut ds), [Missing]);
    let second = difference(2, 1, &[], "", &about("a", &r("9")));
    assert_eq!(kinds(second, &mut ds), [Occupied]);
    let unknown = difference(2, 1, &[], "", &about("zz", &r("9")));
    assert_eq!(kinds(unknown, &mut ds), [Missing]);
    let bare_line = difference(2, 1, &[], "<c:Line rdf:ID=\"_b\"/>", "");
    assert_eq!(kinds(bare_line, &mut ds), [Left]);
    // the same value again is no conflict
    let again = difference(2, 1, &[], "", &about("a", &r("1.5")));
    assert_eq!(apply(&mut ds, &[again], &o).unwrap().conflicts, []);

    let mut ignore = ReadOptions::default();
    ignore.difference.on_conflict = OnConflict::Ignore;
    let l = read(&set, &[wrong, base()], &ignore).unwrap();
    assert_eq!(line_r(&l.dataset, "_a"), Some(9.0));
    assert_eq!(
        l.conflicts[0].to_string(),
        "d2.xml: _a: removes Line.r \"8\", but the model has \"1.5\""
    );
    assert!(l.dataset.instances().next().unwrap().is_changed());
}

#[test]
fn headers_of_differences_are_checked_first() {
    let set = registry();
    let o = ReadOptions::default();
    // the objects of this model cannot be read, so an error about the headers came before
    let broken = || {
        bytes(
            "eq.xml",
            bare(&format!("{MODEL}<c:Line rdf:ID=\"_a\"><c:Oops>")),
        )
    };
    let e = |all: &[Input], o: &ReadOptions| read(&set, all, o).unwrap_err();
    assert!(matches!(e(&[broken()], &o), ReadError::Syntax { .. }));
    let unknown = difference(2, 7, &[], "", "");
    let circle = [
        broken(),
        difference(2, 3, &[], "", ""),
        difference(3, 2, &[], "", ""),
    ];
    assert!(matches!(e(&circle, &o), ReadError::DifferenceCycle(_)));
    assert!(matches!(
        e(&[broken(), unknown.clone()], &o),
        ReadError::DifferenceBase { .. }
    ));
    let mut to = ReadOptions::default();
    to.difference.to = vec!["other.xml".into()];
    let named = e(&[broken(), unknown.clone()], &to);
    assert!(matches!(named, ReadError::DifferenceBase { .. }));
    // also when files are added
    let ds = read(&set, &[bytes("f.xml", file(""))], &o).unwrap().dataset;
    let (_, e) = *read_more(ds, &[broken(), unknown], &o).unwrap_err();
    assert!(matches!(e, ReadError::DifferenceBase { .. }));
}

#[test]
fn differences_that_follow() {
    let set = registry();
    let o = ReadOptions::default();
    // a second call, with a difference to the first version
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let one = difference(2, 1, &[], &about("a", &r("1.5")), &about("a", &r("2.5")));
    let two = difference(3, 1, &[2], &about("a", &r("2.5")), &about("a", &r("3.5")));
    apply(&mut ds, &[one], &o).unwrap();
    apply(&mut ds, &[two], &o).unwrap();
    assert_eq!(line_r(&ds, "_a"), Some(3.5));

    // one that changes two files, and one that supersedes it
    let ssh = bare(&MODEL.replace("000000000001", "000000000005"));
    let link = |n: u32| format!("<md:Model.Supersedes rdf:resource=\"{}\"/>", id(n));
    let Input::Bytes { data, .. } = difference(2, 1, &[], "", &about("b", &r("5"))) else {
        unreachable!()
    };
    let both = String::from_utf8(data).unwrap();
    let both = both.replace(&link(1), &(link(1) + &link(5)));
    let next = difference(3, 2, &[], &about("b", &r("5")), &about("b", &r("6")));
    let files = [next, bytes("both.xml", both), base(), bytes("ssh.xml", ssh)];
    let l = read(&set, &files, &o).unwrap();
    assert_eq!(line_r(&l.dataset, "_b"), Some(6.0));
    let models: Vec<_> = l
        .dataset
        .instances()
        .map(|i| i.info().model.clone())
        .collect();
    assert_eq!(models, [Some(id(1)), Some(id(5))]);
    let changed: Vec<_> = l.dataset.instances().map(|i| i.is_changed()).collect();
    assert_eq!(changed, [true, false]);
}

#[test]
fn difference_added_later() {
    let set = registry();
    let o = ReadOptions {
        record: true,
        ..ReadOptions::default()
    };
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let mark = ds.checkpoint(None);
    let before = loaded(&ds);
    let more = || bytes("more.xml", file("<c:Line rdf:ID=\"_m\"/>"));
    let bad = difference(2, 1, &[], &about("a", &r("8")), "");
    let (mut ds, e) = *read_more(ds, &[more(), bad], &o).unwrap_err();
    assert!(matches!(e, ReadError::Conflicts { .. }));
    assert_eq!(loaded(&ds), before);
    assert_eq!(ds.history(mark).unwrap().count(), 0);
    assert!(ds.object("_m").is_none());

    let good = difference(2, 1, &[], "", &about("b", &r("8")));
    ds = read_more(ds, &[good, more()], &o).unwrap().dataset;
    assert_eq!(line_r(&ds, "_b"), Some(8.0));
    // the load, then the difference
    let kinds: Vec<_> = ds.history(mark).unwrap().map(|c| c.kind).collect();
    assert_eq!(kinds, [CommitKind::Load, CommitKind::Edit]);
    ds.undo_to(mark).unwrap();
    assert_eq!(loaded(&ds), before);
}

#[test]
fn difference_forms() {
    let set = registry();
    let o = ReadOptions::default();
    // the form of the Network Codes, with the names of the vocabulary
    let nc = bare(&format!(
        r##"<dcatcim:DifferenceSet xmlns:dcatcim="https://cim4.eu/ns/dcatcim#" xmlns:dcat="http://www.w3.org/ns/dcat#" rdf:about="{}">
        <dcat:previousVersion rdf:resource="{}"/>
        <dcatcim:reverseDifference rdf:parseType="Statements">{}</dcatcim:reverseDifference>
        <dcatcim:forwardDifference rdf:parseType="Statements">{}</dcatcim:forwardDifference></dcatcim:DifferenceSet>"##,
        id(2),
        id(1),
        about("a", &r("1.5")),
        about("a", &r("2.5")),
    ));
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    apply(&mut ds, &[bytes("nc.xml", nc)], &o).unwrap();
    assert_eq!(line_r(&ds, "_a"), Some(2.5));

    let e = apply(&mut ds, &[base()], &o).unwrap_err();
    assert!(matches!(e, ReadError::NotDifference(n) if n == "eq.xml"));
    let dm = "xmlns:dm=\"http://iec.ch/TC57/61970-552/DifferenceModel/1#\"";
    let text = |inside: &str| {
        let link = format!("<md:Model.Supersedes rdf:resource=\"{}\"/>", id(2));
        let about = id(3);
        bare(&format!(
            "<dm:DifferenceModel {dm} rdf:about=\"{about}\">{link}{inside}</dm:DifferenceModel>"
        ))
    };
    let condition = text(&format!(
        "<dm:preconditions rdf:parseType=\"Statements\">{}</dm:preconditions>",
        about("a", &r("1"))
    ));
    let e = apply(&mut ds, &[bytes("c.xml", condition)], &o).unwrap_err();
    assert!(e.to_string().contains("preconditions"), "{e}");
    let empty = text("<dm:forwardDifferences rdf:parseType=\"Statements\"/>");
    let done = apply(&mut ds, &[bytes("e.xml", empty)], &o).unwrap();
    assert_eq!(done.instances.len(), 1);
}

/// Lets a difference supersede `ids` instead of `base`.
fn superseding(input: Input, base: u32, ids: &[u32]) -> Input {
    let Input::Bytes { name, data } = input else {
        unreachable!()
    };
    let link = |n: &u32| format!("<md:Model.Supersedes rdf:resource=\"{}\"/>", id(*n));
    let text = String::from_utf8(data).unwrap();
    let all: String = ids.iter().map(link).collect();
    Input::Bytes {
        name,
        data: text.replace(&link(&base), &all).into_bytes(),
    }
}
/// A second model, with id 5.
fn other(body: &str) -> Input {
    let model = MODEL.replace("000000000001", "000000000005");
    bytes("other.xml", bare(&format!("{model}{body}")))
}
fn name(x: &str) -> String {
    format!("<c:Thing.name>{x}</c:Thing.name>")
}

#[test]
fn a_value_that_two_files_have() {
    let set = registry();
    let o = ReadOptions::default();
    let same = other(
        "<c:Line rdf:about=\"#_a\"><c:Thing.name>A</c:Thing.name><x:note>old</x:note></c:Line>",
    );
    let note = |x: &str| format!("<x:note>{x}</x:note>");
    let old = about("a", &(name("A") + &note("old")));
    let new = about("a", &(name("Z") + &note("new")));
    let d = superseding(difference(2, 1, &[], &old, &new), 1, &[1, 5]);
    let mut ds = read(&set, &[base(), same], &o).unwrap().dataset;
    apply(&mut ds, &[d], &o).unwrap();
    let get = |ds: &Dataset| -> Vec<_> {
        let a = attr(ds.profile_set(), "Thing.name");
        let o = ds.object("_a").unwrap();
        let all = o.fragments().map(|f| {
            let notes = f.undeclared().map(|s| format!("{:?}", s.value));
            (
                format!(
                    "{:?}",
                    f.attributes()
                        .filter(|v| v.0 == a)
                        .map(|v| v.1)
                        .collect::<Vec<_>>()
                ),
                notes.collect::<Vec<_>>().join(""),
            )
        });
        all.collect()
    };
    let now = get(&ds);
    assert_eq!(now.len(), 2);
    assert!(
        now.iter()
            .all(|n| n.0.contains("\"Z\"") && n.1.contains("new") && !n.1.contains("old")),
        "{now:?}"
    );

    // the object goes from both, though each value is there once
    let all = "<c:Line rdf:about=\"#_a\"><c:Line.r>1.5</c:Line.r><c:Thing.name>Z</c:Thing.name><x:note>new</x:note></c:Line>";
    let d = superseding(difference(3, 1, &[], all, ""), 1, &[1, 5]);
    assert_eq!(apply(&mut ds, &[d], &o).unwrap().conflicts, []);
    assert!(
        ds.object("_a")
            .is_none_or(|o| o.fragments().next().is_none())
    );
}

#[test]
fn a_difference_that_changes_the_class() {
    let set = registry();
    let o = ReadOptions::default();
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let class = |c: &str| format!("<c:{c} rdf:about=\"#_a\"/>");
    let before = loaded(&ds);
    let d = difference(
        2,
        1,
        &[],
        &class("Line"),
        &(class("Pin") + &about("a", &name("Z"))),
    );
    // a name that is not removed is still a conflict
    assert!(apply(&mut ds, &[d], &o).is_err());
    assert_eq!(loaded(&ds), before);
    let c = ds.checkpoint(None);
    let d = difference(2, 1, &[], &class("Line"), &class("Pin"));
    apply(&mut ds, &[d], &o).unwrap();
    let a = ds.object("_a").unwrap();
    assert_eq!(a.class().unwrap().local_name(), "Pin");
    assert_eq!(a.fragments().count(), 1);
    assert_eq!(line_r(&ds, "_a"), Some(1.5));
    assert_eq!(
        a.get(attr(ds.profile_set(), "Thing.name")),
        Some(Value::Text("A"))
    );
    assert_eq!(a.fragments().next().unwrap().undeclared().count(), 1);
    ds.undo_to(c).unwrap();
    assert_eq!(loaded(&ds), before);
}

#[test]
fn an_object_that_only_another_file_has() {
    let set = registry();
    let o = ReadOptions::default();
    let files = [
        base(),
        other("<c:Line rdf:about=\"#_x\"><c:Thing.name>X</c:Thing.name></c:Line>"),
    ];
    let mut ds = read(&set, &files, &o).unwrap().dataset;
    let e = apply(
        &mut ds,
        &[difference(2, 1, &[], "", &about("x", &r("9")))],
        &o,
    )
    .unwrap_err();
    let ReadError::Conflicts { conflicts, .. } = e else {
        panic!("{e}")
    };
    assert_eq!(
        (conflicts.len(), conflicts[0].kind),
        (1, MisfitKind::Missing)
    );
    // with its class it is new there
    let line = format!("<c:Line rdf:about=\"#_x\">{}</c:Line>", r("9"));
    apply(&mut ds, &[difference(2, 1, &[], "", &line)], &o).unwrap();
    assert_eq!(line_r(&ds, "_x"), Some(9.0));
}

#[test]
fn earlier_ids_are_remembered() {
    let set = registry();
    let o = ReadOptions::default();
    let step = |n: u32, base: u32, needs: &[u32], from: &str, to: &str| {
        difference(n, base, needs, &about("a", &r(from)), &about("a", &r(to)))
    };
    let mut ds = read(&set, &[base(), other("")], &o).unwrap().dataset;
    let c = ds.checkpoint(None);
    apply(&mut ds, &[step(2, 1, &[], "1.5", "2")], &o).unwrap();
    apply(&mut ds, &[step(3, 2, &[], "2", "3")], &o).unwrap();
    apply(&mut ds, &[step(4, 1, &[3], "3", "4")], &o).unwrap();
    assert_eq!(line_r(&ds, "_a"), Some(4.0));
    let info = |ds: &Dataset| ds.instances().next().unwrap().info().clone();
    assert_eq!(info(&ds).earlier, [id(1), id(2), id(3)]);
    ds.undo_to(c).unwrap();
    assert!(info(&ds).earlier.is_empty() && info(&ds).model == Some(id(1)));

    // one that changed two files, then one that follows it, in another call
    let both = superseding(step(2, 1, &[], "1.5", "2"), 1, &[1, 5]);
    apply(&mut ds, &[both], &o).unwrap();
    #[cfg(feature = "arrow")]
    {
        let mut file = vec![];
        ds.write_binary(&mut file).unwrap();
        ds = Dataset::read_binary(std::sync::Arc::clone(ds.profile_set()), &file).unwrap();
    }
    assert_eq!(info(&ds).shared, [id(2)]);
    let done = apply(&mut ds, &[step(3, 2, &[], "2", "3")], &o).unwrap();
    assert_eq!((done.instances.len(), line_r(&ds, "_a")), (2, Some(3.0)));
}

#[test]
fn headers_after_a_difference() {
    let set = registry();
    let o = ReadOptions::default();
    let d = || difference(2, 1, &[], "", &about("b", &r("5")));
    let edit = |i: Input, f: &dyn Fn(String) -> String| {
        let Input::Bytes { name, data } = i else {
            unreachable!()
        };
        bytes(&name, f(String::from_utf8(data).unwrap()))
    };
    // without an id
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let none = edit(d(), &|t| {
        t.replace(&format!(" rdf:about=\"{}\"", id(2)), "")
    });
    apply(&mut ds, &[none], &o).unwrap();
    let eq = ds.instances().next().unwrap();
    assert!(eq.info().model == Some(id(1)) && eq.is_changed());

    // named twice
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let mut to = ReadOptions::default();
    to.difference.to = vec!["eq.xml".into(), id(1)];
    assert_eq!(apply(&mut ds, &[d()], &to).unwrap().instances.len(), 1);
    assert_eq!(ds.instances().next().unwrap().info().model, Some(id(2)));

    // a DifferenceSet for a FullModel
    let nc = |n: u32, base: u32, from: &str, to: &str| {
        let part = |s: &str, x: &str| {
            let body = about("a", &r(x));
            format!(
                "<dcatcim:{s}Difference rdf:parseType=\"Statements\">{body}</dcatcim:{s}Difference>"
            )
        };
        let text = format!(
            r##"<dcatcim:DifferenceSet xmlns:dcatcim="https://cim4.eu/ns/dcatcim#" xmlns:dcat="http://www.w3.org/ns/dcat#" rdf:about="{}">
            <dcat:version>{n}</dcat:version><dcat:previousVersion rdf:resource="{}"/>{}{}</dcatcim:DifferenceSet>"##,
            id(n),
            id(base),
            part("reverse", from),
            part("forward", to),
        );
        bytes(&format!("nc{n}.xml"), bare(&text))
    };
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    apply(&mut ds, &[nc(2, 1, "1.5", "2")], &o).unwrap();
    let eq = ds.instances().next().unwrap();
    let h = Header::of(eq).unwrap();
    assert_eq!((h.id, h.version), (&*id(2), Some("2")));
    assert_eq!((h.supersedes, h.profiles.len()), (vec![&*id(1)], 1));
    let md = "http://iec.ch/TC57/61970-552/ModelDescription/1#";
    assert!(eq.header().all(|s| s.predicate.starts_with(md)));

    // and for a DCAT header, which keeps `dcat:previousVersion`
    let dcat = format!(
        r##"<dcat:Dataset xmlns:dcat="http://www.w3.org/ns/dcat#" xmlns:dct="http://purl.org/dc/terms/" rdf:about="{}">
        <dcat:version>1</dcat:version><dct:conformsTo rdf:resource="http://example.org/EQ/1.2"/></dcat:Dataset>{LINES}"##,
        id(1)
    );
    let mut ds = read(&set, &[bytes("eq.xml", bare(&dcat))], &o)
        .unwrap()
        .dataset;
    apply(&mut ds, &[nc(2, 1, "1.5", "2")], &o).unwrap();
    let h = Header::of(ds.instances().next().unwrap()).unwrap();
    assert_eq!((h.version, h.supersedes), (Some("2"), vec![&*id(1)]));
}

#[test]
fn dependencies_follow_several_differences() {
    let set = registry();
    let o = ReadOptions::default();
    let ssh = MODEL.replace("000000000001", "000000000005");
    let needs = format!(
        "<md:Model.DependentOn rdf:resource=\"{}\"/></md:FullModel>",
        id(1)
    );
    let ssh = ssh.replace("</md:FullModel>", &needs);
    let ssh = bytes("ssh.xml", bare(&format!("{ssh}<c:Line rdf:ID=\"_s\"/>")));
    let mut ds = read(&set, &[base(), ssh], &o).unwrap().dataset;
    let change = |x: &str, y: &str| (about("a", &r(x)), about("a", &r(y)));
    let (a, b) = (change("1.5", "2"), change("2", "3"));
    let all = [
        difference(2, 1, &[], &a.0, &a.1),
        difference(3, 2, &[], &b.0, &b.1),
    ];
    apply(&mut ds, &all, &o).unwrap();
    let mut t = ds.edit();
    let s = t.dataset().object("_s").unwrap().id();
    let name = attr(t.dataset().profile_set(), "Thing.name");
    t.set(s, name, Value::Text("S")).unwrap();
    t.commit().unwrap();
    let dir = std::env::temp_dir().join(format!("cimhare-dep-{}", std::process::id()));
    let report = write_dir(&mut ds, &dir, &WriteOptions::default());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(report.unwrap().not_loaded.is_empty());
    let h = Header::of(ds.instances().nth(1).unwrap()).unwrap();
    assert_eq!(h.dependent_on, [id(3)]);
}

#[test]
fn a_failed_add_leaves_no_objects() {
    let set = registry();
    let o = ReadOptions::default();
    let ds = read(&set, &[base()], &o).unwrap().dataset;
    let count = ds.objects().count();
    let pin = other("<c:Pin rdf:ID=\"_q\"><c:Pin.Line rdf:resource=\"#_nowhere\"/></c:Pin>");
    let bad = difference(2, 1, &[], &about("a", &r("7")), "");
    let (ds, e) = *read_more(ds, &[pin, bad], &o).unwrap_err();
    assert!(matches!(e, ReadError::Conflicts { .. }));
    assert_eq!(ds.objects().count(), count);
    assert!(ds.object("_nowhere").is_none() && ds.unresolved().next().is_none());
}

#[test]
fn differences_for_another_profile_set() {
    let set = registry();
    let d = difference(2, 1, &[], "", &about("a", &r("9")));
    let Input::Bytes { name, data } = d else {
        unreachable!()
    };
    let text = String::from_utf8(data).unwrap();
    let text = text.replace("example.org/cim", "example.org/other");
    let e = read(&set, &[base(), bytes(&name, text)], &ReadOptions::default()).unwrap_err();
    assert!(matches!(e, ReadError::MixedProfileSets { .. }), "{e}");
}

fn edit(i: Input, f: impl Fn(String) -> String) -> Input {
    let Input::Bytes { name, data } = i else {
        unreachable!()
    };
    bytes(&name, f(String::from_utf8(data).unwrap()))
}

#[test]
fn redo_after_a_failed_add() {
    let set = registry();
    let o = ReadOptions {
        record: true,
        ..ReadOptions::default()
    };
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let c = ds.checkpoint(None);
    let x = "<c:Line rdf:ID=\"_l\"/><x:Zebra rdf:ID=\"_z\"/><c:Pin rdf:ID=\"_q\"/>";
    let mut ds = read_more(ds, &[other(x)], &o).unwrap().dataset;
    let with = loaded(&ds);
    ds.undo().unwrap();
    // its tables come between the empty ones of the first
    let y = "<c:Line rdf:ID=\"_m\"/><x:Bird rdf:ID=\"_b2\"/><x:Zebra rdf:ID=\"_z2\"/>";
    let bad = difference(2, 1, &[], &about("a", &r("7")), "");
    let (mut ds, _) = *read_more(ds, &[other(y), bad], &o).unwrap_err();
    assert!(ds.redo().unwrap().is_some());
    assert_eq!(loaded(&ds), with);
    let class = |x: &str| {
        ds.object(x)
            .unwrap()
            .class()
            .map(|c| c.local_name().to_owned())
    };
    assert_eq!((class("_q").as_deref(), class("_z")), (Some("Pin"), None));
    ds.undo_to(c).unwrap();
    assert_eq!(ds.instances().len(), 1);
}

#[test]
fn a_new_object_that_another_target_describes() {
    let set = registry();
    let o = ReadOptions::default();
    // the other model is an SSH, which does not define lines
    let ssh = set.get("test").unwrap().profiles();
    let mut ssh = ssh.map(|p| p.uris().next().unwrap().to_owned());
    let ssh = ssh.find(|u| u != "http://example.org/EQ/1.2").unwrap();
    let ssh = edit(other("<c:Line rdf:about=\"#_x\"/>"), |t| {
        t.replace("http://example.org/EQ/1.2", &ssh)
    });
    let mut ds = read(&set, &[ssh, base()], &o).unwrap().dataset;
    assert!(!ds.object("_x").unwrap().is_defined());
    let new = format!("<c:Line rdf:ID=\"_x\">{}</c:Line>", name("X"));
    let d = superseding(difference(2, 1, &[], "", &new), 1, &[1, 5]);
    assert_eq!(apply(&mut ds, &[d], &o).unwrap().conflicts, []);
    let x = ds.object("_x").unwrap();
    assert!(x.is_defined());
    let eq = x
        .fragments()
        .find(|f| f.instance().info().name == "eq.xml")
        .unwrap();
    assert_eq!((eq.spelling(), eq.attributes().count()), (Spelling::Id, 1));
}

#[test]
fn objects_with_two_classes() {
    let set = registry();
    let o = ReadOptions::default();
    let both = |line: &str, pin: &str| {
        format!("<c:Line rdf:about=\"#_a\">{line}</c:Line><c:Pin rdf:about=\"#_a\">{pin}</c:Pin>")
    };
    let model = bytes(
        "eq.xml",
        bare(&format!("{MODEL}{}", both(&name("A"), &name("A")))),
    );
    let open = || {
        read(&set, std::slice::from_ref(&model), &o)
            .unwrap()
            .dataset
    };
    let mut ds = open();
    let before = loaded(&ds);
    let c = ds.checkpoint(None);
    let d = difference(
        2,
        1,
        &[],
        "<c:Line rdf:about=\"#_a\"/>",
        "<c:Pin rdf:about=\"#_a\"/>",
    );
    apply(&mut ds, &[d], &o).unwrap();
    let a = ds.object("_a").unwrap();
    assert_eq!(
        (a.fragments().count(), a.class().unwrap().local_name()),
        (1, "Pin")
    );
    assert!(a.get(attr(ds.profile_set(), "Thing.name")).is_some());
    ds.undo_to(c).unwrap();
    assert_eq!(loaded(&ds), before);

    let mut ds = open();
    let d = difference(2, 1, &[], &both(&name("A"), &name("A")), "");
    assert_eq!(apply(&mut ds, &[d], &o).unwrap().conflicts, []);
    assert!(ds.object("_a").is_none());
}

#[test]
fn another_class_than_expected() {
    let set = registry();
    let mut o = ReadOptions::default();
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let d = || {
        let to = "<c:Pin rdf:about=\"#_a\"/>";
        difference(2, 1, &[], "", to)
    };
    assert!(apply(&mut ds, &[d()], &o).is_err());
    o.difference.on_conflict = OnConflict::Ignore;
    let done = apply(&mut ds, &[d()], &o).unwrap();
    assert_eq!(done.conflicts.len(), 1);
    let a = ds.object("_a").unwrap();
    assert_eq!(
        (a.fragments().count(), a.class().unwrap().local_name()),
        (1, "Pin")
    );
}

#[test]
fn odd_difference_files() {
    let set = registry();
    let o = ReadOptions::default();
    let d = || difference(2, 1, &[], "", &about("b", &r("5")));
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let twice = edit(d(), |t| {
        let (a, b) = (
            t.find("<dm:DifferenceModel").unwrap(),
            t.find("</rdf:RDF>").unwrap(),
        );
        format!("{}{}{}", &t[..b], &t[a..b], &t[b..])
    });
    let e = apply(&mut ds, &[twice], &o).unwrap_err();
    assert!(e.to_string().contains("only one"), "{e}");
    // empty, and without parseType
    let start = "<dm:reverseDifferences parseType=\"Statements\"></dm:reverseDifferences>";
    let empty = edit(d(), |t| {
        assert!(t.contains(start));
        t.replace(start, "<dm:reverseDifferences/>")
    });
    apply(&mut ds, &[empty], &o).unwrap();
    let eq = ds.instances().next().unwrap();
    assert!(eq.header().all(|s| !s.predicate.contains("Difference")));

    let ttl = format!(
        "@prefix d: <https://cim4.eu/ns/dcatcim#> . <{}> a d:DifferenceSet .",
        id(2)
    );
    let e = read(&set, &[base(), bytes("d.ttl", ttl)], &o).unwrap_err();
    assert!(matches!(e, ReadError::DifferenceFormat(_)), "{e}");
}

#[test]
fn ids_after_a_difference() {
    let set = registry();
    let o = ReadOptions::default();
    // the identifier of a DCAT header
    let dcat = |n: u32, class: &str, more: &str| {
        format!(
            r##"<{class} xmlns:dcat="http://www.w3.org/ns/dcat#" xmlns:dct="http://purl.org/dc/terms/" xmlns:dcatcim="https://cim4.eu/ns/dcatcim#" rdf:about="{}">{more}</{class}>"##,
            id(n)
        )
    };
    let own = format!(
        "<dct:identifier>{}</dct:identifier><dct:conformsTo rdf:resource=\"http://example.org/EQ/1.2\"/>",
        &id(1)[9..]
    );
    let eq = bytes("eq.xml", bare(&(dcat(1, "dcat:Dataset", &own) + LINES)));
    let link = format!("<dcat:previousVersion rdf:resource=\"{}\"/>", id(1));
    let d = bytes("d.xml", bare(&dcat(2, "dcatcim:DifferenceSet", &link)));
    let mut ds = read(&set, &[eq, d], &o).unwrap().dataset;
    let said = |ds: &Dataset| -> Vec<String> {
        let eq = ds.instances().next().unwrap();
        let all = eq.header().filter(|s| s.predicate.ends_with("identifier"));
        all.map(|s| format!("{:?}", s.value)).collect()
    };
    assert!(said(&ds).len() == 1 && said(&ds)[0].contains(&id(2)[9..]));
    // `dcat:previousVersion` is replaced too
    let i = InstanceId::from_index(0);
    let mut t = ds.edit();
    set_header_field(&mut t, i, HeaderField::Supersedes, &[&id(9)]).unwrap();
    t.commit().unwrap();
    assert_eq!(Header::of(ds.instance(i)).unwrap().supersedes, [id(9)]);

    // a dependency on a difference that changed two files
    let both = difference(2, 1, &[], "", &about("b", &r("5")));
    let both = superseding(both, 1, &[1, 5]);
    let next = difference(3, 1, &[2], "", &about("b", &name("B")));
    let ds = read(&set, &[base(), other(""), both, next], &o)
        .unwrap()
        .dataset;
    let h = Header::of(ds.instances().next().unwrap()).unwrap();
    assert_eq!((h.id, h.dependent_on.len()), (&*id(3), 0));

    // a new model with edits does not go out with the id of the difference
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let mut t = ds.edit();
    let profiles = t
        .dataset()
        .instances()
        .next()
        .unwrap()
        .info()
        .profiles
        .clone();
    let model = NewModel {
        name: "new.xml".into(),
        profiles,
        ..NewModel::default()
    };
    add_model(&mut t, &model).unwrap();
    t.commit().unwrap();
    let mut to = ReadOptions::default();
    to.difference.to = vec!["new.xml".into()];
    let d = difference(2, 1, &[], "", "<c:Line rdf:ID=\"_n\"/>");
    apply(&mut ds, &[d], &to).unwrap();
    let dir = std::env::temp_dir().join(format!("cimhare-ids-{}", std::process::id()));
    write_dir(&mut ds, &dir, &WriteOptions::default()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let h = Header::of(ds.instances().nth(1).unwrap()).unwrap();
    assert!(h.id != id(2) && h.supersedes == [id(2)], "{h:?}");
}

#[test]
fn only_what_a_difference_describes_is_unchanged() {
    let set = registry();
    let o = ReadOptions::default();
    let one = |base: u32, needs: &[u32]| {
        let d = difference(2, 1, &[], "", &about("b", &r("5")));
        [d, difference(3, base, needs, "", &about("p", &name("P")))]
    };
    let changed = |all: &[Input], o: &ReadOptions| {
        let mut ds = read(&set, &[base()], o).unwrap().dataset;
        apply(&mut ds, all, o).unwrap();
        ds.instances().next().unwrap().is_changed()
    };
    assert!(!changed(&one(2, &[]), &o) && !changed(&one(1, &[2]), &o));
    // the second says what changes in version 1, but the model is at 2
    assert!(changed(&one(1, &[]), &o));
    let mut to = ReadOptions::default();
    to.difference.to = vec!["eq.xml".into()];
    assert!(changed(
        &[difference(2, 7, &[], "", &about("b", &r("5")))],
        &to
    ));
}

#[test]
fn an_undeclared_value_that_does_not_fit() {
    let set = registry();
    let mut o = ReadOptions::default();
    o.difference.on_conflict = OnConflict::Ignore;
    let mut ds = read(&set, &[base()], &o).unwrap().dataset;
    let note = |x: &str| about("a", &format!("<x:note>{x}</x:note>"));
    let d = difference(2, 1, &[], &note("other"), &note("new"));
    let done = apply(&mut ds, &[d], &o).unwrap();
    assert_eq!(done.conflicts.len(), 1);
    assert_eq!(done.conflicts[0].misfit.found.as_deref(), Some("old"));
    let a = ds.object("_a").unwrap();
    let all: Vec<_> = a.fragments().flat_map(|f| f.undeclared()).collect();
    assert!(all.len() == 1 && format!("{:?}", all[0].value).contains("new"));
}

#[test]
fn one_of_two_classes_goes() {
    let set = registry();
    let o = ReadOptions::default();
    let both = "<c:Line rdf:about=\"#_a\"><c:Thing.name>A</c:Thing.name></c:Line><c:Pin rdf:about=\"#_a\"/>";
    let model = bytes("eq.xml", bare(&format!("{MODEL}{both}")));
    let mut ds = read(&set, &[model], &o).unwrap().dataset;
    let d = difference(2, 1, &[], "<c:Line rdf:about=\"#_a\"/>", "");
    assert_eq!(apply(&mut ds, &[d], &o).unwrap().conflicts, []);
    let a = ds.object("_a").unwrap();
    assert_eq!(
        (a.fragments().count(), a.class().unwrap().local_name()),
        (1, "Pin")
    );
    assert!(a.get(attr(ds.profile_set(), "Thing.name")).is_some());
}

#[cfg(feature = "arrow")]
#[test]
fn binary_after_changes() {
    let set = registry();
    let o = ReadOptions {
        record: true,
        ..ReadOptions::default()
    };
    let address = |street: &str| {
        format!(
            "<c:Line.address><c:Address><c:Thing.name>{street}</c:Thing.name><x:deep rdf:parseType=\"Resource\"><x:er>{street}</x:er></x:deep></c:Address></c:Line.address>"
        )
    };
    let line = |n: &str| format!("<c:Line rdf:ID=\"_{n}\">{}</c:Line>", address(n));
    let model = bytes(
        "eq.xml",
        bare(&format!("{MODEL}{}{}{}", line("a"), line("b"), line("c"))),
    );
    let mut ds = read(&set, &[model], &o).unwrap().dataset;
    let same = |ds: &Dataset| {
        let mut file = vec![];
        ds.write_binary(&mut file).unwrap();
        let again = Dataset::read_binary(std::sync::Arc::clone(ds.profile_set()), &file).unwrap();
        assert_eq!(loaded(&again), loaded(ds));
    };
    let start = loaded(&ds);
    let c = ds.checkpoint(None);
    let swap = |from: &str, to: &str| {
        difference(
            2,
            1,
            &[],
            &about("b", &address(from)),
            &about("b", &address(to)),
        )
    };
    assert!(apply(&mut ds, &[swap("wrong", "new")], &o).is_err());
    same(&ds);
    apply(&mut ds, &[swap("b", "new")], &o).unwrap();
    same(&ds);
    assert!(format!("{:?}", loaded(&ds)).contains("new"));
    ds.undo_to(c).unwrap();
    assert_eq!(loaded(&ds), start);
    same(&ds);
    // a load that was undone, and one that failed
    let mut ds = read_more(ds, &[other(&line("x"))], &o).unwrap().dataset;
    same(&ds);
    ds.undo().unwrap();
    same(&ds);
    let (ds, _) = *read_more(ds, &[other(&line("y")), swap("wrong", "new")], &o).unwrap_err();
    same(&ds);
}

#[test]
fn the_same_value_with_two_classes() {
    let set = registry();
    let o = ReadOptions::default();
    let body = format!("{}<x:note>n</x:note>", name("A"));
    let both =
        format!("<c:Line rdf:about=\"#_a\">{body}</c:Line><c:Pin rdf:about=\"#_a\">{body}</c:Pin>");
    let model = bytes("eq.xml", bare(&format!("{MODEL}{both}")));
    let open = || {
        read(&set, std::slice::from_ref(&model), &o)
            .unwrap()
            .dataset
    };
    let values = |ds: &Dataset| {
        let a = ds.object("_a").unwrap();
        let names = a.fragments().flat_map(|f| f.attributes());
        let names: Vec<_> = names.map(|v| format!("{:?}", v.1)).collect();
        (names, a.fragments().flat_map(|f| f.undeclared()).count())
    };
    let mut ds = open();
    let new = format!("{}<x:note>m</x:note>", name("B"));
    let d = difference(2, 1, &[], &about("a", &body), &about("a", &new));
    assert_eq!(apply(&mut ds, &[d], &o).unwrap().conflicts, []);
    assert_eq!(values(&ds), (vec!["Text(\"B\")".to_owned()], 1));
    let mut ds = open();
    let d = difference(2, 1, &[], "<c:Line rdf:about=\"#_a\"/>", "");
    apply(&mut ds, &[d], &o).unwrap();
    assert_eq!(values(&ds), (vec!["Text(\"A\")".to_owned()], 1));
}

#[test]
fn both_forms_of_the_scenario_time() {
    let set = registry();
    let o = ReadOptions::default();
    let start = |t: &str| format!("<dcat:startDate>{t}</dcat:startDate>");
    let period = |t: &str| {
        format!(
            "<dct:temporal><dct:PeriodOfTime>{}</dct:PeriodOfTime></dct:temporal>",
            start(t)
        )
    };
    let node = |n: u32, class: &str, more: &str| {
        format!(
            r##"<{class} xmlns:dcat="http://www.w3.org/ns/dcat#" xmlns:dct="http://purl.org/dc/terms/" xmlns:dcatcim="https://cim4.eu/ns/dcatcim#" rdf:about="{}">{more}</{class}>"##,
            id(n)
        )
    };
    let profile = "<dct:conformsTo rdf:resource=\"http://example.org/EQ/1.2\"/>";
    let link = format!("<dcat:previousVersion rdf:resource=\"{}\"/>", id(1));
    for (old, new) in [
        (start("2024"), period("2025")),
        (period("2024"), start("2025")),
    ] {
        let eq = bytes("eq.xml", bare(&node(1, "dcat:Dataset", &(old + profile))));
        let d = node(2, "dcatcim:DifferenceSet", &(new + &link));
        let ds = read(&set, &[eq, bytes("d.xml", bare(&d))], &o)
            .unwrap()
            .dataset;
        let eq = ds.instances().next().unwrap();
        assert_eq!(Header::of(eq).unwrap().scenario_time, Some("2025"));
        assert!(
            !eq.header()
                .any(|s| format!("{:?}", s.value).contains("2024"))
        );
    }
}
