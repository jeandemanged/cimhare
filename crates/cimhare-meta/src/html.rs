// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Descriptions are HTML. Those that ENTSO-E publishes come from a tool that also writes namespaces into the tags.

use std::fmt::Write;

/// Other names in angle brackets are text: `<md:Model.created>`.
const TAGS: [&str; 16] = [
    "a", "b", "br", "div", "em", "font", "i", "li", "ol", "p", "span", "strong", "sub", "sup", "u",
    "ul",
];

/// The HTML without namespaces in its tags, and with characters that are not part of it escaped.
pub(crate) fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let len = if let Some((_, _, len)) = tag(rest) {
            let mut tag = String::new();
            add_tag(&rest[..len], &mut tag);
            let mut rest = tag.as_str();
            while let Some(at) = rest.find('&') {
                out.push_str(&rest[..at]);
                rest = &rest[at..];
                out.push_str(if entity(rest).is_some() { "&" } else { "&amp;" });
                rest = &rest[1..];
            }
            out.push_str(rest);
            len
        } else if let Some((_, len)) = entity(rest) {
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
/// A tag without the attributes for namespaces.
fn add_tag(tag: &str, out: &mut String) {
    let mut rest = tag;
    while let Some(at) = rest.find(" xmlns") {
        let (before, attribute) = rest.split_at(at);
        out.push_str(before);
        // `name="value"`
        let mut quotes = attribute.match_indices(['"', '\'']);
        let end = quotes.next().and_then(|(_, q)| quotes.find(|x| x.1 == q));
        let Some((end, _)) = end else {
            rest = attribute;
            break;
        };
        rest = &attribute[end + 1..];
    }
    out.push_str(rest);
}

/// HTML as plain text, for places that do not show HTML. `E<sub>SC</sub>` becomes `E_SC`, `m<sup>2</sup>` becomes `m^2`, and lists have a dash or a number.
pub fn plain_text(s: &str) -> String {
    if !s.contains(['<', '&']) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    // the lists around, with the number of the last item if they have numbers
    let mut lists: Vec<Option<u32>> = vec![];
    // before the next text, and where the last one of these ended
    let (mut mark, mut marked) = (None, None);
    // whether a tag has ended the line, so that the end in the source is not another one
    let mut is_ended = false;
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if let Some((name, is_end, len)) = tag(rest) {
            rest = &rest[len..];
            is_ended = matches!(name.as_str(), "ol" | "ul" | "li" | "br" | "p" | "div");
            if is_ended {
                new_line(&mut out);
            }
            match (name.as_str(), is_end) {
                ("sub", false) => mark = Some('_'),
                ("sup", false) => mark = Some('^'),
                ("sub" | "sup", true) => {
                    if mark.take().is_none() {
                        marked = Some(out.len());
                    }
                }
                ("ol", false) => lists.push(Some(0)),
                ("ul", false) => lists.push(None),
                ("ol" | "ul", true) => {
                    lists.pop();
                }
                ("li", false) => match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        let _ = write!(out, "{n}. ");
                    }
                    _ => out.push_str("- "),
                },
                _ => {}
            }
            continue;
        }
        let (c, len) = entity(rest).unwrap_or((c, c.len_utf8()));
        rest = &rest[len..];
        if std::mem::take(&mut is_ended) && c.is_whitespace() {
            is_ended = c != '\n';
            continue;
        }
        if !c.is_whitespace()
            && let Some(m) = mark.take()
            // one index can be in several parts
            && marked != Some(out.len())
            && out.ends_with(|c: char| !c.is_whitespace())
        {
            out.push(m);
        }
        out.push(c);
    }
    let mut lines: Vec<&str> = out.lines().map(str::trim).collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    lines.join("\n").trim().to_owned()
}
fn new_line(out: &mut String) {
    let line = out.trim_end_matches([' ', '\t']).len();
    out.truncate(line);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}
/// The name of the tag at the start of a text, whether it is an end, and its length.
fn tag(s: &str) -> Option<(String, bool, usize)> {
    let inner = s.strip_prefix('<')?;
    let end = inner
        .find(['<', '>'])
        .filter(|n| inner[*n..].starts_with('>'))?;
    let inner = &inner[..end];
    let name = inner.strip_prefix('/').unwrap_or(inner);
    let name = name.split([' ', '\t', '\n', '\r', '/']).next()?;
    let name = name.to_ascii_lowercase();
    let is_known = TAGS.contains(&name.as_str());
    is_known.then(|| (name, inner.starts_with('/'), end + 2))
}
/// The character of the entity at the start of a text, and its length.
fn entity(s: &str) -> Option<(char, usize)> {
    let inner = s.strip_prefix('&')?;
    let inner = &inner[..inner.find(';')?];
    let c = match inner {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        n => {
            let n = n.strip_prefix('#')?;
            let n = match n.strip_prefix(['x', 'X']) {
                Some(n) => u32::from_str_radix(n, 16),
                None => n.parse(),
            };
            char::from_u32(n.ok()?)?
        }
    };
    Some((c, inner.len() + 2))
}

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
                "a > b (<0) & c&d; &lt; &#215;",
                "a > b (&lt;0) &amp; c&amp;d; &lt; &#215;",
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
