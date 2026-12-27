// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Finds the model files in the inputs, and opens them.

use crate::{Format, Input, ReadError};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use zip::ZipArchive;
use zip::result::ZipError;

/// Zip files in zip files in …
const MAX_DEPTH: usize = 5;
/// A file may expand to this many times its size in the zip, plus [`FREE`]. Models compress 10 to
/// 30 times.
const MAX_RATIO: u64 = 200;
const FREE: u64 = 64 << 20;

/// One model file.
pub(crate) struct Source<'a> {
    pub name: String,
    pub format: Format,
    data: Data<'a>,
}

#[derive(Clone)]
enum Data<'a> {
    File(PathBuf),
    Borrowed(&'a [u8]),
    Shared(Arc<Vec<u8>>),
    Entry { zip: Arc<Zip<'a>>, index: usize },
}
struct Zip<'a> {
    name: String,
    data: Data<'a>,
}

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

fn io_error(path: &str) -> impl Fn(io::Error) -> ReadError + '_ {
    |source| ReadError::Io {
        path: path.into(),
        source,
    }
}

impl Zip<'_> {
    fn error(&self, e: ZipError) -> ReadError {
        match e {
            ZipError::Io(source) => ReadError::Io {
                path: self.name.clone(),
                source,
            },
            e => ReadError::Zip {
                path: self.name.clone(),
                message: e.to_string(),
            },
        }
    }
    fn open(&self) -> Result<ZipArchive<Box<dyn ReadSeek + '_>>, ReadError> {
        let r: Box<dyn ReadSeek + '_> = match &self.data {
            Data::File(p) => Box::new(BufReader::new(File::open(p).map_err(io_error(&self.name))?)),
            Data::Borrowed(b) => Box::new(Cursor::new(*b)),
            Data::Shared(b) => Box::new(Cursor::new(b.as_slice())),
            // `collect` unpacks nested zips into memory
            Data::Entry { .. } => {
                return Err(ReadError::Zip {
                    path: self.name.clone(),
                    message: "nested zip".into(),
                });
            }
        };
        ZipArchive::new(r).map_err(|e| self.error(e))
    }
}

/// Stops when a file in a zip expands too much.
struct Guard<R> {
    inner: BufReader<R>,
    left: u64,
}
impl<R: Read> Read for Guard<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.fill_buf()?.read(out)?;
        self.consume(n);
        Ok(n)
    }
}
impl<R: Read> BufRead for Guard<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.left == 0 {
            return Err(io::Error::other("expands to an implausible size"));
        }
        self.inner.fill_buf()
    }
    fn consume(&mut self, n: usize) {
        self.left = self.left.saturating_sub(n as u64);
        self.inner.consume(n);
    }
}

impl Source<'_> {
    /// The whole content.
    pub fn bytes(&self) -> Result<Vec<u8>, ReadError> {
        self.open(|r| {
            let mut v = vec![];
            r.read_to_end(&mut v).map_err(io_error(&self.name))?;
            Ok(v)
        })
    }
    /// Calls `f` with the content of the file.
    pub fn open<T>(
        &self,
        f: impl FnOnce(&mut dyn BufRead) -> Result<T, ReadError>,
    ) -> Result<T, ReadError> {
        match &self.data {
            Data::File(p) => {
                let file = File::open(p).map_err(io_error(&self.name))?;
                f(&mut BufReader::with_capacity(1 << 18, file))
            }
            Data::Borrowed(b) => f(&mut &**b),
            Data::Shared(b) => f(&mut b.as_slice()),
            Data::Entry { zip, index } => {
                let mut archive = zip.open()?;
                let entry = archive.by_index(*index).map_err(|e| zip.error(e))?;
                let left = entry
                    .compressed_size()
                    .saturating_mul(MAX_RATIO)
                    .saturating_add(FREE);
                let r = f(&mut Guard {
                    inner: BufReader::with_capacity(1 << 18, entry),
                    left,
                });
                // damaged data in a zip shows up as a read error
                r.map_err(|e| match e {
                    ReadError::Io { path, source } => ReadError::Zip {
                        path,
                        message: source.to_string(),
                    },
                    e => e,
                })
            }
        }
    }
}

fn is_zip(name: &str, start: &[u8]) -> bool {
    start.starts_with(b"PK\x03\x04")
        || start.starts_with(b"PK\x05\x06")
        || name.len() >= 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".zip")
}
/// Copies that macOS adds to zip files and network drives: `._EQ.xml`.
fn is_shadow(name: &str) -> bool {
    name.rsplit(['/', '\\'])
        .next()
        .is_some_and(|n| n.starts_with("._"))
}

/// Name and content of all Turtle files in the inputs, for files that are not models, such as SHACL shapes. Of
/// directories, also what is in directories inside; other files in directories and zips are left out. Bytes whose name
/// has no known extension are Turtle.
///
/// # Errors
/// If an input cannot be read, or has no Turtle file.
pub fn turtle_files(inputs: &[Input]) -> Result<Vec<(String, Vec<u8>)>, ReadError> {
    fn find(dir: &Path, out: &mut Vec<Input>) -> io::Result<()> {
        let all: io::Result<Vec<_>> = std::fs::read_dir(dir)?.collect();
        let mut all = all?;
        all.sort_by_key(|e| e.file_name());
        for e in all {
            let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            // not through links, which can lead back
            if e.file_type()?.is_dir() {
                find(&p, out)?;
            } else if !is_shadow(&name)
                && (is_zip(&name, &[]) || Format::detect(&name, &[]) == Some(Format::Turtle))
            {
                out.push(Input::Path(p));
            }
        }
        Ok(())
    }
    let mut out = vec![];
    // the first input without any
    let mut without = None;
    for i in inputs {
        let before = out.len();
        let name = match i {
            Input::Path(p) => p.display().to_string(),
            Input::Bytes { name, .. } => name.clone(),
        };
        match i {
            Input::Path(p) if p.is_dir() => {
                let mut all = vec![];
                find(p, &mut all).map_err(io_error(&name))?;
                turtle(&all, &mut out)?;
            }
            i => turtle(std::slice::from_ref(i), &mut out)?,
        }
        if out.len() == before {
            without.get_or_insert(name);
        }
    }
    match without {
        _ if out.is_empty() => Err(ReadError::NoModel),
        Some(name) => Err(ReadError::NoTurtle(name)),
        None => Ok(out),
    }
}
fn turtle(inputs: &[Input], out: &mut Vec<(String, Vec<u8>)>) -> Result<(), ReadError> {
    for i in inputs {
        if let Input::Bytes { name, data } = i
            && Format::detect(name, &[]).is_none()
            && !is_zip(name, data)
        {
            out.push((name.clone(), data.clone()));
            continue;
        }
        let sources = match collect(std::slice::from_ref(i), None) {
            // a zip with something else
            Err(ReadError::NoModel) => continue,
            all => all?,
        };
        for s in sources {
            if s.format == Format::Turtle {
                let data = s.bytes()?;
                out.push((s.name, data));
            }
        }
    }
    Ok(())
}

/// All model files, in input order.
pub(crate) fn collect(
    inputs: &[Input],
    format: Option<Format>,
) -> Result<Vec<Source<'_>>, ReadError> {
    let mut out = vec![];
    for i in inputs {
        match i {
            Input::Path(p) => {
                let name = p.display().to_string();
                if std::fs::metadata(p).map_err(io_error(&name))?.is_dir() {
                    directory(p, format, &mut out)?;
                } else {
                    let mut start = vec![];
                    let file = File::open(p).map_err(io_error(&name))?;
                    file.take(256)
                        .read_to_end(&mut start)
                        .map_err(io_error(&name))?;
                    one(name, Data::File(p.clone()), &start, format, &mut out)?;
                }
            }
            Input::Bytes { name, data } => {
                let start = &data[..data.len().min(256)];
                one(name.clone(), Data::Borrowed(data), start, format, &mut out)?;
            }
        }
    }
    if out.is_empty() {
        return Err(ReadError::NoModel);
    }
    Ok(out)
}

fn one<'a>(
    name: String,
    data: Data<'a>,
    start: &[u8],
    format: Option<Format>,
    out: &mut Vec<Source<'a>>,
) -> Result<(), ReadError> {
    if is_zip(&name, start) {
        return unzip(Zip { name, data }, format, 1, out);
    }
    match format.or_else(|| Format::detect(&name, start)) {
        Some(format) => out.push(Source { name, format, data }),
        None => return Err(ReadError::UnknownFormat(name)),
    }
    Ok(())
}

fn directory<'a>(
    dir: &Path,
    format: Option<Format>,
    out: &mut Vec<Source<'a>>,
) -> Result<(), ReadError> {
    let name = dir.display().to_string();
    let mut files = vec![];
    for e in std::fs::read_dir(dir).map_err(io_error(&name))? {
        files.push(e.map_err(io_error(&name))?.path());
    }
    files.sort();
    for p in files.into_iter().filter(|p| p.is_file()) {
        let name = p.display().to_string();
        if is_shadow(&name) {
            continue;
        }
        if is_zip(&name, &[]) {
            unzip(
                Zip {
                    name,
                    data: Data::File(p),
                },
                format,
                1,
                out,
            )?;
        } else if let Some(f) = Format::detect(&name, &[]) {
            out.push(Source {
                name,
                format: format.unwrap_or(f),
                data: Data::File(p),
            });
        }
    }
    Ok(())
}

fn unzip<'a>(
    zip: Zip<'a>,
    format: Option<Format>,
    depth: usize,
    out: &mut Vec<Source<'a>>,
) -> Result<(), ReadError> {
    let name = zip.name.clone();
    let error = |message: String| ReadError::Zip {
        path: name.clone(),
        message,
    };
    if depth > MAX_DEPTH {
        return Err(error("too many zip files inside each other".into()));
    }
    let zip = Arc::new(zip);
    let mut archive = zip.open()?;
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).map_err(|e| zip.error(e))?;
        let (inner, encrypted) = (entry.name().to_owned(), entry.encrypted());
        let name = format!("{name}/{inner}");
        let detected = Format::detect(&inner, &[]);
        if !entry.is_file() || is_shadow(&inner) || (detected.is_none() && !is_zip(&inner, &[])) {
            continue;
        }
        if encrypted {
            return Err(error(format!("{inner} is encrypted")));
        }
        drop(entry);
        let data = Data::Entry {
            zip: Arc::clone(&zip),
            index,
        };
        match detected {
            Some(f) => out.push(Source {
                name,
                format: format.unwrap_or(f),
                data,
            }),
            None => {
                let nested = Source {
                    name: name.clone(),
                    format: Format::default(),
                    data,
                };
                let bytes = nested.open(|r| {
                    let mut v = vec![];
                    let failed = |e: io::Error| ReadError::Zip {
                        path: name.clone(),
                        message: e.to_string(),
                    };
                    r.read_to_end(&mut v).map_err(failed)?;
                    Ok(v)
                })?;
                unzip(
                    Zip {
                        name,
                        data: Data::Shared(Arc::new(bytes)),
                    },
                    format,
                    depth + 1,
                    out,
                )?;
            }
        }
    }
    Ok(())
}
