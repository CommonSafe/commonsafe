//! Typed SpreadsheetML parser and restricted test-only workbook package intake.

#[cfg(test)]
use super::validate_mapping;
use super::{
    browser::PresetError, staging::StagingError, Column, Failure, Text, MAX_COLUMNS, MAX_FIELD,
    MAX_INPUT, MAX_ROWS,
};
use quick_xml::{
    events::{attributes::AttrError, BytesStart, Event},
    name::ResolveResult,
    NsReader,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::ErrorKind,
    num::IntErrorKind,
    str::Utf8Error,
};
use zeroize::Zeroizing;

#[cfg(test)]
#[path = "spreadsheet_xlsx_tests.rs"]
mod tests;

#[path = "spreadsheet_xlsx_package.rs"]
pub(super) mod package;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const MAX_PART_BYTES: usize = 512 * 1024;
const MAX_SHEETS: usize = 8;
const MAX_XML_EVENTS: usize = 65_536;
const MAX_XML_DEPTH: usize = 12;
const MAX_SHARED: usize = 4096;
const MAX_STYLES: usize = 256;

type Coordinate = (usize, usize);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum XlsxError {
    Package,
    PartNameEncoding(Utf8Error),
    Deflate,
    DeflateDictionary,
    Selection,
    AuthorizationRejected(WorkbookAuthorizationCause),
    Limit,
    Xml,
    XmlEncoding(Utf8Error),
    XmlRead(XmlReadFailure),
    XmlAttribute(AttrError),
    Unsupported,
    Coordinates,
    Mapping,
    MappingRejected(WorkbookMappingCause),
}

// Closed workbook review causes deliberately retain no field names, text, or error offsets.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum CsvReviewCause {
    Empty,
    Encoding,
    ControlCharacter,
    Limit,
    Syntax,
    Header,
    Width,
    Mapping,
}

impl From<Failure> for CsvReviewCause {
    fn from(error: Failure) -> Self {
        match error {
            Failure::Empty => Self::Empty,
            Failure::Encoding(_) => Self::Encoding,
            Failure::ControlCharacter => Self::ControlCharacter,
            Failure::Limit => Self::Limit,
            Failure::Syntax => Self::Syntax,
            Failure::Header => Self::Header,
            Failure::Width => Self::Width,
            Failure::Mapping => Self::Mapping,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum WorkbookAuthorizationCause {
    Review,
    Preview(CsvReviewCause),
    Destination,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum WorkbookMappingCause {
    Csv(CsvReviewCause),
    ChooseSourceOrMapping,
    HeaderMismatch,
}

impl XlsxError {
    pub(super) fn authorization_rejected(error: StagingError) -> Self {
        Self::AuthorizationRejected(match error {
            StagingError::Review => WorkbookAuthorizationCause::Review,
            StagingError::Preview(error) => WorkbookAuthorizationCause::Preview(error.into()),
            StagingError::Destination => WorkbookAuthorizationCause::Destination,
            #[cfg(test)]
            StagingError::WorkbookPreview(_) | StagingError::WorkbookProjection(_) => {
                WorkbookAuthorizationCause::Review
            }
        })
    }

    pub(super) fn mapping_rejected(error: PresetError) -> Self {
        Self::MappingRejected(match error {
            PresetError::Csv(error) => WorkbookMappingCause::Csv(error.into()),
            PresetError::ChooseSourceOrMapping => WorkbookMappingCause::ChooseSourceOrMapping,
            PresetError::HeaderMismatch => WorkbookMappingCause::HeaderMismatch,
        })
    }

    #[cfg(test)]
    fn columns_rejected(error: Failure) -> Self {
        Self::MappingRejected(WorkbookMappingCause::Csv(error.into()))
    }
}

// Test-only stage reviews preserve the parser's closed class, never raw XML or error offsets.
#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum WorkbookReviewCause {
    Package,
    PartNameEncoding,
    Deflate,
    DeflateDictionary,
    Selection,
    AuthorizationRejected,
    Limit,
    Xml,
    XmlEncoding,
    XmlRead,
    XmlAttribute,
    Unsupported,
    Coordinates,
    Mapping,
    MappingRejected,
}

#[cfg(test)]
impl From<XlsxError> for WorkbookReviewCause {
    fn from(error: XlsxError) -> Self {
        match error {
            XlsxError::Package => Self::Package,
            XlsxError::PartNameEncoding(_) => Self::PartNameEncoding,
            XlsxError::Deflate => Self::Deflate,
            XlsxError::DeflateDictionary => Self::DeflateDictionary,
            XlsxError::Selection => Self::Selection,
            XlsxError::AuthorizationRejected(_) => Self::AuthorizationRejected,
            XlsxError::Limit => Self::Limit,
            XlsxError::Xml => Self::Xml,
            XlsxError::XmlEncoding(_) => Self::XmlEncoding,
            XlsxError::XmlRead(_) => Self::XmlRead,
            XlsxError::XmlAttribute(_) => Self::XmlAttribute,
            XlsxError::Unsupported => Self::Unsupported,
            XlsxError::Coordinates => Self::Coordinates,
            XlsxError::Mapping => Self::Mapping,
            XlsxError::MappingRejected(_) => Self::MappingRejected,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum XmlReadFailure {
    Input(ErrorKind),
    Syntax,
    Structure,
    Encoding,
    Escape,
    Namespace,
}

impl From<quick_xml::Error> for XlsxError {
    fn from(error: quick_xml::Error) -> Self {
        // The reader can carry worksheet text in errors such as mismatched
        // tag names. Retain the failure class without retaining the payload.
        use quick_xml::Error;
        let failure = match error {
            Error::Io(err) => XmlReadFailure::Input(err.kind()),
            Error::Syntax(_) => XmlReadFailure::Syntax,
            Error::IllFormed(_) => XmlReadFailure::Structure,
            Error::InvalidAttr(err) => return Self::XmlAttribute(err),
            Error::Encoding(_) => XmlReadFailure::Encoding,
            Error::Escape(_) => XmlReadFailure::Escape,
            Error::Namespace(_) => XmlReadFailure::Namespace,
        };
        Self::XmlRead(failure)
    }
}

struct WorkbookParts<'a> {
    sheets: &'a [&'a [u8]],
    shared: Option<&'a [u8]>,
    styles: Option<&'a [u8]>,
}

impl WorkbookParts<'_> {
    fn select(&self, index: usize) -> Result<Sheet, XlsxError> {
        let data = self
            .sheets
            .get(index.checked_sub(1).ok_or(XlsxError::Selection)?)
            .ok_or(XlsxError::Selection)?;
        if self.sheets.len() > MAX_SHEETS {
            return Err(XlsxError::Limit);
        }
        let mut remaining = MAX_INPUT;
        for part in self
            .sheets
            .iter()
            .copied()
            .chain(self.shared)
            .chain(self.styles)
        {
            if part.len() > MAX_PART_BYTES {
                return Err(XlsxError::Limit);
            }
            remaining = remaining.checked_sub(part.len()).ok_or(XlsxError::Limit)?;
        }
        let shared = self
            .shared
            .map(shared_strings)
            .transpose()?
            .unwrap_or_default();
        let formats = self
            .styles
            .map(number_formats)
            .transpose()?
            .unwrap_or_default();
        Sheet::read(data, shared, &formats)
    }
}

struct Node {
    name: String,
    attrs: BTreeMap<String, Text>,
    children: Vec<Node>,
    text: Text,
}

fn valid_char(ch: char) -> bool {
    matches!(ch, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

fn xml_space(text: &str) -> bool {
    text.bytes()
        .all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
}

impl Node {
    #[deny(clippy::map_err_ignore)]
    fn read(tag: &BytesStart<'_>) -> Result<Self, XlsxError> {
        let mut attrs = BTreeMap::new();
        for attr in tag.attributes() {
            let attr = attr.map_err(XlsxError::XmlAttribute)?;
            let name = attr.key.as_ref();
            if name == "xmlns" || name.starts_with("xmlns:") {
                continue;
            }
            let value = Zeroizing::new(
                attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)?
                    .into_owned(),
            );
            if attrs.len() >= 8 || value.len() > MAX_FIELD || !value.chars().all(valid_char) {
                return Err(XlsxError::Xml);
            }
            if attrs.insert(name.to_owned(), value).is_some() {
                return Err(XlsxError::Xml);
            }
        }
        Ok(Self {
            name: tag.local_name().as_ref().to_owned(),
            attrs,
            children: Vec::new(),
            text: Zeroizing::new(String::new()),
        })
    }

    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.get(name).map(|value| value.as_str())
    }

    fn check_attrs(&self, allowed: &[&str]) -> Result<(), XlsxError> {
        if self.attrs.keys().all(|key| allowed.contains(&key.as_str())) {
            Ok(())
        } else {
            Err(XlsxError::Unsupported)
        }
    }

    fn check_container(&self, name: &str, attrs: &[&str]) -> Result<(), XlsxError> {
        self.check_attrs(attrs)?;
        if self.name != name || !xml_space(&self.text) {
            return Err(XlsxError::Unsupported);
        }
        Ok(())
    }

    fn leaf(&self, name: &str, attrs: &[&str]) -> Result<&str, XlsxError> {
        self.check_attrs(attrs)?;
        if self.name != name || !self.children.is_empty() {
            return Err(XlsxError::Unsupported);
        }
        Ok(&self.text)
    }

    fn append(&mut self, text: &str) -> Result<(), XlsxError> {
        let len = self
            .text
            .len()
            .checked_add(text.len())
            .ok_or(XlsxError::Limit)?;
        if len > MAX_FIELD || !text.chars().all(valid_char) {
            return Err(XlsxError::Limit);
        }
        if len > self.text.capacity() {
            let mut buffer = Zeroizing::new(String::with_capacity(len.next_power_of_two()));
            buffer.push_str(&self.text);
            self.text = buffer;
        }
        self.text.push_str(text);
        Ok(())
    }
}

fn xml(bytes: &[u8]) -> Result<Node, XlsxError> {
    xml_at(bytes, MAIN, false)
}

#[deny(clippy::map_err_ignore)]
fn xml_at(bytes: &[u8], allowed: &str, workbook_ids: bool) -> Result<Node, XlsxError> {
    let source = std::str::from_utf8(bytes).map_err(XlsxError::XmlEncoding)?;
    let mut reader = NsReader::from_str(source);
    let mut root = None;
    let mut stack = Vec::<Node>::new();
    let mut declaration = false;
    for _ in 0..MAX_XML_EVENTS {
        let (namespace, event) = reader.read_resolved_event()?;
        let mut finish_node = None;
        match event {
            Event::Start(ref tag) | Event::Empty(ref tag) => {
                if !matches!(namespace, ResolveResult::Bound(ns) if ns.as_ref() == allowed) {
                    return Err(XlsxError::Unsupported);
                }
                if stack.len() == MAX_XML_DEPTH {
                    return Err(XlsxError::Limit);
                }
                let mut node = Node::read(tag)?;
                if workbook_ids {
                    let keys: Vec<_> = node
                        .attrs
                        .keys()
                        .filter(|key| key.contains(':'))
                        .cloned()
                        .collect();
                    for key in keys {
                        let (namespace, local) = reader
                            .resolver()
                            .resolve_attribute(quick_xml::name::QName(&key));
                        if local.as_ref() != "id"
                            || !matches!(namespace, ResolveResult::Bound(ns) if ns.as_ref() == package::OFFICE)
                        {
                            return Err(XlsxError::Unsupported);
                        }
                        let value = node.attrs.remove(&key).ok_or(XlsxError::Xml)?;
                        if node.attrs.insert("relationship-id".into(), value).is_some() {
                            return Err(XlsxError::Xml);
                        }
                    }
                    if tag
                        .attributes()
                        .any(|attr| attr.is_ok_and(|attr| attr.key.as_ref() == "relationship-id"))
                    {
                        return Err(XlsxError::Unsupported);
                    }
                }
                if matches!(event, Event::Empty(_)) {
                    finish_node = Some(node);
                } else {
                    stack.push(node);
                }
            }
            Event::End(_) => {
                finish_node = Some(stack.pop().ok_or(XlsxError::Xml)?);
            }
            Event::Text(text) => {
                let text = Zeroizing::new(text.xml10_content().into_owned());
                match stack.last_mut() {
                    Some(node) => node.append(&text)?,
                    None if xml_space(&text) => {}
                    None => return Err(XlsxError::Xml),
                }
            }
            Event::GeneralRef(reference) => {
                let node = stack.last_mut().ok_or(XlsxError::Xml)?;
                if let Some(ch) = reference.resolve_char_ref()? {
                    node.append(ch.encode_utf8(&mut [0; 4]))?;
                } else {
                    node.append(
                        quick_xml::escape::resolve_predefined_entity(&reference)
                            .ok_or(XlsxError::Unsupported)?,
                    )?;
                }
            }
            Event::Decl(decl) if !declaration && stack.is_empty() && root.is_none() => {
                if decl.version()?.as_ref() != "1.0"
                    || decl.encoding().is_some_and(|encoding| {
                        !encoding.is_ok_and(|name| name.eq_ignore_ascii_case("utf-8"))
                    })
                {
                    return Err(XlsxError::Unsupported);
                }
                declaration = true;
            }
            Event::Eof if stack.is_empty() => return root.ok_or(XlsxError::Xml),
            _ => return Err(XlsxError::Unsupported),
        }
        if let Some(node) = finish_node {
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else if root.replace(node).is_some() {
                return Err(XlsxError::Xml);
            }
        }
    }
    Err(XlsxError::Limit)
}

#[deny(clippy::map_err_ignore)]
fn uint(text: &str) -> Result<usize, XlsxError> {
    if text.is_empty()
        || (text.len() > 1 && text.starts_with('0'))
        || !text.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(XlsxError::Unsupported);
    }
    text.parse::<usize>().map_err(|error| match error.kind() {
        IntErrorKind::PosOverflow => XlsxError::Limit,
        _ => XlsxError::Unsupported,
    })
}

fn only_child(children: Vec<Node>) -> Result<Node, XlsxError> {
    let Ok([child]) = <[Node; 1]>::try_from(children) else {
        return Err(XlsxError::Unsupported);
    };
    Ok(child)
}

fn plain_text(container: Node, name: &str) -> Result<Text, XlsxError> {
    container.check_container(name, &[])?;
    let text = only_child(container.children)?;
    let value = text.leaf("t", &["xml:space"])?;
    if !matches!(text.attr("xml:space"), None | Some("preserve" | "default"))
        || value.as_bytes().windows(7).any(|part| {
            matches!(part, [b'_', b'x' | b'X', a, b, c, d, b'_']
                if [a, b, c, d].iter().all(|digit| digit.is_ascii_hexdigit()))
        })
    {
        return Err(XlsxError::Unsupported);
    }
    Ok(text.text)
}

fn shared_strings(bytes: &[u8]) -> Result<Vec<Text>, XlsxError> {
    let root = xml(bytes)?;
    root.check_container("sst", &["count", "uniqueCount"])?;
    if root.children.len() > MAX_SHARED {
        return Err(XlsxError::Limit);
    }
    if root
        .attr("uniqueCount")
        .map(uint)
        .transpose()?
        .is_some_and(|count| count != root.children.len())
        || root
            .attr("count")
            .map(uint)
            .transpose()?
            .is_some_and(|count| count < root.children.len())
    {
        return Err(XlsxError::Unsupported);
    }
    root.children
        .into_iter()
        .map(|entry| plain_text(entry, "si"))
        .collect()
}

fn number_formats(bytes: &[u8]) -> Result<Vec<usize>, XlsxError> {
    let root = xml(bytes)?;
    root.check_container("styleSheet", &[])?;
    let mut found = BTreeSet::new();
    let mut formats = BTreeSet::new();
    let mut rows = None;
    for child in &root.children {
        if !found.insert(child.name.as_str()) {
            return Err(XlsxError::Unsupported);
        }
        match child.name.as_str() {
            "numFmts" | "cellXfs" => {
                child.check_container(&child.name, &["count"])?;
                let count = child
                    .attr("count")
                    .ok_or(XlsxError::Unsupported)
                    .and_then(uint)?;
                if count != child.children.len() || count > MAX_STYLES {
                    return Err(XlsxError::Limit);
                }
                if child.name == "numFmts" {
                    for format in &child.children {
                        format.leaf("numFmt", &["numFmtId", "formatCode"])?;
                        let id = format
                            .attr("numFmtId")
                            .ok_or(XlsxError::Unsupported)
                            .and_then(uint)?;
                        if id < 164 || !formats.insert(id) || format.attr("formatCode").is_none() {
                            return Err(XlsxError::Unsupported);
                        }
                    }
                } else {
                    rows = Some(child);
                }
            }
            "fonts" | "fills" | "borders" | "cellStyleXfs" | "cellStyles" => {}
            _ => return Err(XlsxError::Unsupported),
        }
    }
    rows.ok_or(XlsxError::Unsupported)?
        .children
        .iter()
        .map(|style| {
            style.leaf(
                "xf",
                &[
                    "numFmtId",
                    "fontId",
                    "fillId",
                    "borderId",
                    "xfId",
                    "applyNumberFormat",
                ],
            )?;
            let id = style
                .attr("numFmtId")
                .ok_or(XlsxError::Unsupported)
                .and_then(uint)?;
            if id >= 164 && !formats.contains(&id) {
                return Err(XlsxError::Unsupported);
            }
            Ok(id)
        })
        .collect()
}

#[deny(clippy::arithmetic_side_effects)]
fn coordinate(text: &str, expected_row: usize) -> Result<Coordinate, XlsxError> {
    let split = text.bytes().take_while(u8::is_ascii_uppercase).count();
    if !(1..=2).contains(&split) {
        return Err(XlsxError::Coordinates);
    }
    let (name, number) = text.split_at(split);
    let col = name
        .bytes()
        .try_fold(0usize, |col, byte| {
            let digit = usize::from(byte.checked_sub(b'A')?).checked_add(1)?;
            col.checked_mul(26)?.checked_add(digit)
        })
        .ok_or(XlsxError::Coordinates)?;
    let row = uint(number)?;
    if row != expected_row || col > MAX_COLUMNS {
        return Err(XlsxError::Coordinates);
    }
    Ok((row, col))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    #[cfg(test)]
    Missing,
    #[cfg(test)]
    EmptyText,
    #[cfg(test)]
    InlineText,
    #[cfg(test)]
    SharedText,
    Numeric {
        format: usize,
    },
    Formula {
        cached: bool,
    },
}

enum Cell {
    Inline(Text),
    Shared(usize),
    Review(Kind),
}

#[derive(Debug)]
#[cfg(test)]
struct SheetCellPreview {
    coordinate: Coordinate,
    kind: Kind,
    literal_review: bool,
    protected: bool,
}

struct Sheet {
    rows: BTreeSet<usize>,
    cells: BTreeMap<Coordinate, Cell>,
    shared: Vec<Text>,
}

impl Sheet {
    #[deny(clippy::map_err_ignore)]
    fn read(bytes: &[u8], shared: Vec<Text>, formats: &[usize]) -> Result<Self, XlsxError> {
        let root = xml(bytes)?;
        root.check_container("worksheet", &[])?;
        let data = only_child(root.children)?;
        data.check_container("sheetData", &[])?;
        let mut result = Self {
            rows: BTreeSet::new(),
            cells: BTreeMap::new(),
            shared,
        };
        for row in data.children {
            row.check_container("row", &["r"])?;
            let number = row.attr("r").ok_or(XlsxError::Coordinates).and_then(uint)?;
            if !(1..=MAX_ROWS + 1).contains(&number) || !result.rows.insert(number) {
                return Err(XlsxError::Coordinates);
            }
            for cell in row.children {
                cell.check_container("c", &["r", "t", "s"])?;
                let location = coordinate(cell.attr("r").ok_or(XlsxError::Coordinates)?, number)?;
                if result.cells.contains_key(&location) {
                    return Err(XlsxError::Coordinates);
                }
                let value = decode_cell(cell, result.shared.len(), formats)?;
                result.cells.insert(location, value);
            }
        }
        Ok(result)
    }

    fn text(&self, coordinate: Coordinate) -> Option<&str> {
        match self.cells.get(&coordinate)? {
            Cell::Inline(value) => Some(value),
            Cell::Shared(index) => self.shared.get(*index).map(|value| value.as_str()),
            Cell::Review(_) => None,
        }
    }

    fn headers(&self) -> Result<Vec<&str>, XlsxError> {
        let width = self
            .cells
            .range((1, 1)..=(1, MAX_COLUMNS))
            .next_back()
            .ok_or(XlsxError::Mapping)?
            .0
             .1;
        if self.cells.keys().any(|&(_, col)| col > width) {
            return Err(XlsxError::Mapping);
        }
        let mut labels: Vec<Text> = Vec::new();
        for col in 1..=width {
            let text = self.text((1, col)).ok_or(XlsxError::Mapping)?;
            let key = Zeroizing::new(text.trim().to_lowercase());
            if key.is_empty()
                || text.chars().any(|ch| ch.is_control() || ch == '\u{feff}')
                || labels.iter().any(|known| known.as_str() == key.as_str())
            {
                return Err(XlsxError::Mapping);
            }
            labels.push(key);
        }
        (1..=width)
            .map(|column| self.text((1, column)).ok_or(XlsxError::Mapping))
            .collect()
    }

    #[cfg(test)]
    fn preview(&self, columns: &[Column<'_>]) -> Result<Vec<SheetCellPreview>, XlsxError> {
        let headers = self.headers()?;
        validate_mapping(headers.len(), columns).map_err(XlsxError::columns_rejected)?;
        let mut result = Vec::new();
        for &row in self.rows.range(2..) {
            for (index, column) in columns.iter().enumerate() {
                let coordinate = (row, index.checked_add(1).ok_or(XlsxError::Limit)?);
                if *column == Column::Ignore {
                    continue;
                }
                let text = self.text(coordinate);
                let kind = match self.cells.get(&coordinate) {
                    None => Kind::Missing,
                    Some(Cell::Review(kind)) => *kind,
                    _ if text == Some("") => Kind::EmptyText,
                    Some(Cell::Shared(_)) => Kind::SharedText,
                    Some(Cell::Inline(_)) => Kind::InlineText,
                };
                result.push(SheetCellPreview {
                    coordinate,
                    kind,
                    literal_review: text
                        .is_some_and(|value| value.trim_start().starts_with(['=', '+', '-', '@'])),
                    protected: column.is_protected(),
                });
            }
        }
        Ok(result)
    }
}

#[deny(clippy::map_err_ignore)]
fn decode_cell(node: Node, shared: usize, formats: &[usize]) -> Result<Cell, XlsxError> {
    let format = match node.attr("s") {
        Some(index) => *formats.get(uint(index)?).ok_or(XlsxError::Unsupported)?,
        None => formats.first().copied().unwrap_or(0),
    };
    match (node.attr("t").unwrap_or("n"), node.children.as_slice()) {
        ("s", [value]) => {
            let index = uint(value.leaf("v", &[])?)?;
            if index >= shared {
                return Err(XlsxError::Unsupported);
            }
            Ok(Cell::Shared(index))
        }
        ("inlineStr", [_]) => {
            let value = only_child(node.children)?;
            Ok(Cell::Inline(plain_text(value, "is")?))
        }
        ("n", [formula] | [formula, _]) if formula.name == "f" => {
            if !fixture_arithmetic(formula.leaf("f", &[])?) {
                return Err(XlsxError::Unsupported);
            }
            let cached = node
                .children
                .get(1)
                .map(|value| value.leaf("v", &[]))
                .transpose()?
                .filter(|text| !text.is_empty());
            if cached.is_some_and(|text| !text.parse::<f64>().is_ok_and(f64::is_finite)) {
                return Err(XlsxError::Unsupported);
            }
            let cached = cached.is_some();
            Ok(Cell::Review(Kind::Formula { cached }))
        }
        ("n", [value]) => {
            let number = value.leaf("v", &[])?;
            if !number.parse::<f64>().is_ok_and(f64::is_finite) {
                return Err(XlsxError::Unsupported);
            }
            Ok(Cell::Review(Kind::Numeric { format }))
        }
        _ => Err(XlsxError::Unsupported),
    }
}

// Classify a small, inert grammar without computing it. Formula cells and
// cached results never become text values or import into a vault.
fn fixture_arithmetic(formula: &str) -> bool {
    !formula.is_empty()
        && formula.len() <= 128
        && formula.split(['+', '-']).all(|term| {
            let term = term.trim_matches(' ');
            !term.is_empty() && term.bytes().all(|byte| byte.is_ascii_digit())
        })
}
