//! Preserve safe vault failure categories without exposing parser or fixture data.
use std::io;

// A closed, payload-free classification boundary: only known vault error categories cross
// into the diagnostic, never a raw parser error or fixture contents.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum VaultFailureCategory {
    InvalidDatabase,
    ReadOnly,
    MissingEntry,
    InvalidEdit,
    Serialization,
}

impl From<crate::Error> for VaultFailureCategory {
    fn from(error: crate::Error) -> Self {
        match error {
            crate::Error::InvalidDatabase => Self::InvalidDatabase,
            crate::Error::ReadOnly => Self::ReadOnly,
            crate::Error::MissingEntry => Self::MissingEntry,
            crate::Error::InvalidEdit => Self::InvalidEdit,
            crate::Error::Serialization => Self::Serialization,
        }
    }
}

impl std::fmt::Display for VaultFailureCategory {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidDatabase => "invalid database",
            Self::ReadOnly => "read-only vault",
            Self::MissingEntry => "missing entry",
            Self::InvalidEdit => "invalid edit",
            Self::Serialization => "serialization failed",
        })
    }
}

impl std::error::Error for VaultFailureCategory {}

#[derive(Debug)]
pub(crate) struct VaultFailure {
    message: &'static str,
    cause: VaultFailureCategory,
}

impl std::fmt::Display for VaultFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for VaultFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

pub(crate) fn invalid_data(message: &'static str, error: crate::Error) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        VaultFailure {
            message,
            cause: error.into(),
        },
    )
}
