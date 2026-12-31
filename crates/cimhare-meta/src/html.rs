// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Descriptions are HTML. Those that ENTSO-E publishes come from a tool that also writes namespaces into the tags.

use std::fmt::Write;

/// Other names in angle brackets are text: `<md:Model.created>`. Also those of HTML that are ordinary words, such
/// as `<time>` or `<address>`: they are more likely to stand for a value.
const INLINE: [&str; 35] = [
    "a", "abbr", "acronym", "b", "bdi", "bdo", "big", "nobr", "rp", "rt", "ruby", "cite", "code",
    "del", "dfn", "em", "font", "i", "img", "ins", "kbd", "mark", "q", "s", "samp", "small",
    "span", "strike", "strong", "sub", "sup", "tt", "u", "var", "wbr",
];
/// These have lines of their own.
const BLOCKS: [&str; 35] = [
    "article",
    "aside",
    "figcaption",
    "figure",
    "hgroup",
    "blockquote",
    "br",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "div",
    "dl",
    "dt",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "li",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];
/// Attributes that need no value.
const FLAGS: [&str; 6] = [
    "border", "compact", "hidden", "noshade", "nowrap", "reversed",
];

/// Whether an element of HTML has lines of its own.
#[doc(hidden)]
pub fn is_block(name: &str) -> bool {
    BLOCKS.contains(&name)
}

struct Tag<'s> {
    /// In lower case.
    name: String,
    is_end: bool,
    /// As they are, with their quotes; empty if without value.
    attributes: Vec<(&'s str, &'s str)>,
    /// Whether it ends with `/>`.
    is_closed: bool,
    len: usize,
}
impl<'s> Tag<'s> {
    /// The tag at the start of a text. `<b and c>` is none: attributes need values, except [`FLAGS`].
    fn at(s: &'s str) -> Option<Tag<'s>> {
        let inner = s.strip_prefix('<')?;
        let (is_end, inner) = match inner.strip_prefix('/') {
            Some(inner) => (true, inner),
            None => (false, inner),
        };
        let end = inner.find(|c: char| !c.is_ascii_alphanumeric())?;
        let (name, mut rest) = inner.split_at(end);
        let name = name.to_ascii_lowercase();
        if !INLINE.contains(&name.as_str()) && !BLOCKS.contains(&name.as_str()) {
            return None;
        }
        let mut attributes = vec![];
        let is_closed = loop {
            let next = rest.trim_start();
            if let Some(after) = next.strip_prefix('>') {
                rest = after;
                break false;
            }
            if let Some(after) = next.strip_prefix("/>") {
                rest = after;
                break true;
            }
            if is_end || next.len() == rest.len() {
                return None;
            }
            let is_name = |c: char| c.is_ascii_alphanumeric() || "-_.:".contains(c);
            let (name, after) = next.split_at(next.find(|c| !is_name(c))?);
            if name.is_empty() {
                return None;
            }
            let Some(value) = after.trim_start().strip_prefix('=') else {
                if !FLAGS.contains(&name.to_ascii_lowercase().as_str()) {
                    return None;
                }
                attributes.push((name, ""));
                rest = after;
                continue;
            };
            let value = value.trim_start();
            let len = match value.chars().next()? {
                q @ ('"' | '\'') => value[1..].find(q)? + 2,
                _ => value.find(|c: char| c.is_whitespace() || "<>\"'".contains(c))?,
            };
            if len == 0 {
                return None;
            }
            attributes.push((name, &value[..len]));
            rest = &value[len..];
        };
        Some(Tag {
            name,
            is_end,
            attributes,
            is_closed,
            len: s.len() - rest.len(),
        })
    }
    /// The text of an attribute.
    fn value(&self, name: &str) -> Option<String> {
        let mut all = self.attributes.iter();
        let (_, v) = all.find(|a| a.0.eq_ignore_ascii_case(name))?;
        Some(decode(v.trim_matches(['"', '\''])))
    }
}
/// The length of the comment at the start of a text.
fn comment(s: &str) -> Option<usize> {
    Some(s.strip_prefix("<!--")?.find("-->")? + 7)
}

/// The HTML without namespaces in its tags, and with characters that are not part of it escaped.
pub(crate) fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let len = if let Some(tag) = Tag::at(rest) {
            // on one line, for those who go through the lines
            out.push_str(if tag.is_end { "</" } else { "<" });
            out.push_str(&tag.name);
            let all = tag.attributes.iter();
            for (name, value) in all.filter(|a| !a.0.starts_with("xmlns")) {
                let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
                let _ = write!(out, " {name}");
                if !value.is_empty() {
                    let _ = write!(out, "={}", escape_and(&value));
                }
            }
            out.push_str(if tag.is_closed { "/>" } else { ">" });
            tag.len
        } else if let Some(len) = comment(rest) {
            len
        } else if let Some(len) = entity(rest) {
            out.push_str(&rest[..len]);
            len
        } else {
            match c {
                '<' => out.push_str("&lt;"),
                '&' => out.push_str("&amp;"),
                c => out.push(c),
            }
            c.len_utf8()
        };
        rest = &rest[len..];
    }
    out
}
/// With each `&` escaped that starts no entity.
fn escape_and(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (at, c) in s.char_indices() {
        match c {
            '&' if entity(&s[at..]).is_none() => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
    out
}

/// HTML as plain text, for places that do not show HTML. `E<sub>SC</sub>` becomes `E_SC`, `m<sup>2</sup>` becomes
/// `m^2`, `2<sup>n+1</sup>` becomes `2^(n+1)`, lists have a dash or a number, and links have their address behind them.
pub fn plain_text(s: &str) -> String {
    if !s.contains(['<', '&']) {
        return s.to_owned();
    }
    let mut out = Text::default();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if let Some(tag) = Tag::at(rest) {
            out.tag(&tag);
            rest = &rest[tag.len..];
        } else if let Some(len) = comment(rest) {
            rest = &rest[len..];
        } else if let Some((c, len)) = character(rest) {
            out.push(c);
            rest = &rest[len..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    let text = out.with_marks();
    let mut lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    lines.join("\n").trim().to_owned()
}
#[derive(Default)]
struct Text {
    text: String,
    /// The lists around, with the number of the last item if they have numbers.
    lists: Vec<Option<u32>>,
    /// The `sub` and `sup` around, as `_` and `^`, with where their text starts if it has.
    open: Vec<(char, Option<usize>)>,
    /// Those that have ended.
    indexes: Vec<Index>,
    /// Whether a tag has ended the line, so that the end in the source is not another one.
    is_ended: bool,
    /// Where the text of an item starts.
    item: usize,
    /// The address of a link, and where its text starts.
    link: Option<(String, usize)>,
}
/// An index or exponent in the text.
struct Index {
    mark: char,
    start: usize,
    end: usize,
}
impl Text {
    fn push(&mut self, c: char) {
        if std::mem::take(&mut self.is_ended) && c.is_whitespace() {
            self.is_ended = c != '\n';
            return;
        }
        if !c.is_whitespace() {
            for (_, start) in &mut self.open {
                start.get_or_insert(self.text.len());
            }
        }
        self.text.push(c);
    }
    fn tag(&mut self, tag: &Tag<'_>) {
        let name = tag.name.as_str();
        if matches!(name, "td" | "th") {
            // the cells of a row are on one line
            let is_first = self.text.is_empty() || self.text.ends_with('\n');
            if !tag.is_end && !is_first {
                self.text.push_str(" | ");
            }
            self.is_ended = false;
            return;
        }
        if is_block(name) {
            self.is_ended = true;
            // a paragraph in an item starts behind its mark
            let is_item = matches!(name, "li" | "tr") || tag.is_end;
            if is_item || self.item == 0 || self.text.len() != self.item {
                self.new_line();
            }
        }
        match (name, tag.is_end) {
            ("sub", false) if !tag.is_closed => self.open.push(('_', None)),
            ("sup", false) if !tag.is_closed => self.open.push(('^', None)),
            ("sub" | "sup", true) => self.end_index(),
            ("ol", false) => self.lists.push(Some(0)),
            ("ul", false) => self.lists.push(None),
            ("ol" | "ul", true) => {
                self.lists.pop();
            }
            ("li", false) => {
                match self.lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        let _ = write!(self.text, "{n}. ");
                    }
                    _ => self.text.push_str("- "),
                }
                self.item = self.text.len();
            }
            ("a", false) => self.link = tag.value("href").map(|h| (h, self.text.len())),
            ("a", true) => {
                if let Some((address, start)) = self.link.take() {
                    let short = address.split_once("://").map_or(&*address, |a| a.1);
                    let short = short.trim_end_matches('/');
                    let text = self.text.get(start..).unwrap_or_default();
                    // not a place in a page that is not there
                    if !address.starts_with('#') && !short.is_empty() && !text.contains(short) {
                        let _ = write!(self.text, " ({address})");
                    }
                }
            }
            _ => {}
        }
    }
    fn end_index(&mut self) {
        let Some((mark, Some(start))) = self.open.pop() else {
            return;
        };
        let end = self.text.trim_end().len();
        match self.indexes.last_mut() {
            // one index can be in several parts
            Some(last) if last.mark == mark && last.end == start => last.end = end,
            _ => self.indexes.push(Index { mark, start, end }),
        }
    }
    /// The text with `_` and `^`, and with parentheses where it is not clear otherwise what belongs to them.
    fn with_marks(mut self) -> String {
        while !self.open.is_empty() {
            self.end_index();
        }
        let text = &self.text;
        // where, ends first, outer ones first, what
        let mut marks = vec![];
        for i in &self.indexes {
            let before = text[..i.start].chars().next_back();
            if before.is_none_or(char::is_whitespace) || i.start >= i.end {
                continue;
            }
            let inner = &text[i.start..i.end];
            let is_part = |c: char| c.is_whitespace() || "+-−–*/·×=<>".contains(c);
            let is_several = inner.chars().nth(1).is_some()
                && (inner.contains(is_part)
                    || (self.indexes.iter()).any(|x| i.start < x.start && x.end <= i.end));
            // `10^3` before a `5`
            let goes_on = i.mark == '^'
                && inner.ends_with(char::is_alphanumeric)
                && text[i.end..].starts_with(char::is_alphanumeric)
                && !self.indexes.iter().any(|x| x.start == i.end);
            let has_parentheses = inner.starts_with('(') && inner.ends_with(')');
            let is_group = (is_several || goes_on) && !has_parentheses;
            let mark = String::from(i.mark) + if is_group { "(" } else { "" };
            marks.push((i.start, true, usize::MAX - i.end, mark));
            if is_group {
                marks.push((i.end, false, 0, ")".to_owned()));
            }
        }
        marks.sort();
        let mut out = String::with_capacity(text.len() + 2 * marks.len());
        let mut done = 0;
        for (at, _, _, mark) in marks {
            out.push_str(&text[done..at]);
            out.push_str(&mark);
            done = at;
        }
        out.push_str(&text[done..]);
        out
    }
    fn new_line(&mut self) {
        let line = self.text.trim_end_matches([' ', '\t']).len();
        self.text.truncate(line);
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.text.push('\n');
        }
    }
}

/// The length of the entity at the start of a text. Any name: a browser shows one that it does not know as it is.
fn entity(s: &str) -> Option<usize> {
    let inner = s.strip_prefix('&')?;
    let inner = &inner[..inner.find(';')?];
    let is_name = inner.starts_with(|c: char| c.is_ascii_alphabetic())
        && inner.chars().all(|c| c.is_ascii_alphanumeric());
    (is_name || character(s).is_some()).then_some(inner.len() + 2)
}
/// The character of the entity at the start of a text, and its length.
fn character(s: &str) -> Option<(char, usize)> {
    let inner = s.strip_prefix('&')?;
    let inner = &inner[..inner.find(';')?];
    let c = match inner.strip_prefix('#') {
        Some(n) => {
            let n = match n.strip_prefix(['x', 'X']) {
                Some(n) => u32::from_str_radix(n, 16),
                None => n.parse(),
            };
            match char::from_u32(n.ok()?)? {
                c @ ('\t' | '\n' | '\r') => c,
                // as HTML has it for 0; source code cannot have the others either
                c if c.is_control() => char::REPLACEMENT_CHARACTER,
                c => c,
            }
        }
        None => NAMES.iter().find(|n| n.0 == inner)?.1,
    };
    Some((c, inner.len() + 2))
}
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let (c, len) = character(rest).unwrap_or((c, c.len_utf8()));
        out.push(c);
        rest = &rest[len..];
    }
    out
}
/// Those that technical texts have. HTML has two thousand; others stay as they are.
#[rustfmt::skip]
const NAMES: &[(&str, char)] = &[
    ("lt", '<'), ("gt", '>'), ("amp", '&'), ("quot", '"'), ("apos", '\''), ("nbsp", ' '),
    ("deg", '°'), ("plusmn", '±'), ("times", '×'), ("divide", '÷'), ("middot", '·'), ("sdot", '⋅'), ("micro", 'µ'),
    ("sup1", '¹'), ("sup2", '²'), ("sup3", '³'), ("frac12", '½'), ("frac14", '¼'), ("frac34", '¾'), ("permil", '‰'),
    ("le", '≤'), ("ge", '≥'), ("ne", '≠'), ("asymp", '≈'), ("equiv", '≡'), ("prop", '∝'), ("minus", '−'),
    ("infin", '∞'), ("radic", '√'), ("sum", '∑'), ("prod", '∏'), ("int", '∫'), ("part", '∂'), ("ang", '∠'),
    ("isin", '∈'), ("notin", '∉'), ("cap", '∩'), ("cup", '∪'), ("sub", '⊂'), ("empty", '∅'), ("forall", '∀'),
    ("exist", '∃'), ("and", '∧'), ("or", '∨'), ("not", '¬'), ("prime", '′'), ("Prime", '″'),
    ("larr", '←'), ("uarr", '↑'), ("rarr", '→'), ("darr", '↓'), ("harr", '↔'), ("rArr", '⇒'), ("hArr", '⇔'),
    ("ndash", '–'), ("mdash", '—'), ("lsquo", '‘'), ("rsquo", '’'), ("ldquo", '“'), ("rdquo", '”'), ("laquo", '«'),
    ("raquo", '»'), ("hellip", '…'), ("bull", '•'), ("sect", '§'), ("para", '¶'), ("copy", '©'), ("reg", '®'),
    ("trade", '™'), ("euro", '€'), ("pound", '£'), ("Oslash", 'Ø'), ("oslash", 'ø'), ("szlig", 'ß'),
    ("auml", 'ä'), ("ouml", 'ö'), ("uuml", 'ü'), ("Auml", 'Ä'), ("Ouml", 'Ö'), ("Uuml", 'Ü'), ("agrave", 'à'),
    ("aacute", 'á'), ("acirc", 'â'), ("ccedil", 'ç'), ("egrave", 'è'), ("eacute", 'é'), ("ecirc", 'ê'),
    ("alpha", 'α'), ("beta", 'β'), ("gamma", 'γ'), ("delta", 'δ'), ("epsilon", 'ε'), ("zeta", 'ζ'), ("eta", 'η'),
    ("theta", 'θ'), ("iota", 'ι'), ("kappa", 'κ'), ("lambda", 'λ'), ("mu", 'μ'), ("nu", 'ν'), ("xi", 'ξ'),
    ("pi", 'π'), ("rho", 'ρ'), ("sigma", 'σ'), ("tau", 'τ'), ("phi", 'φ'), ("chi", 'χ'), ("psi", 'ψ'),
    ("omega", 'ω'), ("Gamma", 'Γ'), ("Delta", 'Δ'), ("Theta", 'Θ'), ("Lambda", 'Λ'), ("Pi", 'Π'),
    ("Sigma", 'Σ'), ("Phi", 'Φ'), ("Psi", 'Ψ'), ("Omega", 'Ω'),
];

#[cfg(test)]
mod tests {
    use super::{clean, plain_text};

    #[test]
    fn texts() {
        for (html, text) in [
            ("as it is,  with spaces ", "as it is,  with spaces "),
            ("if a < b & c > d", "if a < b & c > d"),
            ("(<i>E</i><i><sub>SC</sub></i>) (&gt; 0)", "(E_SC) (> 0)"),
            ("T<sub>A</sub><sub>B</sub> in m<sup>2</sup>", "T_AB in m^2"),
            ("a<b> </b>model<sub> </sub>of", "a model of"),
            (
                "<b xmlns:x=\"http://x#\">Note:</b> &#215;&#xe9;&unknown;",
                "Note: ×é&unknown;",
            ),
            (
                "<md:Model.created>2014</md:Model.created>",
                "<md:Model.created>2014</md:Model.created>",
            ),
            (
                "Two:\n<ol>\n\t<li>one</li>\n\t<li>two</li>\n</ol>\n\n\n<ul><li>x<li>y</ul>end",
                "Two:\n1. one\n2. two\n\n- x\n- y\nend",
            ),
            (
                "<ul>\n<li>a\n<ol><li>b</li></ol></li><li>c</li></ul>",
                "- a\n1. b\n- c",
            ),
            ("a<br/>b<", "a\nb<"),
            (
                "x<sub>i</sub><sup>2</sup> m<sup>2</sup><sub>x</sub>",
                "x_i^2 m^2_x",
            ),
            (
                "2<sup>n+1</sup> 10<sup>3</sup>5 10<sup>3</sup> x<sup>(a+b)</sup>c",
                "2^(n+1) 10^(3)5 10^3 x^(a+b)c",
            ),
            (
                "e<sup>-sT<sub>1</sub></sup>x<sub>i</sub>y A<sup>+</sup> <sup>a b</sup>",
                "e^(-sT_1)x_iy A^+ a b",
            ),
            ("a<sup>b<sub>1</sub></sup> c<sup>2", "a^(b_1) c^2"),
            (
                "<ol compact><li>a</li></ol><time> <address>",
                "1. a\n<time> <address>",
            ),
            ("if i <b and c> d", "if i <b and c> d"),
            (
                "20 &deg;C &le; &Omega;&#0;&#7;",
                "20 °C ≤ Ω\u{fffd}\u{fffd}",
            ),
            (
                "<ul><li><p>one</p></li><li><p>two</p></li><li></li><li>x</li></ul>",
                "- one\n- two\n-\n- x",
            ),
            (
                "<table><tr><th>a</th><th>b</th></tr>\n<tr><td>1</td><td><code>2</code></td></tr></table>c",
                "a | b\n1 | 2\nc",
            ),
            (
                "See <a href=\"http://x/s?a=1&amp;b=2\">the guide</a>.",
                "See the guide (http://x/s?a=1&b=2).",
            ),
            (
                "<a href=\"http://x.org/\"><u>x.org</u></a> <a href='#p'>p</a>",
                "x.org p",
            ),
            ("a<!-- <b> -->b", "ab"),
        ] {
            assert_eq!(plain_text(html), text, "{html}");
            // the same after cleaning
            assert_eq!(plain_text(&clean(html)).trim(), text.trim(), "{html}");
        }
    }

    #[test]
    fn cleaned() {
        for (html, cleaned) in [
            (
                "a > b (<0) & c&d &lt; &#215;&deg;",
                "a > b (&lt;0) &amp; c&amp;d &lt; &#215;&deg;",
            ),
            ("if i <b and c> d", "if i &lt;b and c> d"),
            (
                "<ol compact><li>a</li></ol><td NOWRAP width = 1 >x",
                "<ol compact><li>a</li></ol><td NOWRAP width=1>x",
            ),
            (
                "<acronym title=\"x\">CIM</acronym><figure>f</figure>",
                "<acronym title=\"x\">CIM</acronym><figure>f</figure>",
            ),
            (
                "<a\n  href=\"http://x\"\n>E</a >",
                "<a href=\"http://x\">E</a>",
            ),
            (
                "<TABLE border=1><tr><td>x</td></tr></TABLE><!-- y -->",
                "<table border=1><tr><td>x</td></tr></table>",
            ),
            (
                "<a href=\"http://x?a=1&b=2\" xmlns:x=\"http://x#\" xmlns='y'>E</a><br/>",
                "<a href=\"http://x?a=1&amp;b=2\">E</a><br/>",
            ),
            (
                "<i xmlns:x=\"http://x#\" class=\"c\"><sub>SC</sub></i>",
                "<i class=\"c\"><sub>SC</sub></i>",
            ),
            (
                "<md:Model.created>1</md:Model.created>",
                "&lt;md:Model.created>1&lt;/md:Model.created>",
            ),
            ("<i xmlns", "&lt;i xmlns"),
        ] {
            assert_eq!(clean(html), cleaned, "{html}");
            assert_eq!(clean(cleaned), cleaned);
        }
    }
}
