// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! The time limit of a query.
//!
//! The evaluator looks at its token only when it reads from the dataset. Joins, filters and groups of rows
//! that it has in memory can go on for hours after that, and it has no way to report an error from there.
//! But they copy terms, which are ours: so [`check`] runs there, and leaves the evaluation by unwinding.

use crate::QueryError;
use spareval::{CancellationToken, QueryEvaluationError};
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::mpsc;
use std::time::Duration;

thread_local! {
    static COPIES: Cell<u32> = const { Cell::new(0) };
    /// Of the query that runs on this thread.
    static TOKEN: RefCell<Option<CancellationToken>> = const { RefCell::new(None) };
}
/// What unwinds when the time is over.
struct Over;

/// To be called for each copy of a term.
#[inline]
pub(crate) fn check() {
    let n = COPIES.get().wrapping_add(1);
    COPIES.set(n);
    if n.is_multiple_of(4096) {
        look();
    }
}
#[cold]
fn look() {
    let over = TOKEN.with_borrow(|t| t.as_ref().is_some_and(CancellationToken::is_cancelled));
    if over && !std::thread::panicking() {
        // without the message of a panic
        resume_unwind(Box::new(Over));
    }
}

/// Takes the token away again, also after a panic.
struct Running;
impl Drop for Running {
    fn drop(&mut self) {
        TOKEN.set(None);
    }
}

/// Runs `f` with a token that is cancelled when the time is over.
pub(crate) fn within<R>(
    timeout: Option<Duration>,
    f: impl FnOnce(CancellationToken) -> Result<R, QueryEvaluationError>,
) -> Result<R, QueryError> {
    let token = CancellationToken::new();
    let Some(limit) = timeout else {
        return f(token).map_err(crate::failed);
    };
    let result = std::thread::scope(|s| {
        // dropped at the end: that wakes the thread
        let (_done, wait) = mpsc::channel::<()>();
        let clock = token.clone();
        s.spawn(move || {
            if wait.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                clock.cancel();
            }
        });
        TOKEN.set(Some(token.clone()));
        let _running = Running;
        // nothing that `f` leaves half done is used again: the view belongs to the query
        let result = catch_unwind(AssertUnwindSafe(|| f(token.clone())));
        // the evaluator takes any error inside EXISTS for a match, also that the time is over
        match result {
            Ok(Ok(_)) if token.is_cancelled() => Ok(Err(QueryEvaluationError::Cancelled)),
            r => r,
        }
    });
    match result {
        Ok(Ok(r)) => Ok(r),
        Ok(Err(QueryEvaluationError::Cancelled)) => Err(QueryError::Timeout(limit)),
        Ok(Err(e)) => Err(crate::failed(e)),
        Err(panic) if panic.is::<Over>() => Err(QueryError::Timeout(limit)),
        Err(panic) => resume_unwind(panic),
    }
}
