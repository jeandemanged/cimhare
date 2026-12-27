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
/// Opening brackets for the parser, which takes up to 8 KB of stack for one inside another.
const BRACKETS: usize = 50_000;
/// Characters of operators: up to 0.5 KB.
const OPERATORS: usize = 1_000_000;
/// Brackets after `!` inside one another. Each doubles the time of the parser.
const NEGATED: usize = 10;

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

/// What the parser can take. Counts all brackets, also those in texts and IRIs, and as if they were inside one
/// another: telling them apart is the work of the parser, and a mistake would end the process.
pub(crate) fn check(text: &str) -> Result<(), QueryError> {
    let count = |set: &[u8]| text.bytes().filter(|b| set.contains(b)).count();
    if count(b"({[") > BRACKETS || count(b"|&*/+-!^") > OPERATORS || negated(text) > NEGATED {
        return Err(too_large());
    }
    Ok(())
}
/// How deep brackets after `!` are inside one another.
fn negated(text: &str) -> usize {
    let (mut open, mut depth, mut most, mut last) = (vec![], 0_usize, 0, ' ');
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        match c {
            '(' => {
                let not = last == '!';
                open.push(not);
                depth += usize::from(not);
                most = most.max(depth);
            }
            ')' => depth -= usize::from(open.pop() == Some(true)),
            _ => {}
        }
        last = c;
    }
    most
}
