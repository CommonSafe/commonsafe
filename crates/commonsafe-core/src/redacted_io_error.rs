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

#[cfg(test)]
mod tests {
    use super::*;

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
