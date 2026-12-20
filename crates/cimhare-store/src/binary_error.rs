// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Errors of the binary format, also in builds without it.

/// Version of the binary format, bumped on every change that a reader of the version before cannot
/// read. During 0.x, a file of another version is refused.
pub const BINARY_VERSION: u32 = 1;

/// Why a binary file could not be written or read.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BinaryError {
    /// Reading or writing failed.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// Not an Arrow IPC file, or one that is damaged.
    #[error("not a cimhare binary file: {0}")]
    Arrow(String),
    /// Written by a cimhare that uses another version of the format.
    #[error("binary format version {found}; this cimhare reads version {expected}")]
    Version {
        /// Version in the file.
        found: String,
        /// [`BINARY_VERSION`].
        expected: u32,
    },
    /// Written with other profiles.
    #[error("the file was written with other profiles than {0}")]
    Profiles(String),
    /// The arrays do not fit together.
    #[error("damaged binary file: {0}")]
    Damaged(String),
    /// More than the format can hold, such as 2 GiB of text.
    #[error("too large for the binary format: {0}")]
    TooLarge(&'static str),
    /// This build of cimhare has no binary format: it was built without the feature `arrow`.
    #[error("this cimhare was built without the binary format (feature arrow)")]
    Unsupported,
}
