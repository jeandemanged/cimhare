// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! CIM/XML parser (IEC 61970-552), the only file that knows `quick-xml`.
//!
//! Objects are streamed. Nested values, headers and `rdf:Description` go through [`Node`].
//! `quick-xml` accepts some documents that are not well-formed. Those that could lose or damage data
//! are refused here: control characters, several roots, and text outside properties.

use crate::ReadError;
use crate::fill::{Fill, Head, Id, Name, Names, Node, NodeValue, Property, RDF};
use crate::header::{DCAT, DCATCIM, DM, MD};
use crate::xml_write::is_name;
use cimhare_meta::SourceLocation;
use cimhare_store::Spelling;
use hashbrown::HashMap;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use std::io::{self, BufRead, Read};

/// Deepest nesting of values. CIM compounds need three levels.
const MAX_DEPTH: usize = 50;

/// Buffers the input and knows the current line.
struct Lines<'r> {
    inner: &'r mut dyn BufRead,
    buffer: Vec<u8>,
    used: usize,
    /// Line at `counted`, which is at most `used`.
    line: usize,
    counted: usize,
}
impl<'r> Lines<'r> {
    fn new(inner: &'r mut dyn BufRead) -> Self {
        Lines {
            inner,
            buffer: vec![],
            used: 0,
            line: 1,
            counted: 0,
        }
    }
    /// Counts only what was read since the last call.
    fn line(&mut self) -> u32 {
        self.line += memchr::memchr_iter(b'\n', &self.buffer[self.counted..self.used]).count();
        self.counted = self.used;
        u32::try_from(self.line).unwrap_or(u32::MAX)
    }
}
impl Read for Lines<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.fill_buf()?.read(out)?;
        self.consume(n);
        Ok(n)
    }
}
impl BufRead for Lines<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.used == self.buffer.len() {
            self.line();
            self.buffer.clear();
            (self.used, self.counted) = (0, 0);
            let data = self.inner.fill_buf()?;
            let n = data.len();
            self.buffer.extend_from_slice(data);
            self.inner.consume(n);
        }
        Ok(&self.buffer[self.used..])
    }
    fn consume(&mut self, n: usize) {
        self.used = (self.used + n).min(self.buffer.len());
    }
}

enum Token {
    Start { name: Name, empty: bool },
    End,
    Eof,
}

/// RDF attributes of the last start tag.
#[derive(Default)]
struct Attributes {
    id: Id,
    /// Reused; valid if `has_resource`.
    resource: String,
    has_resource: bool,
    datatype: Option<String>,
    parse_type: Option<String>,
    /// `xml:lang`, own or inherited.
    language: Option<String>,
    /// Properties written as attributes.
    others: Vec<(Name, String)>,
}

/// Value of a property. `Reference` is in `attributes.resource`, `Text` is in `text`.
enum Content {
    Reference,
    Text,
    Local(String),
    Node(Node),
    /// The statements of a difference model.
    Skipped,
}

/// What an element with `xmlns` or `xml:lang` changes until it ends.
struct Scope {
    depth: usize,
    namespaces: usize,
    language: Option<String>,
}

struct Parser<'r> {
    file: &'r str,
    reader: Reader<Lines<'r>>,
    buffer: Vec<u8>,
    depth: usize,
    /// The last start tag was `<x/>`: it ends before the next token.
    ends: bool,
    scopes: Vec<Scope>,
    /// Prefix, namespace. The last one wins.
    namespaces: Vec<(String, String)>,
    /// Names by prefixed name, for the current namespaces.
    cache: HashMap<String, Name>,
    aliases: &'r [(String, String)],
    /// Aliases found and not reported yet.
    replaced: Vec<(usize, u32)>,
    attributes: Attributes,
    text: String,
    base: Option<String>,
    description: Name,
    in_difference: bool,
}

/// Opens the parser and reads the root element.
fn with_parser<T>(
    file: &str,
    input: &mut dyn BufRead,
    aliases: &[(String, String)],
    names: &mut Names,
    f: impl FnOnce(&mut Parser<'_>, &mut Names) -> Result<T, ReadError>,
) -> Result<T, ReadError> {
    let io = |source| ReadError::Io {
        path: file.into(),
        source,
    };
    let encoding = encoding(input.fill_buf().map_err(io)?);
    if let Some(encoding) = encoding {
        let mut bytes = vec![];
        input.read_to_end(&mut bytes).map_err(io)?;
        let (text, _, errors) = encoding.decode(&bytes);
        if errors {
            let location = SourceLocation {
                source: file.into(),
                line: 1,
            };
            let message = format!("the file is not valid {}", encoding.name());
            return Err(ReadError::Syntax { location, message });
        }
        return parse(file, &mut text.as_bytes(), aliases, names, f);
    }
    parse(file, input, aliases, names, f)
}

fn parse<T>(
    file: &str,
    input: &mut dyn BufRead,
    aliases: &[(String, String)],
    names: &mut Names,
    f: impl FnOnce(&mut Parser<'_>, &mut Names) -> Result<T, ReadError>,
) -> Result<T, ReadError> {
    let mut p = Parser {
        file,
        reader: Reader::from_reader(Lines::new(input)),
        buffer: vec![],
        depth: 0,
        ends: false,
        scopes: vec![],
        namespaces: vec![("xml".into(), "http://www.w3.org/XML/1998/namespace".into())],
        cache: HashMap::new(),
        aliases,
        replaced: vec![],
        attributes: Attributes::default(),
        text: String::new(),
        base: None,
        description: names.add(&format!("{RDF}Description")),
        in_difference: false,
    };
    match p.next(names)? {
        Token::Start { name, empty: false } if names.iri(name) == format!("{RDF}RDF") => {}
        Token::Start { name, empty: true } if names.iri(name) == format!("{RDF}RDF") => {}
        Token::Start { name, .. } => {
            return Err(p.error(format!(
                "not a CIM/XML file: the root element is {}",
                names.iri(name)
            )));
        }
        _ => return Err(p.error("not a CIM/XML file: no element")),
    }
    f(&mut p, names)
}

/// Encoding to convert from, or `None` for UTF-8.
fn encoding(start: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    if let Some((e, _)) = encoding_rs::Encoding::for_bom(start) {
        return Some(e).filter(|e| *e != encoding_rs::UTF_8);
    }
    if start.starts_with(b"<\0?\0") {
        return Some(encoding_rs::UTF_16LE);
    }
    if start.starts_with(b"\0<\0?") {
        return Some(encoding_rs::UTF_16BE);
    }
    let declaration = start.strip_prefix(b"<?xml")?;
    let declaration = &declaration[..memchr::memmem::find(declaration, b"?>")?];
    let value = &declaration[memchr::memmem::find(declaration, b"encoding")? + 8..];
    let label = value.split(|b| matches!(b, b'"' | b'\'')).nth(1)?;
    // a file that is read as bytes cannot be in UTF-16, whatever it says
    let e = encoding_rs::Encoding::for_label(label)?;
    Some(e).filter(|e| *e != encoding_rs::UTF_8 && e.is_ascii_compatible())
}

/// XML allows no control characters but tab and line ends.
fn has_control(s: &str) -> bool {
    s.bytes().fold(false, |bad, b| {
        bad | (b < 0x20 && b != b'\t' && b != b'\n' && b != b'\r')
    })
}
fn is_blank(s: &str) -> bool {
    s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
}

impl<'r> Parser<'r> {
    fn line(&mut self) -> u32 {
        self.reader.get_mut().line()
    }
    fn error(&mut self, message: impl Into<String>) -> ReadError {
        let location = SourceLocation {
            source: self.file.into(),
            line: self.line(),
        };
        ReadError::Syntax {
            location,
            message: message.into(),
        }
    }
    fn xml_error(&mut self, e: quick_xml::Error) -> ReadError {
        match e {
            quick_xml::Error::Io(e) => ReadError::Io {
                path: self.file.into(),
                source: io::Error::new(e.kind(), e.to_string()),
            },
            e => self.error(e.to_string()),
        }
    }

    /// Next start or end tag. Text in between is added to `self.text`.
    fn next(&mut self, names: &mut Names) -> Result<Token, ReadError> {
        if std::mem::take(&mut self.ends) {
            self.close();
        }
        let mut buffer = std::mem::take(&mut self.buffer);
        let token = loop {
            buffer.clear();
            let event = self
                .reader
                .read_event_into(&mut buffer)
                .map_err(|e| self.xml_error(e))?;
            let empty = matches!(event, Event::Empty(_));
            match event {
                Event::Start(e) | Event::Empty(e) => {
                    self.depth += 1;
                    self.ends = empty;
                    break Token::Start {
                        name: self.start(&e, names)?,
                        empty,
                    };
                }
                Event::End(_) => {
                    self.close();
                    break Token::End;
                }
                Event::Text(t) => {
                    let t = t.xml10_content();
                    if has_control(&t) {
                        return Err(self.error("control character in text"));
                    }
                    self.text.push_str(&t);
                }
                Event::CData(t) => {
                    let t = t.xml10_content();
                    if has_control(&t) {
                        return Err(self.error("control character in text"));
                    }
                    self.text.push_str(&t);
                }
                Event::GeneralRef(r) => {
                    let c = r.resolve_char_ref().map_err(|e| self.xml_error(e))?;
                    let c = c.or(match &*r {
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "amp" => Some('&'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ => None,
                    });
                    match c {
                        Some(c) if c >= ' ' || matches!(c, '\t' | '\n' | '\r') => self.text.push(c),
                        Some(_) => return Err(self.error("control character in text")),
                        None => {
                            return Err(
                                self.error(format!("entity &{};, which is not supported", &*r))
                            );
                        }
                    }
                }
                Event::Eof if self.depth > 0 => {
                    return Err(self.error("the file ends inside an element; it may be cut off"));
                }
                Event::Eof => break Token::Eof,
                Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
            }
        };
        self.buffer = buffer;
        Ok(token)
    }

    fn close(&mut self) {
        while self.scopes.last().is_some_and(|s| s.depth == self.depth) {
            let Some(s) = self.scopes.pop() else { break };
            if s.namespaces != self.namespaces.len() {
                self.namespaces.truncate(s.namespaces);
                self.cache.clear();
            }
        }
        self.depth = self.depth.saturating_sub(1);
    }

    fn value<'e>(
        &mut self,
        a: &quick_xml::events::attributes::Attribute<'e>,
    ) -> Result<std::borrow::Cow<'e, str>, ReadError> {
        let v = a
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|e| self.xml_error(e))?;
        if has_control(&v) {
            return Err(self.error("control character in an attribute"));
        }
        Ok(v)
    }

    /// Reads the attributes of a start tag and returns its name.
    fn start(&mut self, e: &BytesStart<'_>, names: &mut Names) -> Result<Name, ReadError> {
        let special =
            |a: quick_xml::events::attributes::Attribute<'_>| a.key.as_ref().starts_with("xml");
        if e.attributes().with_checks(false).flatten().any(special) {
            self.scope(e)?;
        }
        let name = e.name();
        let name = self.resolve(name.as_ref(), true, names)?;
        let mut at = std::mem::take(&mut self.attributes);
        at.has_resource = false;
        at.datatype = None;
        at.parse_type = None;
        at.others.clear();
        at.language = self
            .scopes
            .iter()
            .rev()
            .find_map(|s| s.language.clone())
            .filter(|l| !l.is_empty());
        let mut old = match std::mem::take(&mut at.id) {
            Id::Iri(s, _) => s,
            _ => String::new(),
        };
        for a in e.attributes() {
            let a = a.map_err(|e| self.error(e.to_string()))?;
            let key = a.key.as_ref();
            if key == "xmlns" || key.starts_with("xmlns:") || key.starts_with("xml:") {
                continue;
            }
            let v = self.value(&a)?;
            // `about` without prefix is old RDF, but it is found in files
            let known = match key.split_once(':') {
                Some((p, l)) if self.namespace(p) == Some(RDF) => Some(l),
                None => Some(key),
                _ => None,
            };
            let mut set_id = |v: &str, s: Spelling| {
                old.clear();
                old.push_str(v);
                at.id = Id::Iri(std::mem::take(&mut old), s);
            };
            match known {
                Some("ID") => set_id(&v, Spelling::Id),
                Some("about") if v.starts_with('#') => set_id(&v, Spelling::AboutFragment),
                Some("about") if v.starts_with("urn:uuid:") => set_id(&v, Spelling::AboutUrn),
                Some("about") => set_id(&v, Spelling::AboutIri),
                Some("nodeID") => at.id = Id::Local(v.into_owned()),
                Some("resource") => {
                    at.resource.clear();
                    at.resource.push_str(&v);
                    at.has_resource = true;
                }
                Some("datatype") => at.datatype = Some(v.into_owned()),
                Some("parseType") => at.parse_type = Some(v.into_owned()),
                _ if self.depth == 1 => {} // such as xsi:schemaLocation on the root
                _ => {
                    let n = self.resolve(key, false, names)?;
                    at.others.push((n, v.into_owned()));
                }
            }
        }
        self.attributes = at;
        Ok(name)
    }

    /// Handles `xmlns`, `xml:lang` and `xml:base`.
    fn scope(&mut self, e: &BytesStart<'_>) -> Result<(), ReadError> {
        let namespaces = self.namespaces.len();
        let mut language = None;
        for a in e.attributes() {
            let a = a.map_err(|e| self.error(e.to_string()))?;
            let key = a.key.as_ref();
            let prefix = if key == "xmlns" {
                Some("")
            } else {
                key.strip_prefix("xmlns:")
            };
            if let Some(prefix) = prefix {
                let mut iri = self.value(&a)?.into_owned();
                if let Some(i) = self.aliases.iter().position(|(wrong, _)| *wrong == iri) {
                    iri.clone_from(&self.aliases[i].1);
                    let line = self.line();
                    self.replaced.push((i, line));
                }
                self.namespaces.push((prefix.into(), iri));
            } else if key == "xml:lang" {
                language = Some(self.value(&a)?.into_owned());
            } else if key == "xml:base" && self.depth == 1 {
                self.base = Some(self.value(&a)?.into_owned());
            }
        }
        if namespaces != self.namespaces.len() {
            self.cache.clear();
        }
        if namespaces != self.namespaces.len() || language.is_some() {
            self.scopes.push(Scope {
                depth: self.depth,
                namespaces,
                language,
            });
        }
        Ok(())
    }

    fn namespace(&self, prefix: &str) -> Option<&str> {
        self.namespaces
            .iter()
            .rev()
            .find(|n| n.0 == prefix)
            .map(|n| n.1.as_str())
    }
    fn resolve(&mut self, name: &str, element: bool, names: &mut Names) -> Result<Name, ReadError> {
        if let Some(n) = self.cache.get(name) {
            return Ok(*n);
        }
        let (prefix, local) = name.split_once(':').unwrap_or(("", name));
        let ns = self
            .namespace(prefix)
            .filter(|n| !n.is_empty() && (element || !prefix.is_empty()));
        let Some(ns) = ns else {
            return Err(self.error(format!("{name} has no namespace")));
        };
        if !is_name(local) {
            return Err(self.error(format!("{name:?} is not a valid name")));
        }
        let n = names.add(&format!("{ns}{local}"));
        self.cache.insert(name.into(), n);
        Ok(n)
    }

    /// Text is only allowed inside properties.
    fn no_text(&mut self) -> Result<(), ReadError> {
        if !is_blank(&self.text) {
            let text: String = self.text.trim().chars().take(40).collect();
            return Err(self.error(format!("unexpected text {text:?}")));
        }
        self.text.clear();
        Ok(())
    }
    fn expect_end(&mut self, names: &mut Names) -> Result<(), ReadError> {
        match self.next(names)? {
            Token::End => self.no_text(),
            _ => Err(self.error("a property has several values")),
        }
    }

    /// Reads the value of the property whose start tag was just read, up to its end tag.
    fn property(
        &mut self,
        empty: bool,
        depth: usize,
        names: &mut Names,
    ) -> Result<Content, ReadError> {
        if !self.attributes.others.is_empty() {
            return Err(self.error("attributes on a property are not supported"));
        }
        self.text.clear();
        match self.attributes.parse_type.as_deref() {
            None => {}
            Some("Resource") => {
                let line = self.line();
                let properties = self.properties(empty, depth + 1, names)?;
                return Ok(Content::Node(Node {
                    class: None,
                    id: Id::None,
                    properties,
                    line,
                }));
            }
            Some("Statements") if self.in_difference => {
                self.skip(empty, names)?;
                return Ok(Content::Skipped);
            }
            Some(t) => return Err(self.error(format!("rdf:parseType=\"{t}\" is not supported"))),
        }
        let local = match &self.attributes.id {
            Id::None => None,
            Id::Local(l) => Some(Content::Local(l.clone())),
            Id::Iri(..) => return Err(self.error("a property cannot have rdf:ID or rdf:about")),
        };
        let reference = self.attributes.has_resource.then_some(Content::Reference);
        if let Some(c) = local.or(reference) {
            if !empty {
                self.expect_end(names)?;
            }
            return Ok(c);
        }
        if empty {
            return Ok(Content::Text);
        }
        match self.next(names)? {
            Token::Start { name, empty } => {
                self.no_text()?;
                let node = self.node(name, empty, depth + 1, names)?;
                self.expect_end(names)?;
                Ok(Content::Node(node))
            }
            _ => Ok(Content::Text),
        }
    }

    fn properties(
        &mut self,
        empty: bool,
        depth: usize,
        names: &mut Names,
    ) -> Result<Vec<Property>, ReadError> {
        if depth > MAX_DEPTH {
            return Err(self.error("values are nested too deeply"));
        }
        let mut out = vec![];
        if empty {
            return Ok(out);
        }
        while let Token::Start { name, empty } = self.next(names)? {
            self.no_text()?;
            let line = self.line();
            let value = match self.property(empty, depth, names)? {
                Content::Reference => NodeValue::Reference(self.attributes.resource.clone()),
                Content::Text => NodeValue::Text {
                    text: std::mem::take(&mut self.text),
                    datatype: self.attributes.datatype.take(),
                    language: self.attributes.language.take(),
                },
                Content::Local(l) => NodeValue::Node(Node {
                    id: Id::Local(l),
                    line,
                    ..Node::default()
                }),
                Content::Node(n) => NodeValue::Node(n),
                Content::Skipped => continue,
            };
            out.push(Property { name, line, value });
        }
        self.no_text()?;
        Ok(out)
    }

    /// Reads the rest of an object or compound into memory.
    fn node(
        &mut self,
        name: Name,
        empty: bool,
        depth: usize,
        names: &mut Names,
    ) -> Result<Node, ReadError> {
        let line = self.line();
        let id = std::mem::take(&mut self.attributes.id);
        let mut properties = self.attribute_properties(line);
        properties.extend(self.properties(empty, depth, names)?);
        let mut class = Some(name);
        if name == self.description {
            // the class is given by the first rdf:type
            let is_type = |p: &Property| names.iri(p.name).strip_prefix(RDF) == Some("type");
            let at = properties
                .iter()
                .position(|p| is_type(p) && matches!(p.value, NodeValue::Reference(_)));
            class = match at.map(|i| properties.remove(i).value) {
                Some(NodeValue::Reference(r)) => {
                    let alias = self.aliases.iter().find_map(|(wrong, right)| {
                        Some(format!("{right}{}", r.strip_prefix(wrong.as_str())?))
                    });
                    Some(names.add(&alias.unwrap_or(r)))
                }
                _ => None,
            };
        }
        Ok(Node {
            class,
            id,
            properties,
            line,
        })
    }
    fn attribute_properties(&mut self, line: u32) -> Vec<Property> {
        let language = &self.attributes.language;
        let property = |(name, text)| Property {
            name,
            line,
            value: NodeValue::Text {
                text,
                datatype: None,
                language: language.clone(),
            },
        };
        std::mem::take(&mut self.attributes.others)
            .into_iter()
            .map(property)
            .collect()
    }

    fn skip(&mut self, empty: bool, names: &mut Names) -> Result<(), ReadError> {
        let mut open = usize::from(!empty);
        while open > 0 {
            match self.next(names)? {
                Token::Start { empty, .. } => open += usize::from(!empty),
                _ => open -= 1,
            }
        }
        self.text.clear();
        Ok(())
    }
}

/// Reads up to the end of the header. A file that does not start with its header is read until one is
/// found.
pub(crate) fn head(
    file: &str,
    input: &mut dyn BufRead,
    aliases: &[(String, String)],
) -> Result<Head, ReadError> {
    let mut names = Names::default();
    let (full, dataset, difference, set) = (
        names.add(&format!("{MD}FullModel")),
        names.add(&format!("{DCAT}Dataset")),
        names.add(&format!("{DM}DifferenceModel")),
        names.add(&format!("{DCATCIM}DifferenceSet")),
    );
    let mut head = Head::default();
    with_parser(file, input, aliases, &mut names, |p, names| {
        head.prefixes = p.namespaces[1..].to_vec();
        head.base = p.base.take();
        if p.ends {
            return Ok(());
        }
        while let Token::Start { name, empty } = p.next(names)? {
            p.no_text()?;
            p.in_difference = name == difference || name == set;
            if name == full || name == dataset || p.in_difference {
                head.is_difference = p.in_difference;
                let mut node = p.node(name, empty, 1, names)?;
                if let Id::Iri(i, s @ Spelling::Id) = &mut node.id {
                    i.insert(0, '#');
                    *s = Spelling::AboutFragment;
                }
                head.header = Some(node);
                break;
            }
            p.skip(empty, names)?;
        }
        Ok(())
    })?;
    head.names = names;
    Ok(head)
}

/// Reads all objects. The header, which [`head`] has read, is left out.
pub(crate) fn objects(
    file: &str,
    input: &mut dyn BufRead,
    aliases: &[(String, String)],
    fill: &mut Fill<'_>,
) -> Result<(), ReadError> {
    let mut names = std::mem::take(&mut fill.names);
    let mut header = fill.header_class.filter(|_| fill.has_header);
    with_parser(file, input, aliases, &mut names, |p, names| {
        if !p.ends {
            p.objects(&mut header, names, fill)?;
        }
        p.no_text()?;
        match p.next(names)? {
            Token::Eof => p.no_text(),
            _ => Err(p.error("a second root element")),
        }
    })
}

/// Reads the statements of a difference: the last call of [`Fill::swap`] is undone at the end.
pub(crate) fn difference(
    file: &str,
    input: &mut dyn BufRead,
    aliases: &[(String, String)],
    fill: &mut Fill<'_>,
) -> Result<(), ReadError> {
    let mut names = std::mem::take(&mut fill.names);
    let header = fill.header_class;
    let of = |names: &mut Names, n: &str| [DM, DCATCIM].map(|ns| names.add(&format!("{ns}{n}")));
    // the vocabulary of the Network Codes and its example do not agree on the plural
    let forward = [
        of(&mut names, "forwardDifferences"),
        of(&mut names, "forwardDifference"),
    ];
    let reverse = [
        of(&mut names, "reverseDifferences"),
        of(&mut names, "reverseDifference"),
    ];
    let conditions = of(&mut names, "preconditions");
    let mut read = false;
    with_parser(file, input, aliases, &mut names, |p, names| {
        while let Token::Start { name, empty } = p.next(names)? {
            p.no_text()?;
            if header != Some(name) {
                return Err(p.error("a difference model has an object outside its differences"));
            }
            if std::mem::replace(&mut read, true) {
                return Err(p.error("a file can have only one difference model"));
            }
            if empty {
                continue;
            }
            while let Token::Start { name, empty } = p.next(names)? {
                p.no_text()?;
                for (i, line) in p.replaced.drain(..) {
                    fill.alias(i, line)?;
                }
                let removes = reverse.as_flattened().contains(&name);
                if removes || forward.as_flattened().contains(&name) {
                    if removes {
                        fill.swap();
                    }
                    if !empty {
                        p.objects(&mut None, names, fill)?;
                    }
                    if removes {
                        fill.swap();
                    }
                } else if conditions.contains(&name) && !empty {
                    if let Token::Start { .. } = p.next(names)? {
                        return Err(p.error("preconditions of a difference are not supported"));
                    }
                } else {
                    p.skip(empty, names)?;
                }
                p.text.clear();
            }
        }
        match p.next(names)? {
            Token::Eof => p.no_text(),
            _ => Err(p.error("a second root element")),
        }
    })
}

impl Parser<'_> {
    /// Reads objects up to the end tag of what holds them.
    fn objects(
        &mut self,
        header: &mut Option<Name>,
        names: &mut Names,
        fill: &mut Fill<'_>,
    ) -> Result<(), ReadError> {
        let p = self;
        // `fill` needs the names too: they are lent to it for each call
        let lend = |names: &mut Names, fill: &mut Fill<'_>| std::mem::swap(names, &mut fill.names);
        loop {
            let Token::Start { name, empty } = p.next(names)? else {
                return Ok(());
            };
            p.no_text()?;
            let line = p.line();
            for (i, line) in p.replaced.drain(..) {
                fill.alias(i, line)?;
            }
            if *header == Some(name) {
                *header = None;
                p.node(name, empty, 1, names)?;
                continue;
            }
            if name == p.description {
                let node = p.node(name, empty, 1, names)?;
                lend(names, fill);
                fill.node(&node)?;
                lend(names, fill);
                continue;
            }
            let attributes = p.attribute_properties(line);
            lend(names, fill);
            let place = fill.object(Some(name), &p.attributes.id, line)?;
            fill.properties(place, &attributes)?;
            lend(names, fill);
            loop {
                if empty {
                    break;
                }
                let Token::Start { name, empty } = p.next(names)? else {
                    break;
                };
                p.no_text()?;
                let line = p.line();
                let content = p.property(empty, 1, names)?;
                lend(names, fill);
                match &content {
                    Content::Reference => {
                        fill.reference(place, name, &p.attributes.resource, line)?
                    }
                    Content::Text => {
                        let a = &p.attributes;
                        fill.text(
                            place,
                            name,
                            &p.text,
                            a.datatype.as_deref(),
                            a.language.as_deref(),
                            line,
                        )?;
                        p.text.clear();
                    }
                    Content::Local(l) => fill.local_reference(place, name, l, line)?,
                    Content::Node(n) => fill.nested(place, name, n, line)?,
                    Content::Skipped => {}
                }
                lend(names, fill);
            }
            p.no_text()?;
        }
    }
}
