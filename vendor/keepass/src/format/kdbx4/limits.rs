//! CommonSafe's resource ceilings for KDBX 4 reads.
use std::io::{self, Read};

use flate2::read::GzDecoder;
use quick_xml::{events::Event, Reader};
use zeroize::Zeroizing;

use crate::config::{CompressionConfig, KdfConfig};

/// Maximum ciphertext size accepted by the KDBX 4 reader.
pub const MAX_KDBX4_FILE_BYTES: usize = 32 * 1024 * 1024;
pub(super) const MAX_HEADER_BYTES: usize = 64 * 1024;
pub(super) const MAX_ATTACHMENTS: usize = 128;
pub(super) const MAX_ATTACHMENT_BYTES: usize = 16 * 1024 * 1024;
const MAX_EXPANDED_BYTES: usize = 64 * 1024 * 1024;
const MAX_XML_BYTES: usize = 16 * 1024 * 1024;
const MAX_XML_DEPTH: usize = 48;
const MAX_XML_EVENTS: usize = 400_000;
const MIB: u64 = 1024 * 1024;

pub(super) fn rejected() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "KDBX exceeds the supported resource profile")
}

pub(super) fn check_kdf(config: &KdfConfig, seed_len: usize) -> io::Result<()> {
    let allowed = match config {
        KdfConfig::Aes { rounds } => (1..=10_000_000).contains(rounds) && seed_len == 32,
        KdfConfig::Argon2 { memory, iterations, parallelism, .. }
        | KdfConfig::Argon2id { memory, iterations, parallelism, .. } => {
            (8..=64).contains(&seed_len)
                && (1..=8).contains(parallelism)
                && (1..=64).contains(iterations)
                && *memory % 1024 == 0
                && (u64::from(*parallelism) * 8192..=128 * MIB).contains(memory)
                && memory.checked_mul(*iterations).is_some_and(|work| work <= 512 * MIB)
        }
    };
    if allowed { Ok(()) } else { Err(rejected()) }
}

pub(super) fn check_cancelled(cancelled: &mut dyn FnMut() -> bool) -> io::Result<()> {
    if cancelled() {
        Err(io::Error::other("KDBX open cancelled"))
    } else {
        Ok(())
    }
}

fn read_bounded(
    mut reader: impl Read,
    limit: usize,
    cancelled: &mut dyn FnMut() -> bool,
) -> io::Result<Zeroizing<Vec<u8>>> {
    let mut bytes = Zeroizing::new(Vec::new());
    let mut chunk = Zeroizing::new([0; 16 * 1024]);
    loop {
        check_cancelled(cancelled)?;
        let requested = chunk.len().min(limit - bytes.len() + 1);
        let count = match reader.read(&mut chunk[..requested]) {
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if count == 0 {
            return Ok(bytes);
        }
        if count > limit - bytes.len() {
            return Err(rejected());
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
}

pub(super) fn decompress(
    config: &CompressionConfig,
    input: &[u8],
    cancelled: &mut dyn FnMut() -> bool,
) -> io::Result<Zeroizing<Vec<u8>>> {
    match config {
        CompressionConfig::None => read_bounded(input, MAX_EXPANDED_BYTES, cancelled),
        CompressionConfig::GZip => read_bounded(GzDecoder::new(input), MAX_EXPANDED_BYTES, cancelled),
    }
}

pub(super) fn check_xml(xml: &[u8], cancelled: &mut dyn FnMut() -> bool) -> io::Result<()> {
    if xml.len() > MAX_XML_BYTES {
        return Err(rejected());
    }
    let mut reader = Reader::from_reader(xml);
    let mut depth = 0_usize;
    for event_index in 0..MAX_XML_EVENTS {
        if event_index % 256 == 0 {
            check_cancelled(cancelled)?;
        }
        match reader.read_event().map_err(io::Error::other)? {
            Event::Start(_) => {
                depth += 1;
                if depth > MAX_XML_DEPTH {
                    return Err(rejected());
                }
            }
            Event::Empty(_) if depth == MAX_XML_DEPTH => return Err(rejected()),
            Event::End(_) => depth = depth.checked_sub(1).ok_or_else(rejected)?,
            Event::DocType(_) => return Err(rejected()),
            Event::Eof if depth == 0 => return Ok(()),
            Event::Eof => return Err(rejected()),
            _ => {}
        }
    }
    Err(rejected())
}
