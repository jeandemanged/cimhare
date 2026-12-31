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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::COPIES;
    use crate::{Answer, Cell, QueryOptions, run};
    use cimhare_io::{Input, ReadOptions, read};
    use cimhare_meta::{Registry, Source};
    use cimhare_store::Dataset;

    /// A model with `n` lines, and two pins at each.
    fn dataset(n: usize) -> Dataset {
        let mut r = Registry::new();
        let data = include_str!("../../../tests/data/rdfs/new-eq.rdf");
        let source = Source::Bytes {
            name: "eq".into(),
            data: data.into(),
        };
        r.load("test", &[source]).unwrap();
        let all = (0..n).map(|i| {
            format!(
                r##"<c:Line rdf:ID="_{i}"><c:Thing.name>n{i}</c:Thing.name></c:Line>
                <c:Pin rdf:ID="_a{i}"><c:Pin.Line rdf:resource="#_{i}"/></c:Pin>
                <c:Pin rdf:ID="_b{i}"><c:Pin.Line rdf:resource="#_{i}"/></c:Pin>"##
            )
        });
        let all: String = all.collect();
        let data = format!(
            r##"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#" xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#">
            <md:FullModel rdf:about="urn:uuid:a"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile></md:FullModel>{all}</rdf:RDF>"##
        );
        let input = Input::Bytes {
            name: "a".into(),
            data: data.into_bytes(),
        };
        read(&r, &[input], &ReadOptions::default()).unwrap().dataset
    }

    /// The copies of terms that a query makes are its work, and the same on each machine. They have to grow with the
    /// size, not with its square.
    #[test]
    fn joins_are_look_ups() {
        let two = "?l a ex:Line . ?p a ex:Pin ; ex:Pin.Line ?l . ?q a ex:Pin ; ex:Pin.Line ?l";
        let min = "{ SELECT ?p (MIN(?x) AS ?l) { ?p ex:Pin.Line ?x } GROUP BY ?p }";
        let maybe = "?p a ex:Pin OPTIONAL { ?p ex:Pin.Line ?l } OPTIONAL { ?l ex:Thing.name ?n }";
        let value = "?a ex:Thing.name ?n FILTER EXISTS { ?b ex:Thing.name ?n }";
        let (small, large) = (dataset(100), dataset(400));
        for (pattern, rows) in [
            (two.to_owned(), 4),
            (format!("GRAPH ?g {{ {two} }}"), 4),
            (format!("{min} ?l ex:Thing.name ?n"), 2),
            (format!("GRAPH ?g {{ {min} ?l ex:Thing.name ?n }}"), 2),
            (maybe.to_owned(), 2),
            (value.to_owned(), 1),
            (format!("GRAPH ?g {{ {value} }}"), 1),
        ] {
            let q = format!("SELECT (COUNT(*) AS ?n) {{ {pattern} }}");
            let work = |ds: &Dataset, n: i64| {
                let before = COPIES.get();
                let out = run(ds, &q, &QueryOptions::default()).unwrap();
                let Answer::Rows(found) = out.answer else {
                    return 0;
                };
                assert_eq!(
                    found.iter().next(),
                    Some(&[Some(Cell::Integer(n))][..]),
                    "{q}"
                );
                COPIES.get().wrapping_sub(before)
            };
            let (a, b) = (work(&small, 100 * rows), work(&large, 400 * rows));
            // four times the size: a square would be 16 times the work
            assert!(a > 0 && b < 6 * a, "{q}: {a} and {b} copies");
        }
    }

    /// The work for one line does not grow with the others, also not if the `OPTIONAL` has a class.
    #[test]
    fn optional_is_a_look_up() {
        let (small, large) = (dataset(100), dataset(400));
        let pins = "?p a ex:Pin ; ex:Pin.Line ?l ; ex:Pin.Line ?k ; a ?c";
        for q in [
            format!("OPTIONAL {{ {pins} }}"),
            format!("OPTIONAL {{ GRAPH ?g {{ {pins} }} }}"),
        ] {
            let q = format!("SELECT * {{ VALUES ?l {{ <#_7> <#_8> }} ?l a ex:Line {q} }}");
            let work = |ds: &Dataset| {
                let before = COPIES.get();
                let out = run(ds, &q, &QueryOptions::default()).unwrap();
                let Answer::Rows(found) = out.answer else {
                    panic!("{q}");
                };
                assert_eq!(found.iter().count(), 4, "{q}");
                COPIES.get().wrapping_sub(before)
            };
            let (a, b) = (work(&small), work(&large));
            assert!(a > 0 && b < 2 * a, "{q}: {a} and {b} copies");
        }
    }

    /// The same work, wherever the query has its `OPTIONAL`.
    #[test]
    fn order_does_not_matter() {
        let ds = dataset(100);
        let line = "?l a ex:Line ; ex:Thing.name ?n . ";
        let maybe = "OPTIONAL { ?l ex:Line.r ?r } OPTIONAL { ?l ex:Thing.name ?m } ";
        let values = "VALUES ?n { 'n7' } ";
        let pins = "?p a ex:Pin ; ex:Pin.Line ?l . ";
        let work = |parts: [&str; 4]| {
            let q = format!("SELECT * {{ {} }}", parts.concat());
            let before = COPIES.get();
            let out = run(&ds, &q, &QueryOptions::default()).unwrap();
            let Answer::Rows(found) = out.answer else {
                panic!("{q}");
            };
            assert_eq!(found.iter().count(), 2, "{q}");
            COPIES.get().wrapping_sub(before)
        };
        let best = work([values, line, pins, maybe]);
        assert!(best > 0);
        for parts in [
            [line, maybe, values, pins],
            [line, maybe, pins, values],
            [line, values, maybe, pins],
            [line, pins, maybe, values],
            [values, line, maybe, pins],
        ] {
            assert_eq!(work(parts), best, "{parts:?}");
        }
    }
}
