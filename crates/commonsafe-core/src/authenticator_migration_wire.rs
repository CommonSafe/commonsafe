//! Bounded version-1 subset of the Aegis interoperability schema. A caller
//! supplies already-decoded QR text. All secret-bearing owners are zeroizing.

use data_encoding::BASE64;
use percent_encoding::percent_decode_str;
use zeroize::Zeroizing;

pub(super) const MAX_RECORDS: usize = 64;
const MAX_PARTS: usize = 8;
const MAX_PART_RECORDS: usize = 16;
const MAX_URI: usize = 24 * 1024;
const MAX_PROTOBUF: usize = 6144;
const MAX_LABEL: usize = 128;
const PREFIX: &str = "otpauth-migration://offline?data=";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    Wire,
    WireCause(WireCause),
    Limit,
    Unsupported,
    UnsupportedOtp(crate::totp::OtpError),
    ConflictingBatch,
    DuplicateRecord,
    Incomplete,
    Destination,
    DestinationIo(std::io::ErrorKind),
    DestinationVault(crate::redacted_vault_error::VaultFailureCategory),
    Review,
    Cancelled,
    Storage,
    StorageIo(std::io::ErrorKind),
}

/// Intentionally payload-free wire diagnostics: never retain bytes, offsets, or decoded values.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum WireCause {
    EncodingLength,
    EncodingSymbol,
    EncodingTrailing,
    EncodingPadding,
    IntegerRange,
    TextEncoding,
}

impl From<data_encoding::DecodeError> for Error {
    fn from(error: data_encoding::DecodeError) -> Self {
        use data_encoding::DecodeKind;
        Self::WireCause(match error.kind {
            DecodeKind::Length => WireCause::EncodingLength,
            DecodeKind::Symbol => WireCause::EncodingSymbol,
            DecodeKind::Trailing => WireCause::EncodingTrailing,
            DecodeKind::Padding => WireCause::EncodingPadding,
        })
    }
}

impl From<data_encoding::DecodePartial> for Error {
    fn from(error: data_encoding::DecodePartial) -> Self {
        error.error.into()
    }
}

impl From<std::num::TryFromIntError> for Error {
    fn from(_: std::num::TryFromIntError) -> Self {
        Self::WireCause(WireCause::IntegerRange)
    }
}

impl From<std::str::Utf8Error> for Error {
    fn from(_: std::str::Utf8Error) -> Self {
        Self::WireCause(WireCause::TextEncoding)
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Record {
    pub(super) name: Zeroizing<String>,
    pub(super) issuer: Zeroizing<String>,
    pub(super) seed: Zeroizing<Vec<u8>>,
    pub(super) algorithm: &'static str,
    pub(super) digits: u32,
}

struct Part {
    id: i32,
    count: usize,
    index: usize,
    records: Vec<Record>,
}

#[derive(Default)]
pub(super) struct Batch {
    identity: Option<(i32, usize)>,
    parts: [Option<Vec<Record>>; MAX_PARTS],
}

impl Batch {
    pub(super) fn receive(&mut self, uri: &str) -> Result<(), Error> {
        let part = decode(uri)?;
        let identity = (part.id, part.count);
        if self.identity.is_some_and(|old| old != identity) {
            return Err(Error::ConflictingBatch);
        }
        if let Some(old) = self.parts.get(part.index).ok_or(Error::Wire)? {
            return if *old == part.records {
                Ok(())
            } else {
                Err(Error::ConflictingBatch)
            };
        }
        let prior = self.parts.iter().flatten().flatten();
        let total = prior
            .clone()
            .count()
            .checked_add(part.records.len())
            .ok_or(Error::Limit)?;
        if total > MAX_RECORDS {
            return Err(Error::Limit);
        }
        for (index, record) in part.records.iter().enumerate() {
            let earlier = part.records.get(..index).ok_or(Error::Wire)?;
            if earlier.contains(record) || prior.clone().any(|old| old == record) {
                return Err(Error::DuplicateRecord);
            }
        }
        let slot = self.parts.get_mut(part.index).ok_or(Error::Wire)?;
        self.identity = Some(identity);
        *slot = Some(part.records);
        Ok(())
    }

    pub(super) fn progress(&self) -> (u32, u32) {
        let count = self
            .identity
            .and_then(|(_, count)| u32::try_from(count).ok())
            .unwrap_or_default();
        let mask = self
            .parts
            .iter()
            .enumerate()
            .fold(0, |mask, (index, part)| {
                mask | (u32::from(part.is_some()) << index)
            });
        (count, mask)
    }

    pub(super) fn complete(&self) -> Result<Vec<&Record>, Error> {
        let (_, count) = self.identity.ok_or(Error::Incomplete)?;
        let parts = self.parts.get(..count).ok_or(Error::Incomplete)?;
        if parts.iter().any(Option::is_none) {
            return Err(Error::Incomplete);
        }
        Ok(parts.iter().flatten().flatten().collect())
    }
}

fn decode(uri: &str) -> Result<Part, Error> {
    if uri.len() > MAX_URI {
        return Err(Error::Limit);
    }
    let text = uri.strip_prefix(PREFIX).ok_or(Error::Wire)?;
    if text.is_empty()
        || !text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=' | b'%'))
        || text.match_indices('%').any(|(offset, _)| {
            !text
                .as_bytes()
                .get(offset..)
                .and_then(|suffix| suffix.get(1..3))
                .is_some_and(|pair| pair.iter().all(u8::is_ascii_hexdigit))
        })
    {
        return Err(Error::Wire);
    }
    let mut base64 = Zeroizing::new(Vec::with_capacity(text.len()));
    base64.extend(percent_decode_str(text));
    let capacity = BASE64.decode_len(base64.len()).map_err(Error::from)?;
    if capacity > MAX_PROTOBUF {
        return Err(Error::Limit);
    }
    let mut bytes = Zeroizing::new(vec![0; capacity]);
    let used = BASE64
        .decode_mut(&base64, &mut bytes)
        .map_err(Error::from)?;
    part(bytes.get(..used).ok_or(Error::Wire)?)
}

struct Wire<'a>(&'a [u8]);

impl<'a> Wire<'a> {
    fn number(&mut self) -> Result<u64, Error> {
        let mut value = 0;
        for shift in (0..70).step_by(7) {
            let (&byte, tail) = self.0.split_first().ok_or(Error::Wire)?;
            self.0 = tail;
            if (shift == 63 && byte > 1) || (shift != 0 && byte == 0) {
                return Err(Error::Wire);
            }
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(value);
            }
        }
        Err(Error::Wire)
    }

    fn bytes(&mut self) -> Result<&'a [u8], Error> {
        let size = usize::try_from(self.number()?).map_err(Error::from)?;
        let (value, tail) = self.0.split_at_checked(size).ok_or(Error::Wire)?;
        self.0 = tail;
        Ok(value)
    }
}

fn once<T>(slot: &mut Option<T>, value: T) -> Result<(), Error> {
    if slot.is_some() {
        return Err(Error::Wire);
    }
    *slot = Some(value);
    Ok(())
}

fn part(input: &[u8]) -> Result<Part, Error> {
    let mut wire = Wire(input);
    let (mut records, mut version, mut count, mut index, mut id) =
        (Vec::new(), None, None, None, None);
    while !wire.0.is_empty() {
        match wire.number()? {
            10 if records.len() == MAX_PART_RECORDS => return Err(Error::Limit),
            10 => records.push(record(wire.bytes()?)?),
            16 => once(&mut version, wire.number()?)?,
            24 => once(&mut count, wire.number()?)?,
            32 => once(&mut index, wire.number()?)?,
            40 => once(&mut id, wire.number()?)?,
            _ => return Err(Error::Unsupported),
        }
    }
    if version != Some(1) {
        return Err(Error::Unsupported);
    }
    let count = count
        .and_then(|size| usize::try_from(size).ok())
        .filter(|size| (1..=MAX_PARTS).contains(size))
        .ok_or(Error::Limit)?;
    let index = usize::try_from(index.unwrap_or_default()).map_err(Error::from)?;
    // Negative protobuf int32 values are sign-extended into the wire varint.
    let raw_id = id.unwrap_or_default();
    let signed_id = i64::from_ne_bytes(raw_id.to_ne_bytes());
    let Ok(id) = i32::try_from(signed_id) else {
        return Err(Error::Wire);
    };
    if index >= count || (count > 1 && id == 0) || records.is_empty() {
        return Err(Error::Wire);
    }
    Ok(Part {
        id,
        count,
        index,
        records,
    })
}

fn label(bytes: &[u8]) -> Result<&str, Error> {
    if bytes.len() > MAX_LABEL {
        return Err(Error::Limit);
    }
    let value = std::str::from_utf8(bytes).map_err(Error::from)?;
    if value.chars().any(char::is_control)
        || !crate::valid_edit_value(crate::EntryField::Notes, value)
    {
        return Err(Error::Wire);
    }
    Ok(value)
}

fn record(bytes: &[u8]) -> Result<Record, Error> {
    let mut wire = Wire(bytes);
    let (mut seed, mut name, mut issuer, mut algorithm, mut digits, mut kind, mut counter) =
        (None, None, None, None, None, None, None);
    while !wire.0.is_empty() {
        match wire.number()? {
            10 => once(&mut seed, wire.bytes()?)?,
            18 => once(&mut name, label(wire.bytes()?)?)?,
            26 => once(&mut issuer, label(wire.bytes()?)?)?,
            32 => once(&mut algorithm, wire.number()?)?,
            40 => once(&mut digits, wire.number()?)?,
            48 => once(&mut kind, wire.number()?)?,
            56 => once(&mut counter, wire.number()?)?,
            _ => return Err(Error::Unsupported),
        }
    }
    if kind != Some(2) || counter.is_some_and(|counter| counter != 0) {
        return Err(Error::Unsupported);
    }
    let algorithm = match algorithm {
        Some(1) => "SHA1",
        Some(2) => "SHA256",
        Some(3) => "SHA512",
        _ => return Err(Error::Unsupported),
    };
    let digits = match digits {
        Some(1) => 6,
        Some(2) => 8,
        _ => return Err(Error::Unsupported),
    };
    let seed = seed
        .filter(|seed| (1..=128).contains(&seed.len()))
        .ok_or(Error::Limit)?;
    let name = name
        .filter(|name| !name.trim().is_empty())
        .ok_or(Error::Wire)?;
    Ok(Record {
        name: Zeroizing::new(name.to_owned()),
        issuer: Zeroizing::new(issuer.unwrap_or_default().to_owned()),
        seed: Zeroizing::new(seed.to_vec()),
        algorithm,
        digits,
    })
}
