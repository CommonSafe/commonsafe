//! Strict decoding for the in-process exact-file read fixture.
use crate::sync::read_lifecycle::{Failure, MetadataDecodeCause};
use serde::Deserialize;

const MAX_JSON: usize = 4096;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Projection {
    id: String,
    mime_type: String,
    trashed: bool,
    size: String,
    version: String,
    sha256_checksum: String,
    is_app_authorized: bool,
    capabilities: Capabilities,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Capabilities {
    can_download: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Checked {
    pub version: u64,
    pub size: usize,
    pub digest: [u8; 32],
}

#[deny(clippy::cast_sign_loss)]
fn positive_int64(value: &str) -> Option<u64> {
    if value.starts_with('0') || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0)
        .and_then(|n| u64::try_from(n).ok())
}

#[deny(clippy::arithmetic_side_effects, clippy::string_slice)]
fn digest(value: &str) -> Option<[u8; 32]> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut result = [0; 32];
    let (chunks, remainder) = value.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    for (output, chunk) in result.iter_mut().zip(chunks) {
        *output = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(result)
}

// Deliberately keep only a closed category, never JSON bytes, source text, or error positions.
fn metadata_decode_failure(category: serde_json::error::Category) -> Failure {
    use serde_json::error::Category;
    Failure::MetadataDecode(match category {
        Category::Io => MetadataDecodeCause::Io,
        Category::Syntax => MetadataDecodeCause::Syntax,
        Category::Data => MetadataDecodeCause::Data,
        Category::Eof => MetadataDecodeCause::Eof,
    })
}

pub(super) fn parse(bytes: &[u8], exact_id: &str, cap: usize) -> Result<Checked, Failure> {
    if bytes.len() > MAX_JSON || exact_id.is_empty() {
        return Err(Failure::Corrupted);
    }
    let fields: Projection =
        serde_json::from_slice(bytes).map_err(|error| metadata_decode_failure(error.classify()))?;
    if fields.id != exact_id {
        return Err(Failure::BindingMismatch);
    }
    if !fields.is_app_authorized || !fields.capabilities.can_download {
        return Err(Failure::Denied);
    }
    if fields.trashed || fields.mime_type != "application/octet-stream" {
        return Err(Failure::Corrupted);
    }
    let version = positive_int64(&fields.version).ok_or(Failure::Corrupted)?;
    let size = positive_int64(&fields.size)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n <= cap)
        .ok_or(Failure::Corrupted)?;
    let digest = digest(&fields.sha256_checksum).ok_or(Failure::Corrupted)?;
    Ok(Checked {
        version,
        size,
        digest,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ErrorBody {
    code: u16,
    errors: Vec<Reason>,
    #[serde(rename = "message")]
    _message: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reason {
    reason: String,
    #[serde(rename = "domain")]
    _domain: Option<String>,
    #[serde(rename = "message")]
    _message: Option<String>,
}

pub(super) fn status(code: u16, bytes: &[u8]) -> Failure {
    match code {
        401 => Failure::Expired,
        404 => Failure::Missing,
        429 => Failure::Throttled,
        403 => {
            if bytes.len() <= MAX_JSON
                && serde_json::from_slice::<ErrorEnvelope>(bytes).is_ok_and(|reply| {
                    reply.error.code == 403
                        && !reply.error.errors.is_empty()
                        && reply.error.errors.iter().all(|error| {
                            matches!(
                                error.reason.as_str(),
                                "rateLimitExceeded" | "userRateLimitExceeded"
                            )
                        })
                })
            {
                Failure::Throttled
            } else {
                Failure::Denied
            }
        }
        408 | 500..=599 => Failure::Incomplete,
        _ => Failure::Corrupted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_decode_categories_preserve_corrupted_state() {
        use crate::sync::{read_lifecycle::ReadState, State};
        use serde_json::error::Category;
        for (category, cause) in [
            (Category::Io, MetadataDecodeCause::Io),
            (Category::Syntax, MetadataDecodeCause::Syntax),
            (Category::Data, MetadataDecodeCause::Data),
            (Category::Eof, MetadataDecodeCause::Eof),
        ] {
            let failure = metadata_decode_failure(category);
            assert_eq!(failure, Failure::MetadataDecode(cause));
            assert_eq!(
                ReadState::from(failure),
                ReadState::Observed(State::Corrupted)
            );
        }
    }
    const ID: &str = "fIxture-Aa_012-opaque_not-a-uuid";
    fn valid() -> String {
        format!(
            r#"{{"id":"{ID}","mimeType":"application/octet-stream","trashed":false,"size":"128","version":"9223372036854775807","sha256Checksum":"{}","isAppAuthorized":true,"capabilities":{{"canDownload":true}}}}"#,
            "AB".repeat(32)
        )
    }

    #[test]
    fn strict_projected_metadata() -> Result<(), Failure> {
        let valid = valid();
        let value = parse(valid.as_bytes(), ID, 128)?;
        assert_eq!(
            (value.version, value.size, value.digest),
            (i64::MAX as u64, 128, [0xab; 32])
        );
        for (from, to) in [
            (ID, "Fixture-Aa_012-opaque_not-a-uuid"),
            ("\"128\"", "128"),
            ("\"128\"", "\"129\""),
            ("\"128\"", "null"),
            ("\"128\"", "\"0128\""),
            ("\"128\"", "\"-128\""),
            ("\"128\"", "\"+128\""),
            ("\"128\"", "\" 128\""),
            ("\"128\"", "\"1e2\""),
            ("\"128\"", "\"0\""),
            ("9223372036854775807", "9223372036854775808"),
            ("9223372036854775807", "0"),
            (
                "application/octet-stream",
                "application/vnd.google-apps.shortcut",
            ),
            ("\"trashed\":false", "\"trashed\":true"),
            ("\"canDownload\":true", "\"canDownload\":false"),
            ("\"isAppAuthorized\":true", "\"isAppAuthorized\":false"),
            (
                "\"canDownload\":true",
                "\"canDownload\":true,\"canDownload\":true",
            ),
            ("\"version\":", "\"version\":\"1\",\"version\":"),
            ("\"sha256Checksum\":", "\"md5Checksum\":"),
            ("\"sha256Checksum\":\"", "\"sha256Checksum\":\"g"),
        ] {
            assert!(
                parse(valid.replace(from, to).as_bytes(), ID, 128).is_err(),
                "{from} -> {to}"
            );
        }
        assert!(parse(format!("{valid} {{}}").as_bytes(), ID, 128).is_err());
        assert!(parse(format!("{}{valid}", " ".repeat(4096)).as_bytes(), ID, 128).is_err());
        assert!(parse(&[0xff], ID, 128).is_err());
        Ok(())
    }

    #[test]
    fn permission_and_retry_are_distinct() {
        let reply =
            |reason| format!(r#"{{"error":{{"code":403,"errors":[{{"reason":"{reason}"}}]}}}}"#);
        assert_eq!(
            status(403, reply("rateLimitExceeded").as_bytes()),
            Failure::Throttled
        );
        assert_eq!(
            status(403, reply("userRateLimitExceeded").as_bytes()),
            Failure::Throttled
        );
        assert_eq!(
            status(403, reply("insufficientFilePermissions").as_bytes()),
            Failure::Denied
        );
        assert_eq!(status(403, br#"{"error":{"code":403,"errors":[{"reason":"rateLimitExceeded"},{"reason":"forbidden"}]}}"#), Failure::Denied);
        assert_eq!(status(403, br#"{"error":{"code":403,"errors":[{"reason":"forbidden","reason":"rateLimitExceeded"}]}}"#), Failure::Denied);
        assert_eq!(status(429, b""), Failure::Throttled);
        assert_eq!(status(401, b""), Failure::Expired);
        assert_eq!(status(404, b""), Failure::Missing);
    }
}
