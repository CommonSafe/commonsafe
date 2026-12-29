//! Validate header data before the write path can discard or normalize it.
use std::{convert::TryInto, io};

use crate::format::{variant_dictionary::VariantDictionary, DatabaseVersion};

use super::{
    KDBX4InnerHeader, KDBX4OuterHeader, HEADER_COMPRESSION_ID, HEADER_ENCRYPTION_IV, HEADER_END,
    HEADER_KDF_PARAMS, HEADER_MASTER_SEED, HEADER_MASTER_SEED_SIZE, HEADER_OUTER_ENCRYPTION_ID,
    HEADER_PUBLIC_CUSTOM_DATA, INNER_HEADER_BINARY_ATTACHMENTS, INNER_HEADER_END,
    INNER_HEADER_RANDOM_STREAM_ID, INNER_HEADER_RANDOM_STREAM_KEY,
};

fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Authenticated KDBX header is outside the lossless write profile",
    )
}

pub(super) fn check_outer(raw: &[u8], header: &KDBX4OuterHeader) -> io::Result<()> {
    let fields = raw
        .get(DatabaseVersion::get_version_header_size()..)
        .ok_or_else(unsupported)?;
    check_fields(fields, HEADER_END, None, |kind, value| {
        match kind {
            // The writer emits the empty form. The standard four-byte outer
            // terminator is also unambiguous and carries no user data.
            HEADER_END => value.is_empty() || value == b"\r\n\r\n",
            HEADER_OUTER_ENCRYPTION_ID => value.len() == 16,
            HEADER_COMPRESSION_ID => value.len() == 4,
            HEADER_MASTER_SEED => value.len() == HEADER_MASTER_SEED_SIZE,
            HEADER_ENCRYPTION_IV => value.len() == header.outer_cipher_config.get_iv_size(),
            HEADER_PUBLIC_CUSTOM_DATA => VariantDictionary::parse_for_write(value).is_ok(),
            HEADER_KDF_PARAMS => VariantDictionary::parse_for_write(value).is_ok_and(|supplied| {
                supplied == header.kdf_config.to_variant_dictionary(&header.kdf_seed)
            }),
            _ => false,
        }
    })
}

pub(super) fn check_inner(raw: &[u8], header: &KDBX4InnerHeader) -> io::Result<()> {
    check_fields(
        raw,
        INNER_HEADER_END,
        Some(INNER_HEADER_BINARY_ATTACHMENTS),
        |kind, value| match kind {
            INNER_HEADER_END => value.is_empty(),
            INNER_HEADER_RANDOM_STREAM_ID => value.len() == 4,
            INNER_HEADER_RANDOM_STREAM_KEY => header
                .inner_random_stream
                .accepts_write_seed_size(value.len()),
            INNER_HEADER_BINARY_ATTACHMENTS => matches!(value.first(), Some(0 | 1)),
            _ => false,
        },
    )
}

// The ordinary parser already established the required fields and enforced
// resource limits. Inspect their original bounded slices for loss on write.
fn check_fields(
    mut raw: &[u8],
    end_kind: u8,
    repeatable: Option<u8>,
    mut supported: impl FnMut(u8, &[u8]) -> bool,
) -> io::Result<()> {
    let mut seen = [false; 256];
    while let Some((&kind, field)) = raw.split_first() {
        let (length, remainder) = field.split_at_checked(4).ok_or_else(unsupported)?;
        let length = u32::from_le_bytes(length.try_into().map_err(|_| unsupported())?) as usize;
        let (value, rest) = remainder.split_at_checked(length).ok_or_else(unsupported)?;
        let seen_kind = &mut seen[usize::from(kind)];
        if (*seen_kind && repeatable != Some(kind)) || !supported(kind, value) {
            return Err(unsupported());
        }
        *seen_kind = true;
        if kind == end_kind {
            return if rest.is_empty() {
                Ok(())
            } else {
                Err(unsupported())
            };
        }
        raw = rest;
    }
    Err(unsupported())
}
