//! Error types for the Android durable stores.

use std::fmt;
use std::io;

use crate::scan::PyError;

/// Error returned by Android durable store operations.
#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// Underlying filesystem I/O failure.
    Io(String),
    /// Caller-supplied input or record shape failed validation.
    Validation(String),
    /// Read-back or digest verification failed.
    Integrity(String),
    /// A store lock is currently held by another owner.
    LockBusy(String),
    /// Conflicting state or concurrent modification.
    Conflict(String),
    /// Expected record or file was not found.
    NotFound(String),
    /// Lease, approval, or token has expired.
    Expired(String),
    /// Artifact receipt verification failed.
    Receipt(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg)
            | Self::Validation(msg)
            | Self::Integrity(msg)
            | Self::LockBusy(msg)
            | Self::Conflict(msg)
            | Self::NotFound(msg)
            | Self::Expired(msg)
            | Self::Receipt(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        if error.kind() == io::ErrorKind::NotFound {
            Self::NotFound(error.to_string())
        } else {
            Self::Io(error.to_string())
        }
    }
}

impl From<PyError> for StoreError {
    fn from(error: PyError) -> Self {
        Self::Receipt(error.message)
    }
}
