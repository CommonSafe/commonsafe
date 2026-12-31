//! Keep a safe I/O category without retaining raw operating-system or path details.
use std::io;

#[derive(Debug, PartialEq, Eq)]
struct IoFailureCategory(io::ErrorKind);

impl std::fmt::Display for IoFailureCategory {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:?}", self.0)
    }
}

impl std::error::Error for IoFailureCategory {}

#[derive(Debug)]
struct IoFailure {
    message: &'static str,
    cause: IoFailureCategory,
}

impl std::fmt::Display for IoFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for IoFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

pub(crate) fn invalid_data(message: &'static str, error: io::Error) -> io::Error {
    // The original error may contain a path or other details. Retain only its
    // closed I/O category and preserve the existing caller-visible refusal.
    io::Error::new(
        io::ErrorKind::InvalidData,
        IoFailure {
            message,
            cause: IoFailureCategory(error.kind()),
        },
    )
}

/// Encoding errors can own input bytes or expose positions. Only retain a closed category.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum EncodingFailureCategory {
    InvalidUtf8,
    InteriorNul,
}

impl From<std::string::FromUtf8Error> for EncodingFailureCategory {
    fn from(_: std::string::FromUtf8Error) -> Self {
        Self::InvalidUtf8
    }
}

impl From<std::str::Utf8Error> for EncodingFailureCategory {
    fn from(_: std::str::Utf8Error) -> Self {
        Self::InvalidUtf8
    }
}

impl From<std::ffi::NulError> for EncodingFailureCategory {
    fn from(_: std::ffi::NulError) -> Self {
        Self::InteriorNul
    }
}

impl std::fmt::Display for EncodingFailureCategory {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidUtf8 => "invalid UTF-8",
            Self::InteriorNul => "interior NUL",
        })
    }
}

impl std::error::Error for EncodingFailureCategory {}

#[derive(Debug)]
struct EncodingFailure {
    message: &'static str,
    cause: EncodingFailureCategory,
}

impl std::fmt::Display for EncodingFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for EncodingFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

pub(crate) fn invalid_encoding_data(
    message: &'static str,
    cause: EncodingFailureCategory,
) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        EncodingFailure { message, cause },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_encoding_category_without_raw_input() -> io::Result<()> {
        let nul = std::ffi::CString::new("fictional raw\0detail")
            .err()
            .ok_or_else(|| io::Error::other("Synthetic encoding fixture unexpectedly valid"))?;
        let bytes = vec![b'f', 0xff];
        let borrowed = std::str::from_utf8(&bytes).err().ok_or_else(|| {
            io::Error::other("Synthetic borrowed encoding fixture unexpectedly valid")
        })?;
        let owned = String::from_utf8(bytes).err().ok_or_else(|| {
            io::Error::other("Synthetic owned encoding fixture unexpectedly valid")
        })?;
        for (cause, expected) in [
            (nul.into(), EncodingFailureCategory::InteriorNul),
            (borrowed.into(), EncodingFailureCategory::InvalidUtf8),
            (owned.into(), EncodingFailureCategory::InvalidUtf8),
        ] {
            let failure = invalid_encoding_data("synthetic workspace did not verify", cause);
            assert_eq!(failure.kind(), io::ErrorKind::InvalidData);
            assert_eq!(failure.to_string(), "synthetic workspace did not verify");
            assert!(!format!("{failure:?}").contains("fictional raw"));
            let detail = failure
                .get_ref()
                .and_then(|source| source.downcast_ref::<EncodingFailure>())
                .ok_or_else(|| io::Error::other("Synthetic encoding category missing"))?;
            let source = std::error::Error::source(detail)
                .and_then(|source| source.downcast_ref::<EncodingFailureCategory>())
                .ok_or_else(|| io::Error::other("Synthetic encoding cause missing"))?;
            assert_eq!(*source, expected);
        }
        Ok(())
    }

    #[test]
    fn retains_io_kind_without_raw_error_details() -> io::Result<()> {
        for kind in [
            io::ErrorKind::NotFound,
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::Other,
        ] {
            let failure = invalid_data(
                "synthetic workspace did not verify",
                io::Error::new(kind, "fictional raw error detail"),
            );
            assert_eq!(failure.kind(), io::ErrorKind::InvalidData);
            assert_eq!(failure.to_string(), "synthetic workspace did not verify");
            assert!(!format!("{failure:?}").contains("fictional raw error detail"));
            let detail = failure
                .get_ref()
                .and_then(|source| source.downcast_ref::<IoFailure>())
                .ok_or_else(|| io::Error::other("Synthetic I/O failure detail missing"))?;
            let source = std::error::Error::source(detail)
                .and_then(|source| source.downcast_ref::<IoFailureCategory>())
                .ok_or_else(|| io::Error::other("Synthetic I/O category missing"))?;
            assert_eq!(*source, IoFailureCategory(kind));
        }
        Ok(())
    }
}
