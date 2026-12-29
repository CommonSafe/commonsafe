//! Closed in-memory envelope for the fictional OOXML profile, not an extractor.
//! Accept only contiguous, ordinary ZIP32 stored/Deflate members without flags
//! that change layout. Codec and CRC come from the already locked flate2.

use super::*;
use flate2::{Crc, Decompress, FlushDecompress, Status};

const MAX_MEMBERS: usize = 16;
const EOCD: u32 = 0x0605_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;

pub(super) type Parts<'a> = BTreeMap<&'a str, Zeroizing<Vec<u8>>>;

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], XlsxError> {
        let (slice, rest) = self.0.split_at_checked(len).ok_or(XlsxError::Package)?;
        self.0 = rest;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], XlsxError> {
        let (chunk, rest) = self.0.split_first_chunk().ok_or(XlsxError::Package)?;
        self.0 = rest;
        Ok(*chunk)
    }

    fn u16(&mut self) -> Result<u16, XlsxError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, XlsxError> {
        Ok(u32::from_le_bytes(self.array()?))
    }
}

#[derive(PartialEq, Eq)]
struct Header {
    required: u16,
    flags: u16,
    method: u16,
    time: u16,
    date: u16,
    crc: u32,
    packed: usize,
    size: usize,
}

#[deny(clippy::indexing_slicing)]
impl Header {
    fn read(cursor: &mut Bytes<'_>) -> Result<Self, XlsxError> {
        let result = Self {
            required: cursor.u16()?,
            flags: cursor.u16()?,
            method: cursor.u16()?,
            time: cursor.u16()?,
            date: cursor.u16()?,
            crc: cursor.u32()?,
            packed: cursor.u32()? as usize,
            size: cursor.u32()? as usize,
        };
        if !matches!((result.required, result.method), (10 | 20, 0) | (20, 8))
            || result.flags & !0x0800 != 0
            || (result.method == 0 && result.packed != result.size)
        {
            return Err(XlsxError::Unsupported);
        }
        if !(1..=MAX_PART_BYTES).contains(&result.size) || result.packed > MAX_INPUT {
            return Err(XlsxError::Limit);
        }
        Ok(result)
    }

    #[deny(clippy::arithmetic_side_effects, clippy::map_err_ignore)]
    fn decode(&self, bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>, XlsxError> {
        let output_size = self.size.checked_add(1).ok_or(XlsxError::Limit)?;
        let mut out = Zeroizing::new(vec![0; output_size]);
        if self.method == 0 {
            let destination = out
                .get_mut(..self.size)
                .filter(|output| output.len() == bytes.len())
                .ok_or(XlsxError::Package)?;
            destination.copy_from_slice(bytes);
        } else {
            let mut decoder = Decompress::new(false);
            let status = decoder
                .decompress(bytes, &mut out, FlushDecompress::Finish)
                .map_err(|error| {
                    if error.needs_dictionary().is_some() {
                        XlsxError::DeflateDictionary
                    } else {
                        XlsxError::Deflate
                    }
                })?;
            if status != Status::StreamEnd
                || decoder.total_in() != bytes.len() as u64
                || decoder.total_out() != self.size as u64
            {
                return Err(XlsxError::Package);
            }
        }
        out.truncate(self.size);
        let mut crc = Crc::new();
        crc.update(&out);
        if crc.sum() != self.crc {
            return Err(XlsxError::Package);
        }
        Ok(out)
    }
}

pub(super) fn safe_path(path: &str) -> bool {
    (1..=160).contains(&path.len())
        && path.split('/').all(|segment| {
            !segment.is_empty()
                && !segment.starts_with('.')
                && !segment.ends_with('.')
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        })
}

struct Member<'a> {
    name: &'a str,
    offset: usize,
    header: Header,
}

#[deny(clippy::arithmetic_side_effects, clippy::map_err_ignore)]
pub(super) fn read(input: &[u8]) -> Result<Parts<'_>, XlsxError> {
    if input.len() > MAX_INPUT {
        return Err(XlsxError::Limit);
    }
    let end_at = input.len().checked_sub(22).ok_or(XlsxError::Package)?;
    let (body, end) = input.split_at(end_at);
    let mut end = Bytes(end);
    if end.u32()? != EOCD || end.u16()? != 0 || end.u16()? != 0 {
        return Err(XlsxError::Unsupported);
    }
    let entries = usize::from(end.u16()?);
    if entries != usize::from(end.u16()?) {
        return Err(XlsxError::Unsupported);
    }
    if !(1..=MAX_MEMBERS).contains(&entries) {
        return Err(XlsxError::Limit);
    }
    let size = end.u32()? as usize;
    let offset = end.u32()? as usize;
    if end.u16()? != 0 || offset.checked_add(size) != Some(end_at) {
        return Err(XlsxError::Package);
    }
    let (local, central) = body.split_at_checked(offset).ok_or(XlsxError::Package)?;
    let mut central = Bytes(central);
    let mut names = BTreeSet::new();
    let mut members = Vec::with_capacity(entries);
    let mut remaining = MAX_INPUT;
    for _ in 0..entries {
        if central.u32()? != CENTRAL {
            return Err(XlsxError::Package);
        }
        let _origin = central.u16()?;
        let header = Header::read(&mut central)?;
        let length = central.u16()? as usize;
        // No extras, comment, cross-disk reference, or volume/directory bits.
        if central.u16()? != 0 || central.u16()? != 0 || central.u16()? != 0 {
            return Err(XlsxError::Unsupported);
        }
        let _internal = central.u16()?;
        let attributes = central.u32()?;
        if attributes & 0x18 != 0 || !matches!((attributes >> 16) & 0xf000, 0 | 0x8000) {
            return Err(XlsxError::Unsupported);
        }
        let offset = central.u32()? as usize;
        let name =
            std::str::from_utf8(central.take(length)?).map_err(XlsxError::PartNameEncoding)?;
        if (!matches!(name, "[Content_Types].xml" | "_rels/.rels") && !safe_path(name))
            || !names.insert(name.to_ascii_lowercase())
        {
            return Err(XlsxError::Package);
        }
        remaining = remaining.checked_sub(header.size).ok_or(XlsxError::Limit)?;
        members.push(Member {
            name,
            offset,
            header,
        });
    }
    if !central.0.is_empty() {
        return Err(XlsxError::Package);
    }
    members.sort_by_key(|member| member.offset);
    let mut cursor = Bytes(local);
    let mut checked = Vec::with_capacity(entries);
    for member in members {
        if local.len().checked_sub(cursor.0.len()) != Some(member.offset)
            || cursor.u32()? != LOCAL
            || Header::read(&mut cursor)? != member.header
        {
            return Err(XlsxError::Package);
        }
        let length = cursor.u16()? as usize;
        if cursor.u16()? != 0 || cursor.take(length)? != member.name.as_bytes() {
            return Err(XlsxError::Package);
        }
        let bytes = cursor.take(member.header.packed)?;
        checked.push((member, bytes));
    }
    if !cursor.0.is_empty() {
        return Err(XlsxError::Package);
    }
    checked
        .into_iter()
        .map(|(member, bytes)| Ok((member.name, member.header.decode(bytes)?)))
        .collect()
}
