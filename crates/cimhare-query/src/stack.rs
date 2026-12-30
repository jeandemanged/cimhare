// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Long queries.
//!
//! The parser and the evaluator call themselves for each part of a query inside another one, and
//! `a || b || c || …` is nested as deep as it is long. A stack that is too small would end the whole process,
//! so queries run on a thread with a large one, and those that could still be too much are refused.

use crate::QueryError;
use rayon_core::{ThreadPool, ThreadPoolBuilder};
use std::sync::{Mutex, MutexGuard, PoisonError};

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

/// Threads that wait for the next query. Starting one takes longer than a small query, much longer if the machine is
/// busy. Each is a pool of its own, so that a query never waits for another one.
static IDLE: Mutex<Idle> = Mutex::new(Idle {
    process: 0,
    threads: vec![],
});
struct Idle {
    /// A process that was forked has none of the threads.
    process: u32,
    threads: Vec<ThreadPool>,
}
/// More end after their query.
const MOST_IDLE: usize = 16;

fn idle() -> MutexGuard<'static, Idle> {
    let mut idle = IDLE.lock().unwrap_or_else(PoisonError::into_inner);
    let process = std::process::id();
    if idle.process != process {
        idle.process = process;
        // to end them would be to wait for them
        std::mem::forget(std::mem::take(&mut idle.threads));
    }
    idle
}
/// Runs `f` on a thread with a large stack.
pub(crate) fn with<R: Send>(f: impl FnOnce() -> R + Send) -> Result<R, QueryError> {
    let waiting = idle().threads.pop();
    let thread = match waiting {
        Some(t) => t,
        None => ThreadPoolBuilder::new()
            .num_threads(1)
            .stack_size(STACK)
            .thread_name(|_| "cimhare-query".into())
            .build()
            .map_err(crate::failed)?,
    };
    // after a panic, the thread ends
    let result = thread.install(f);
    let mut idle = idle();
    if idle.threads.len() < MOST_IDLE {
        idle.threads.push(thread);
    }
    Ok(result)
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::with;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Barrier;

    #[test]
    fn threads() {
        // more at once than are kept, and none waits for another
        let all = Barrier::new(40);
        let own = std::thread::scope(|s| {
            let one = || with(|| all.wait().is_leader()).unwrap();
            let runs: Vec<_> = (0..40).map(|_| s.spawn(one)).collect();
            let leaders = runs.into_iter().filter_map(|r| r.join().ok());
            leaders.filter(|l| *l).count()
        });
        assert_eq!(own, 1);
        // a panic reaches the caller, and the next one runs
        let panic = catch_unwind(AssertUnwindSafe(|| with(|| panic!("boom"))));
        assert_eq!(panic.unwrap_err().downcast_ref(), Some(&"boom"));
        assert_eq!(with(|| 1).unwrap(), 1);
    }
}
