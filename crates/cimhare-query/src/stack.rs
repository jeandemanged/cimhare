// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Long queries.
//!
//! The parser and the evaluator call themselves for each part of a query inside another one, and
//! `a || b || c || …` is nested as deep as it is long. A stack that is too small would end the whole process,
//! so queries run on a thread with a large one, and those that could still be too much are refused.

use crate::QueryError;

/// Only the part that is used takes memory.
const STACK: usize = 1 << 30;
/// Parts of a query that can be inside one another. More would also take the optimizer minutes, which the time
/// limit cannot stop.
pub(crate) const PARTS: usize = 30_000;
/// Operators for the parser; many have two characters.
const OPERATORS: usize = 100_000;
/// Brackets inside one another.
const NESTED: usize = 1_000;
/// Bytes of a query.
const LENGTH: usize = 1 << 24;

pub(crate) fn too_large() -> QueryError {
    QueryError::Unsupported(
        "a query this long or deeply nested; VALUES or IN take long lists".into(),
    )
}

/// Runs `f` on a thread with a large stack.
pub(crate) fn with<R: Send>(f: impl FnOnce() -> R + Send) -> Result<R, QueryError> {
    std::thread::scope(|s| {
        let thread = std::thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(s, f)
            .map_err(crate::failed)?;
        Ok(thread
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    })
}

/// What the parser can take.
pub(crate) fn check(text: &str) -> Result<(), QueryError> {
    let (mut depth, mut operators) = (0_usize, 0);
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let mut skip = c.len_utf8();
        match c {
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth = depth.saturating_sub(1),
            '|' | '&' | '*' | '/' | '+' | '-' | '!' | '^' => operators += 1,
            '#' => skip = rest.find(['\n', '\r']).unwrap_or(rest.len()),
            '<' => {
                // an IRI, or less than
                let end = rest[1..].find(|c: char| c == '>' || c == '<' || c <= ' ');
                if let Some(e) = end.filter(|e| rest.as_bytes()[e + 1] == b'>') {
                    skip = e + 2;
                }
            }
            '"' | '\'' => skip = string(rest, c),
            _ => {}
        }
        if depth > NESTED || operators > OPERATORS {
            return Err(too_large());
        }
        rest = &rest[skip..];
    }
    match text.len() > LENGTH {
        true => Err(too_large()),
        false => Ok(()),
    }
}
/// Length of the string at the start.
fn string(s: &str, quote: char) -> usize {
    let long = quote.to_string().repeat(3);
    let end = if s.starts_with(&long) {
        &long
    } else {
        &long[..1]
    };
    let mut at = end.len();
    while at < s.len() {
        if s[at..].starts_with(end) {
            return at + end.len();
        }
        let mut chars = s[at..].chars();
        if chars.next() == Some('\\') {
            chars.next();
        }
        at = s.len() - chars.as_str().len();
    }
    s.len()
}
