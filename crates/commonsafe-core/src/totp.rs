use data_encoding::{Encoding, BASE32, BASE32_NOPAD_NOCASE, BASE64, HEXLOWER_PERMISSIVE};
use keepass::db::Entry;
use percent_encoding::percent_decode_str;
use totp_lite::{totp_custom, Sha1, Sha256, Sha512};
use zeroize::Zeroizing;

static BASE32_UNPADDED: Encoding = BASE32_NOPAD_NOCASE;
static BASE64_PADDED: Encoding = BASE64;
static HEX: Encoding = HEXLOWER_PERMISSIVE;

const MAX_URI_BYTES: usize = 2048;
const MAX_SEED_BYTES: usize = 128;
const MAX_UNIX_SECONDS: u64 = 253_402_300_799;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OtpError {
    Absent,
    Invalid(OtpFailureCause),
}

/// Closed diagnostic categories; never retain seed bytes, input positions, or decoded values.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum OtpFailureCause {
    Validation,
    SeedLength,
    SeedSymbol,
    SeedTrailing,
    SeedPadding,
    NumericSetting,
    ProvisioningEncoding,
    ProvisioningFormatting,
}

use OtpError::Absent;
const INVALID: OtpError = OtpError::Invalid(OtpFailureCause::Validation);

impl From<data_encoding::DecodeError> for OtpError {
    fn from(error: data_encoding::DecodeError) -> Self {
        use data_encoding::DecodeKind;
        Self::Invalid(match error.kind {
            DecodeKind::Length => OtpFailureCause::SeedLength,
            DecodeKind::Symbol => OtpFailureCause::SeedSymbol,
            DecodeKind::Trailing => OtpFailureCause::SeedTrailing,
            DecodeKind::Padding => OtpFailureCause::SeedPadding,
        })
    }
}

impl From<data_encoding::DecodePartial> for OtpError {
    fn from(error: data_encoding::DecodePartial) -> Self {
        error.error.into()
    }
}

impl From<std::num::ParseIntError> for OtpError {
    fn from(_: std::num::ParseIntError) -> Self {
        Self::Invalid(OtpFailureCause::NumericSetting)
    }
}

impl From<std::str::Utf8Error> for OtpError {
    fn from(_: std::str::Utf8Error) -> Self {
        Self::Invalid(OtpFailureCause::ProvisioningEncoding)
    }
}

impl From<std::fmt::Error> for OtpError {
    fn from(_: std::fmt::Error) -> Self {
        Self::Invalid(OtpFailureCause::ProvisioningFormatting)
    }
}

struct Settings<'a> {
    seed: &'a str,
    encoding: Option<&'static Encoding>,
    digits: Option<&'a str>,
    period: Option<&'a str>,
    algorithm: Option<&'a str>,
    uri: bool,
}

impl<'a> Settings<'a> {
    fn from_entry(entry: &'a Entry) -> Result<Self, OtpError> {
        let mut seeds = [
            ("TimeOtp-Secret", None),
            ("TimeOtp-Secret-Hex", Some(&HEX)),
            ("TimeOtp-Secret-Base32", Some(&BASE32_UNPADDED)),
            ("TimeOtp-Secret-Base64", Some(&BASE64_PADDED)),
        ]
        .into_iter()
        .filter_map(|(key, encoding)| Some((entry.get(key)?, encoding)));
        let seed = seeds.next();
        let digits = entry.get("TimeOtp-Length");
        let period = entry.get("TimeOtp-Period");
        let algorithm = entry.get("TimeOtp-Algorithm");
        let has_fields =
            seed.is_some() || digits.is_some() || period.is_some() || algorithm.is_some();
        match (entry.get_raw_otp_value(), entry.get("OTP")) {
            (Some(_), Some(_)) => return Err(INVALID),
            (Some(uri), None) | (None, Some(uri)) => {
                return if has_fields {
                    Err(INVALID)
                } else {
                    Self::from_uri(uri)
                };
            }
            (None, None) => {}
        }
        let Some((seed, encoding)) = seed else {
            return Err(if has_fields { INVALID } else { Absent });
        };
        if seeds.next().is_some() {
            return Err(INVALID);
        }
        let algorithm = match algorithm {
            None => None,
            Some("HMAC-SHA-1") => Some("SHA1"),
            Some("HMAC-SHA-256") => Some("SHA256"),
            Some("HMAC-SHA-512") => Some("SHA512"),
            Some(_) => return Err(INVALID),
        };
        Ok(Self {
            seed,
            encoding,
            digits,
            period,
            algorithm,
            uri: false,
        })
    }

    fn from_uri(uri: &'a str) -> Result<Self, OtpError> {
        if uri.len() > MAX_URI_BYTES
            || !uri.bytes().all(|b| b.is_ascii_graphic())
            || uri.contains('#')
            || uri.match_indices('%').any(|(index, _)| {
                !uri.as_bytes()
                    .get(index..)
                    .and_then(|suffix| suffix.get(1..3))
                    .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))
            })
        {
            return Err(INVALID);
        }
        let (_, query) = uri
            .strip_prefix("otpauth://totp/")
            .and_then(|body| body.split_once('?'))
            .ok_or(INVALID)?;
        let (mut seed, mut digits, mut period, mut algorithm, mut issuer) =
            (None, None, None, None, None);
        for part in query.split('&') {
            let (key, value) = part.split_once('=').ok_or(INVALID)?;
            let field = match key {
                "secret" => &mut seed,
                "digits" => &mut digits,
                "period" => &mut period,
                "algorithm" => &mut algorithm,
                "issuer" => &mut issuer,
                _ => return Err(INVALID),
            };
            if field.replace(value).is_some() {
                return Err(INVALID);
            }
        }
        Ok(Self {
            seed: seed.ok_or(INVALID)?,
            encoding: Some(&BASE32_UNPADDED),
            digits,
            period,
            algorithm,
            uri: true,
        })
    }

    fn generate(self, time: u64) -> Result<(Zeroizing<String>, u64), OtpError> {
        let digits = number(self.digits, 6)?;
        let period = u64::from(number(self.period, 30)?);
        if !(6..=8).contains(&digits) || !(1..=300).contains(&period) || time > MAX_UNIX_SECONDS {
            return Err(INVALID);
        }
        if self.seed.len() > MAX_SEED_BYTES * 6 {
            return Err(INVALID);
        }
        let unescaped;
        let mut encoded_seed = self.seed.as_bytes();
        if self.uri && self.seed.contains('%') {
            let mut bytes = Zeroizing::new(Vec::with_capacity(self.seed.len()));
            bytes.extend(percent_decode_str(self.seed));
            unescaped = bytes;
            encoded_seed = &unescaped;
        }
        let mut seed = Zeroizing::new([0u8; MAX_SEED_BYTES + 4]);
        let len = match self.encoding {
            Some(encoding) => {
                let padded;
                let encoding = if encoding == &BASE32_UNPADDED && encoded_seed.ends_with(b"=") {
                    let mut bytes = Zeroizing::new(Vec::with_capacity(encoded_seed.len()));
                    bytes.extend(encoded_seed.iter().map(u8::to_ascii_uppercase));
                    padded = bytes;
                    encoded_seed = &padded;
                    &BASE32
                } else {
                    encoding
                };
                let capacity = encoding
                    .decode_len(encoded_seed.len())
                    .map_err(OtpError::from)?;
                let buffer = seed.get_mut(..capacity).ok_or(INVALID)?;
                encoding
                    .decode_mut(encoded_seed, buffer)
                    .map_err(OtpError::from)?
            }
            None => {
                seed.get_mut(..encoded_seed.len())
                    .ok_or(INVALID)?
                    .copy_from_slice(encoded_seed);
                encoded_seed.len()
            }
        };
        if !(1..=MAX_SEED_BYTES).contains(&len) {
            return Err(INVALID);
        }
        let seed = seed.get(..len).ok_or(INVALID)?;
        let code = match self.algorithm.unwrap_or("SHA1") {
            "SHA1" => totp_custom::<Sha1>(period, digits, seed, time),
            "SHA256" => totp_custom::<Sha256>(period, digits, seed, time),
            "SHA512" => totp_custom::<Sha512>(period, digits, seed, time),
            _ => return Err(INVALID),
        };
        Ok((
            Zeroizing::new(code),
            time.checked_add(period)
                .and_then(|end| end.checked_sub(time.checked_rem(period)?))
                .ok_or(INVALID)?,
        ))
    }
}

fn number(value: Option<&str>, default: u32) -> Result<u32, OtpError> {
    match value {
        None => Ok(default),
        Some(text) if text.len() <= 3 && text.bytes().all(|byte| byte.is_ascii_digit()) => {
            text.parse().map_err(OtpError::from)
        }
        Some(_) => Err(INVALID),
    }
}

pub(crate) fn generate(entry: &Entry, time: u64) -> Result<(Zeroizing<String>, u64), OtpError> {
    Settings::from_entry(entry)?.generate(time)
}

#[cfg(any(
    all(target_os = "macos", feature = "synthetic-editor"),
    all(target_os = "ios", feature = "mobile-created-vault"),
    feature = "windows-created-draft"
))]
pub(crate) fn created_edit_needed(entry: &Entry, uri: Option<&str>) -> Result<bool, OtpError> {
    // The created editor owns only the standard lowercase otp field.
    if entry
        .fields
        .keys()
        .any(|key| key == "OTP" || key.starts_with("TimeOtp-"))
    {
        return Err(INVALID);
    }
    let current = entry.fields.get(keepass::db::fields::OTP);
    if let Some(uri) = uri {
        validate_created_uri(uri)?;
        Ok(!current.is_some_and(|old| old.is_protected() && old.as_str() == uri))
    } else {
        Ok(current.is_some())
    }
}

#[cfg(any(
    all(target_os = "macos", feature = "synthetic-editor"),
    all(target_os = "ios", feature = "mobile-created-vault"),
    feature = "windows-created-draft"
))]
pub(crate) fn validate_created_uri(uri: &str) -> Result<(), OtpError> {
    uri.strip_prefix("otpauth://totp/")
        .and_then(|body| body.split_once('?'))
        .map(|(label, _)| label)
        .filter(|label| !label.is_empty() && !label.contains('/'))
        .ok_or(INVALID)?;
    Settings::from_uri(uri)?.generate(0)?;
    Ok(())
}

#[cfg(all(target_os = "macos", feature = "synthetic-editor"))]
pub(crate) fn fixture_provisioning_uri(
    label: &str,
    issuer: &str,
    seed: &[u8],
    algorithm: &str,
    digits: u32,
) -> Result<Zeroizing<String>, OtpError> {
    use data_encoding::BASE32_NOPAD;
    use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
    use std::fmt::Write;

    if !(1..=MAX_SEED_BYTES).contains(&seed.len()) {
        return Err(INVALID);
    }
    let mut encoded = Zeroizing::new(vec![0; BASE32_NOPAD.encode_len(seed.len())]);
    BASE32_NOPAD.encode_mut(seed, &mut encoded);
    let encoded = std::str::from_utf8(&encoded).map_err(OtpError::from)?;
    // Reserve before copying the seed so growth cannot move a buffer containing it.
    let mut uri = Zeroizing::new(String::with_capacity(MAX_URI_BYTES));
    write!(
        uri,
        "otpauth://totp/{}?issuer={}&algorithm={algorithm}&digits={digits}&period=30",
        utf8_percent_encode(label, NON_ALPHANUMERIC),
        utf8_percent_encode(issuer, NON_ALPHANUMERIC)
    )
    .map_err(OtpError::from)?;
    let uri_length = uri
        .len()
        .checked_add("&secret=".len())
        .and_then(|length| length.checked_add(encoded.len()));
    if uri_length.is_none_or(|length| length > MAX_URI_BYTES) {
        return Err(INVALID);
    }
    uri.push_str("&secret=");
    uri.push_str(encoded);
    validate_created_uri(&uri)?;
    Ok(uri)
}

#[cfg(test)]
mod tests {
    #[test]
    fn diagnostics_retain_only_closed_otp_cause_categories() -> std::io::Result<()> {
        use data_encoding::{DecodeError, DecodeKind, DecodePartial};
        for (kind, cause) in [
            (DecodeKind::Length, OtpFailureCause::SeedLength),
            (DecodeKind::Symbol, OtpFailureCause::SeedSymbol),
            (DecodeKind::Trailing, OtpFailureCause::SeedTrailing),
            (DecodeKind::Padding, OtpFailureCause::SeedPadding),
        ] {
            let error = OtpError::from(DecodeError {
                position: 12345,
                kind,
            });
            assert!(!format!("{error:?}").contains("12345"));
            assert_eq!(error, OtpError::Invalid(cause));
        }
        let partial = OtpError::from(DecodePartial {
            read: 12344,
            written: 12343,
            error: DecodeError {
                position: 12345,
                kind: DecodeKind::Symbol,
            },
        });
        assert_eq!(partial, OtpError::Invalid(OtpFailureCause::SeedSymbol));
        let debug = format!("{partial:?}");
        assert!(!debug.contains("1234"));
        let number = ""
            .parse::<u32>()
            .err()
            .ok_or_else(|| std::io::Error::other("Synthetic numeric error unavailable"))?;
        assert_eq!(
            OtpError::from(number),
            OtpError::Invalid(OtpFailureCause::NumericSetting)
        );
        let synthetic_bytes = vec![0xff];
        let encoding = std::str::from_utf8(&synthetic_bytes)
            .err()
            .ok_or_else(|| std::io::Error::other("Synthetic encoding error unavailable"))?;
        assert_eq!(
            OtpError::from(encoding),
            OtpError::Invalid(OtpFailureCause::ProvisioningEncoding)
        );
        assert_eq!(
            OtpError::from(std::fmt::Error),
            OtpError::Invalid(OtpFailureCause::ProvisioningFormatting)
        );
        Ok(())
    }

    use super::*;
    use keepass::Database;

    #[cfg(any(
        all(target_os = "macos", feature = "synthetic-editor"),
        all(target_os = "ios", feature = "mobile-created-vault"),
        feature = "windows-created-draft"
    ))]
    #[test]
    fn created_enrollment_detects_noops_and_refuses_conflicts() -> std::io::Result<()> {
        let mut db = Database::new();
        let mut root = db.root_mut();
        let mut entry = root.add_entry();
        let uri = "otpauth://totp/Synthetic?secret=MY";
        assert!(
            created_edit_needed(&entry, Some(uri)).map_err(|error| std::io::Error::other(
                format!("Read synthetic edit-needed result: {error:?}")
            ))?
        );
        assert!(
            !created_edit_needed(&entry, None).map_err(|error| std::io::Error::other(format!(
                "Read synthetic edit-needed result: {error:?}"
            )))?
        );
        entry.set_unprotected(keepass::db::fields::OTP, uri);
        assert!(
            created_edit_needed(&entry, Some(uri)).map_err(|error| std::io::Error::other(
                format!("Read synthetic edit-needed result: {error:?}")
            ))?
        );
        entry.set_protected(keepass::db::fields::OTP, uri);
        assert!(
            !created_edit_needed(&entry, Some(uri)).map_err(|error| std::io::Error::other(
                format!("Read synthetic edit-needed result: {error:?}")
            ))?
        );
        assert!(
            created_edit_needed(&entry, None).map_err(|error| std::io::Error::other(format!(
                "Read synthetic edit-needed result: {error:?}"
            )))?
        );
        assert!(created_edit_needed(&entry, Some("otpauth://totp/Synthetic?secret=MZ")).is_err());
        assert_eq!(entry.get_raw_otp_value(), Some(uri));
        entry.set_unprotected("TimeOtp-Period", "30");
        assert!(created_edit_needed(&entry, None).is_err());
        assert_eq!(entry.get_raw_otp_value(), Some(uri));
        assert_eq!(entry.get("TimeOtp-Period"), Some("30"));
        Ok(())
    }

    #[test]
    fn matches_rfc_6238_appendix_b() -> Result<(), OtpError> {
        let mut db = Database::new();
        let mut root = db.root_mut();
        let mut entry = root.add_entry();
        entry.set_unprotected("TimeOtp-Length", "8");
        for (algorithm, seed, expected) in [
            (
                "HMAC-SHA-1",
                "12345678901234567890",
                [
                    "94287082", "07081804", "14050471", "89005924", "69279037", "65353130",
                ],
            ),
            (
                "HMAC-SHA-256",
                "12345678901234567890123456789012",
                [
                    "46119246", "68084774", "67062674", "91819424", "90698825", "77737706",
                ],
            ),
            (
                "HMAC-SHA-512",
                "1234567890123456789012345678901234567890123456789012345678901234",
                [
                    "90693936", "25091201", "99943326", "93441116", "38618901", "47863826",
                ],
            ),
        ] {
            entry.set_protected("TimeOtp-Secret", seed);
            entry.set_unprotected("TimeOtp-Algorithm", algorithm);
            let times = [
                59,
                1_111_111_109,
                1_111_111_111,
                1_234_567_890,
                2_000_000_000,
                20_000_000_000,
            ];
            for (time, expected) in times.into_iter().zip(expected) {
                let (code, expires) = generate(&entry, time)?;
                assert_eq!(code.as_str(), expected);
                assert_eq!(expires, (time / 30 + 1) * 30);
            }
        }
        Ok(())
    }

    #[test]
    fn accepts_standard_encodings_and_custom_period() -> Result<(), OtpError> {
        let mut db = Database::new();
        let mut root = db.root_mut();
        let mut entry = root.add_entry();
        entry.set_unprotected("TimeOtp-Period", "60");
        for (field, seed) in [
            (
                "TimeOtp-Secret-Hex",
                "3132333435363738393031323334353637383930",
            ),
            ("TimeOtp-Secret-Base32", "gezdgnbvgy3tqojqgezdgnbvgy3tqojq"),
            ("TimeOtp-Secret-Base64", "MTIzNDU2Nzg5MDEyMzQ1Njc4OTA="),
        ] {
            entry.set_protected(field, seed);
            let (code, expires) = generate(&entry, 60)?;
            assert_eq!((code.as_str(), expires), ("287082", 120));
            entry.fields.remove(field);
        }

        let mut uri_entry = root.add_entry();
        uri_entry.set_protected(
            "OTP",
            "otpauth://totp/Synthetic?secret=MY%3D%3D%3D%3D%3D%3D",
        );
        assert_eq!(generate(&uri_entry, 60)?.0.len(), 6);
        Ok(())
    }

    #[test]
    fn rejects_missing_conflicting_and_invalid_settings() {
        let mut db = Database::new();
        let mut root = db.root_mut();
        let mut entry = root.add_entry();
        assert!(matches!(generate(&entry, 59), Err(Absent)));
        let seed = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        let prefix = format!("otpauth://totp/Synthetic?secret={seed}");
        for uri in [
            format!("otpauth://hotp/Synthetic?secret={seed}&counter=1"),
            "https://totp/Synthetic?secret=MY".into(),
            "otpauth://totp/Synthetic?secret=".into(),
            "otpauth://totp/Synthetic?secret=MZ".into(),
            "otpauth://totp/Synthetic?secret=MY%3".into(),
            format!("{prefix}&secret={seed}"),
            format!("{prefix}&period=0"),
            format!("{prefix}&period=301"),
            format!("{prefix}&digits=9"),
            format!("{prefix}&algorithm=SHA3"),
            format!("{prefix}&encoder=steam"),
            format!("{prefix}&counter=9"),
            format!("{prefix}#fragment"),
            format!("{prefix}&issuer={}", "A".repeat(MAX_URI_BYTES)),
            format!("otpauth://totp/Synthetic?secret={}", "A".repeat(208)),
        ] {
            entry.set_protected("otp", uri);
            assert!(matches!(generate(&entry, 59), Err(OtpError::Invalid(_))));
        }
        entry.set_protected("otp", prefix);
        assert!(matches!(
            generate(&entry, u64::MAX),
            Err(OtpError::Invalid(_))
        ));
        entry.set_protected("TimeOtp-Secret-Base32", seed);
        assert!(matches!(generate(&entry, 59), Err(OtpError::Invalid(_))));
        entry.fields.remove("otp");
        entry.set_protected("TimeOtp-Secret", "other");
        assert!(matches!(generate(&entry, 59), Err(OtpError::Invalid(_))));
    }
}
