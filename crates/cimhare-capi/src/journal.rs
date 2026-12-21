// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Commit messages, checkpoints, history, undo and listeners.

use crate::support::*;
use crate::*;
use cimhare::binding::{Event, EventKind};
use cimhare::store::{Checkpoint, CommitKind, Dataset, Op};
use std::ffi::c_void;
use std::time::UNIX_EPOCH;

/// A position in the journal of a dataset. Commits are recorded from the oldest checkpoint held on.
pub struct cimhare_checkpoint {
    model: Arc<Model>,
    id: Checkpoint,
}
impl Drop for cimhare_checkpoint {
    fn drop(&mut self) {
        let _ = self.model.release(self.id);
    }
}

/// One commit.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_commit {
    /// 1, 2, … for the life of the dataset. Never used twice.
    pub number: u64,
    /// Seconds since 1970-01-01 UTC.
    pub time: i64,
    /// `ptr` is NULL if there is none.
    pub message: cimhare_str,
    /// Whether it is a recorded load, not an edit.
    pub is_load: bool,
    /// Number of changes.
    pub change_count: usize,
}

/// What a change does.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_change_kind {
    /// A file describes the object now.
    Create = 0,
    /// A file no longer describes the object.
    Delete = 1,
    /// Values of an attribute.
    Set = 2,
    /// A link was made: `after` is the target.
    Link = 3,
    /// A link was removed: `before` was the target.
    Unlink = 4,
    /// A file was added; `object` and `property` are `UINT32_MAX`.
    File = 5,
    /// A file was removed.
    RemoveFile = 6,
}

/// One change. A link is given once, on the end that files write. For an attribute with several values,
/// `before` and `after` have the first.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_change {
    /// What it does.
    pub kind: cimhare_change_kind,
    /// The object; `UINT32_MAX` for a file.
    pub object: u32,
    /// Attribute or end; `UINT32_MAX` if none.
    pub property: u32,
    /// The file.
    pub instance: u32,
    /// Before: a value, or the target of a link (type `OBJECT`).
    pub before: cimhare_value,
    /// After.
    pub after: cimhare_value,
}

/// What a listener hears.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum cimhare_event_kind {
    /// A commit was made.
    Commit = 0,
    /// A commit was undone.
    Undo = 1,
    /// An undone commit was made again.
    Redo = 2,
}
/// A commit, undo or redo. Valid during the call of the listener only.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct cimhare_event {
    /// What happened.
    pub kind: cimhare_event_kind,
    /// The commit made, undone or redone.
    pub number: u64,
    /// `ptr` is NULL if there is none.
    pub message: cimhare_str,
    /// For an undo, the changes that undid the commit.
    pub changes: *const cimhare_change,
    /// Number of changes.
    pub change_count: usize,
}
/// Called after each commit, undo and redo, with no lock held. It may call cimhare, also to change the
/// dataset: that event comes after this one. It must be safe to call from any thread that changes the
/// dataset.
pub type cimhare_listener =
    Option<unsafe extern "C" fn(user_data: *mut c_void, event: *const cimhare_event)>;

fn changes(keep: &mut Keep, ds: &Dataset, ops: &[Op]) -> Result<Vec<cimhare_change>, Failure> {
    let set = ds.profile_set();
    let index = |o: ObjectId| o.index() as u32;
    let mut all = vec![];
    for op in ops {
        let mut c = cimhare_change {
            kind: cimhare_change_kind::Set,
            object: op.object().map_or(NO_ID, index),
            property: op.property().map_or(NO_ID, |p| number(set, p)),
            instance: op.instance().index() as u32,
            before: cimhare_value::NONE,
            after: cimhare_value::NONE,
        };
        let target = |o: ObjectId| {
            let mut v = cimhare_value::NONE;
            v.value_type = cimhare_type::Object as u32;
            v.object = index(o);
            v
        };
        match op {
            Op::Create { .. } => c.kind = cimhare_change_kind::Create,
            Op::Delete { .. } => c.kind = cimhare_change_kind::Delete,
            Op::AddInstance { .. } => c.kind = cimhare_change_kind::File,
            Op::RemoveInstance { .. } => c.kind = cimhare_change_kind::RemoveFile,
            Op::Set { old, new, .. } => {
                if let Some(v) = old.get(ds).next() {
                    c.before = keep.value(set, v)?;
                }
                if let Some(v) = new.get(ds).next() {
                    c.after = keep.value(set, v)?;
                }
            }
            Op::Link { target: t, .. } => {
                c.kind = cimhare_change_kind::Link;
                c.after = target(*t);
            }
            Op::Unlink { target: t, .. } => {
                c.kind = cimhare_change_kind::Unlink;
                c.before = target(*t);
            }
            _ => continue,
        }
        all.push(c);
    }
    Ok(all)
}
fn message(keep: &mut Keep, m: Option<&str>) -> cimhare_str {
    m.map_or(cimhare_str::NONE, |m| keep.text(m))
}

/// Gives the commit a message for the journal.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_edit_message(
    edit: *mut cimhare_edit,
    message: cimhare_str,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (e, message) = unsafe { (get(edit)?, text(message)?) };
        *e.message.lock().map_err(|_| ModelError::Broken)? = Some(message.to_owned());
        Ok(())
    })
}
/// A position in the journal. `label` can be empty (`ptr` NULL). Free it with
/// `cimhare_checkpoint_free`, which releases it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_checkpoint_new(
    dataset: *mut cimhare_dataset,
    label: cimhare_str,
    out: *mut *mut cimhare_checkpoint,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, label, out) = unsafe { (get(dataset)?, optional_text(label)?, result(out)?) };
        let id = d.model.checkpoint(label)?;
        out.write(Box::into_raw(Box::new(cimhare_checkpoint {
            model: Arc::clone(&d.model),
            id,
        })));
        Ok(())
    })
}
/// Releases a checkpoint: the journal keeps only what the oldest remaining one needs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_checkpoint_free(checkpoint: *mut cimhare_checkpoint) {
    // SAFETY: the caller follows the rules at the top of the header
    unsafe { free(checkpoint) }
}
/// The commits since the checkpoint, oldest first.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_history(
    checkpoint: *const cimhare_checkpoint,
    out: *mut *const cimhare_commit,
    count: *mut usize,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (cp, out, count) = unsafe { (get(checkpoint)?, result(out)?, result(count)?) };
        let all = cp.model.history(cp.id)?;
        let each = all.iter().map(|e| cimhare_commit {
            number: e.number,
            time: e
                .time
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
            message: message(keep, e.message.as_deref()),
            is_load: e.commit == CommitKind::Load,
            change_count: e.ops.len(),
        });
        let all: Vec<_> = each.collect();
        count.write(all.len());
        out.write(keep.commits(all));
        Ok(())
    })
}
/// The net effect since the checkpoint: values set several times give one change, an object created and
/// deleted gives nothing. Creations come first, then values and links, then deletions.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_changes(
    checkpoint: *const cimhare_checkpoint,
    out: *mut *const cimhare_change,
    count: *mut usize,
) -> cimhare_status {
    call(|keep| {
        // SAFETY: the caller follows the rules at the top of the header
        let (cp, out, count) = unsafe { (get(checkpoint)?, result(out)?, result(count)?) };
        let ops = cp.model.changes_since(cp.id)?;
        let all = cp.model.with(|ds, _| changes(keep, ds, &ops))??;
        count.write(all.len());
        out.write(keep.changes(all));
        Ok(())
    })
}
/// Moves back one commit. `done` says whether there was one: undo stops at the oldest checkpoint held.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_undo(
    dataset: *mut cimhare_dataset,
    done: *mut bool,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, done) = unsafe { (get(dataset)?, result(done)?) };
        done.write(d.model.undo()?.is_some());
        Ok(())
    })
}
/// Moves forward one undone commit. A new change after an undo drops the undone commits.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_redo(
    dataset: *mut cimhare_dataset,
    done: *mut bool,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, done) = unsafe { (get(dataset)?, result(done)?) };
        done.write(d.model.redo()?.is_some());
        Ok(())
    })
}
/// Moves back, or forward, to the checkpoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_undo_to(checkpoint: *const cimhare_checkpoint) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let cp = unsafe { get(checkpoint)? };
        cp.model.undo_to(cp.id)?;
        Ok(())
    })
}

/// What a C listener needs. The caller promises that `user_data` may be used from any thread.
struct Callback {
    f: unsafe extern "C" fn(*mut c_void, *const cimhare_event),
    user_data: *mut c_void,
}
// SAFETY: see `cimhare_listener`
unsafe impl Send for Callback {}
// SAFETY: see `cimhare_listener`
unsafe impl Sync for Callback {}

/// Calls `listener(user_data, event)` after each commit, undo and redo, until `cimhare_unsubscribe`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_subscribe(
    dataset: *mut cimhare_dataset,
    listener: cimhare_listener,
    user_data: *mut c_void,
    out: *mut u64,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let (d, out) = unsafe { (get(dataset)?, result(out)?) };
        let Some(f) = listener else {
            return Err(argument("a pointer is NULL"));
        };
        let callback = Callback { f, user_data };
        let id = d.model.subscribe(move |model: &Model, e: &Event| {
            let mut keep = Keep::default();
            let Ok(Ok(all)) = model.with(|ds, _| changes(&mut keep, ds, &e.ops)) else {
                return;
            };
            let event = cimhare_event {
                kind: match e.kind {
                    EventKind::Commit => cimhare_event_kind::Commit,
                    EventKind::Undo => cimhare_event_kind::Undo,
                    EventKind::Redo => cimhare_event_kind::Redo,
                },
                number: e.number,
                message: message(&mut keep, e.message.as_deref()),
                changes: if all.is_empty() {
                    std::ptr::null()
                } else {
                    all.as_ptr()
                },
                change_count: all.len(),
            };
            let c = &callback;
            // SAFETY: the caller of `cimhare_subscribe` gave a function that takes these
            unsafe { (c.f)(c.user_data, &event) };
        })?;
        out.write(id);
        Ok(())
    })
}
/// Ends a listener.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cimhare_unsubscribe(
    dataset: *mut cimhare_dataset,
    id: u64,
) -> cimhare_status {
    call(|_| {
        // SAFETY: the caller follows the rules at the top of the header
        let d = unsafe { get(dataset)? };
        Ok(d.model.unsubscribe(id)?)
    })
}
