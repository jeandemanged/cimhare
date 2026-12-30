// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! SPARQL queries.

use crate::support::*;
use crate::*;
use cimhare::query::{self, Answer, Cell, Graphs, QueryError, QueryOptions, Rows, Values};
use cimhare::store::Dataset;
use std::time::Duration;

/// Options of `cimhare_query`. All zero is the default.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_query_options {
    /// Only what these instances say; NULL means all.
    pub instances: *const u32,
    /// Number of `instances`.
    pub instance_count: usize,
    /// Longest time in seconds; 0 means no limit.
    pub timeout: f64,
    /// All values are `xsd:string`, for queries written for stores that do not know the profiles.
    pub text_values: bool,
    /// Named graphs are the files, with names such as `file:EQ.xml`, and not the models, see
    /// `cimhare_instance_graph_name`.
    pub graphs_of_files: bool,
}
/// 0 means no limit.
pub(crate) fn time_limit(seconds: f64) -> Result<Option<Duration>, crate::support::Failure> {
    if seconds == 0.0 {
        return Ok(None);
    }
    let limit = Duration::try_from_secs_f64(seconds);
    Ok(Some(
        limit.map_err(|e| argument(&format!("the timeout: {e}")))?,
    ))
}
/// Result of a query. Complete: it does not depend on later changes, except that its objects are ids.
pub struct cimhare_result {
    answer: Option<bool>,
    names: Vec<String>,
    warnings: Vec<String>,
    row_count: usize,
    columns: Vec<Cells>,
}
struct Cells {
    kinds: Vec<u8>,
    values: Vec<i64>,
    offsets: Vec<i64>,
    text: Vec<u8>,
}
/// What `cimhare_result_describe` gives. The pointers are valid as long as those of other results of
/// calls.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_result_info {
    /// Names of the variables, one per column, without `?`.
    pub names: cimhare_strs,
    /// Parts of the query that are valid but probably do not mean what they should.
    pub warnings: cimhare_strs,
    /// Number of rows.
    pub row_count: usize,
    /// Whether the query was an `ASK`. Then there are no columns.
    pub is_answer: bool,
    /// The answer of an `ASK`.
    pub answer: bool,
}
/// Values of one variable. The arrays belong to the result.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_result_values {
    /// A `cimhare_type` per row: `NONE`, `FLOAT`, `INTEGER`, `BOOLEAN`, `TEXT`, `ENUMERATION`, `OBJECT` or
    /// `IRI`.
    pub kinds: *const u8,
    /// Per row: the integer, 0 or 1 for a Boolean, the bits of the `double` for a Float, the id of an
    /// object, or of a literal for `ENUMERATION`. For `TEXT`, the number of bytes of the text; the language follows it, if there is one.
    pub values: *const i64,
    /// Text of row `i`: `text[offsets[i]]` up to `text[offsets[i + 1]]`.
    pub offsets: *const i64,
    /// See `offsets`.
    pub text: *const c_char,
}

impl From<QueryError> for Failure {
    fn from(e: QueryError) -> Self {
        let status = match e {
            QueryError::Timeout(_) => cimhare_status::ErrorTimeout,
            _ => cimhare_status::ErrorQuery,
        };
        Failure {
            status,
            message: e.to_string(),
        }
    }
}
impl Cells {
    fn new(ds: &Dataset, rows: &Rows, column: usize) -> Self {
        let mut c = Cells {
            kinds: Vec::with_capacity(rows.count),
            values: Vec::with_capacity(rows.count),
            offsets: Vec::with_capacity(rows.count + 1),
            text: vec![],
        };
        c.offsets.push(0);
        for row in rows.iter() {
            let start = c.text.len();
            let mut write = |t: &str| {
                c.text.extend_from_slice(t.as_bytes());
                (c.text.len() - start) as i64
            };
            let (kind, value) = match &row[column] {
                None => (cimhare_type::None, 0),
                Some(Cell::Float(x)) => (cimhare_type::Float, x.to_bits() as i64),
                Some(Cell::Integer(x)) => (cimhare_type::Integer, *x),
                Some(Cell::Boolean(x)) => (cimhare_type::Boolean, i64::from(*x)),
                Some(Cell::Object(o)) => (cimhare_type::Object, o.index() as i64),
                Some(cell @ Cell::Literal(l)) => {
                    write(&cell.text(ds));
                    (cimhare_type::Enumeration, i64::from(l.index()))
                }
                Some(i @ (Cell::Iri(_) | Cell::Blank(_))) => {
                    (cimhare_type::Iri, write(&i.text(ds)))
                }
                Some(Cell::LangText { text, language }) => {
                    let length = write(text);
                    write(language);
                    (cimhare_type::Text, length)
                }
                Some(t) => (cimhare_type::Text, write(&t.text(ds))),
            };
            c.kinds.push(kind as u8);
            c.values.push(value);
            c.offsets.push(c.text.len() as i64);
        }
        c
    }
}

/// Runs a SPARQL query, `SELECT` or `ASK`. `options` can be NULL. The prefixes of the profiles are declared.
/// Free the result with `cimhare_result_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_query(
    dataset: *const cimhare_dataset,
    query: cimhare_str,
    options: *const cimhare_query_options,
    out: *mut *mut cimhare_result,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, query, o, out) =
            unsafe { (get(dataset)?, text(query)?, options.as_ref(), result(out)?) };
        d.with(|ds| {
            let mut options = QueryOptions::default();
            if let Some(o) = o {
                if !o.instances.is_null() {
                    // SAFETY: as above
                    let all = unsafe { slice(o.instances, o.instance_count)? };
                    let ids = all.iter().map(|i| instance_id(ds, *i));
                    options.instances = Some(ids.collect::<Result<_, _>>()?);
                }
                options.timeout = time_limit(o.timeout)?;
                if o.text_values {
                    options.values = Values::Text;
                }
                if o.graphs_of_files {
                    options.graphs = Graphs::Files;
                }
            }
            let found = query::query(ds, query, &options)?;
            let (answer, rows) = match found.answer {
                Answer::Boolean(b) => (Some(b), Rows::default()),
                Answer::Rows(rows) => (None, rows),
            };
            let columns = (0..rows.names.len()).map(|i| Cells::new(ds, &rows, i));
            out.write(Box::into_raw(Box::new(cimhare_result {
                answer,
                warnings: found.warnings,
                row_count: rows.count,
                columns: columns.collect(),
                names: rows.names,
            })));
            Ok(())
        })
    })
}
/// Size, names and warnings of a result, or the answer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_result_describe(
    result: *const cimhare_result,
    out: *mut cimhare_result_info,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (r, out) = unsafe { (get(result)?, support::result(out)?) };
        out.write(cimhare_result_info {
            names: keep.strs(r.names.iter().map(String::as_str)),
            warnings: keep.strs(r.warnings.iter().map(String::as_str)),
            row_count: r.row_count,
            is_answer: r.answer.is_some(),
            answer: r.answer.unwrap_or(false),
        });
        Ok(())
    })
}
/// The values of a variable, by its position in `names`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_result_column(
    result: *const cimhare_result,
    index: usize,
    out: *mut cimhare_result_values,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (r, out) = unsafe { (get(result)?, support::result(out)?) };
        let c = r.columns.get(index);
        let c = c.ok_or_else(|| argument("there is no column with this number"))?;
        out.write(cimhare_result_values {
            kinds: c.kinds.as_ptr(),
            values: c.values.as_ptr(),
            offsets: c.offsets.as_ptr(),
            text: c.text.as_ptr().cast(),
        });
        Ok(())
    })
}
/// Frees a result and its arrays.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_result_free(result: *mut cimhare_result) {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { free(result) }
}
