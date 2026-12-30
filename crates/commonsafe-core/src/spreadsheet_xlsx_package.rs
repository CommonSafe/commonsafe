//! Closed, macro-free OOXML profile for test workbooks, with exact part coverage.

use super::super::browser::{ROUTE_HEADERS, ROUTE_VAULT_LABEL};
use super::*;

const MAX_PROJECTED_CELLS: usize = 32 * 1024;

#[cfg(test)]
#[path = "spreadsheet_xlsx_package_tests.rs"]
mod tests;
#[path = "spreadsheet_xlsx_zip32.rs"]
mod zip32;

const TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
pub(super) const OFFICE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

#[derive(Clone, Copy, PartialEq, Eq)]
enum PartKind {
    Workbook,
    Sheet,
    Strings,
    Styles,
}

fn content_kind(value: &str) -> Option<PartKind> {
    use PartKind::*;
    match value {
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml" => {
            Some(Workbook)
        }
        "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml" => Some(Sheet),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml" => {
            Some(Strings)
        }
        "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml" => Some(Styles),
        _ => None,
    }
}

fn relationship_kind(value: &str) -> Option<PartKind> {
    use PartKind::*;
    match value.strip_prefix(OFFICE)?.strip_prefix('/')? {
        "officeDocument" => Some(Workbook),
        "worksheet" => Some(Sheet),
        "sharedStrings" => Some(Strings),
        "styles" => Some(Styles),
        _ => None,
    }
}

fn content_types(bytes: &[u8]) -> Result<BTreeMap<String, PartKind>, XlsxError> {
    let node = xml_at(bytes, TYPES, false)?;
    node.check_container("Types", &[])?;
    let mut defaults = BTreeSet::new();
    let mut types = BTreeMap::new();
    for part in &node.children {
        match part.name.as_str() {
            "Default" => {
                if !xml_space(part.leaf("Default", &["Extension", "ContentType"])?) {
                    return Err(XlsxError::Unsupported);
                }
                let ext = part.attr("Extension").ok_or(XlsxError::Package)?;
                let valid = matches!(
                    (ext, part.attr("ContentType")),
                    ("xml", Some("application/xml"))
                        | (
                            "rels",
                            Some("application/vnd.openxmlformats-package.relationships+xml")
                        )
                );
                if !valid || !defaults.insert(ext) {
                    return Err(XlsxError::Unsupported);
                }
            }
            "Override" => {
                if !xml_space(part.leaf("Override", &["PartName", "ContentType"])?) {
                    return Err(XlsxError::Unsupported);
                }
                let path = part
                    .attr("PartName")
                    .and_then(|name| name.strip_prefix('/'))
                    .filter(|name| zip32::safe_path(name) && name.ends_with(".xml"))
                    .ok_or(XlsxError::Package)?;
                let kind = part
                    .attr("ContentType")
                    .and_then(content_kind)
                    .ok_or(XlsxError::Unsupported)?;
                if types.insert(path.to_owned(), kind).is_some() {
                    return Err(XlsxError::Package);
                }
            }
            _ => return Err(XlsxError::Unsupported),
        }
    }
    if !defaults.contains("rels") || types.is_empty() {
        return Err(XlsxError::Package);
    }
    Ok(types)
}

#[derive(PartialEq, Eq)]
struct Link {
    kind: PartKind,
    target: String,
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn links(bytes: &[u8], parent: &str) -> Result<BTreeMap<String, Link>, XlsxError> {
    let node = xml_at(bytes, RELS, false)?;
    node.check_container("Relationships", &[])?;
    let mut links = BTreeMap::new();
    let mut targets = BTreeSet::new();
    for child in &node.children {
        if !xml_space(child.leaf("Relationship", &["Id", "Type", "Target", "TargetMode"])?) {
            return Err(XlsxError::Unsupported);
        }
        if !matches!(child.attr("TargetMode"), None | Some("Internal")) {
            return Err(XlsxError::Unsupported);
        }
        let id = child
            .attr("Id")
            .filter(|id| valid_id(id))
            .ok_or(XlsxError::Package)?;
        let target = child
            .attr("Target")
            .filter(|name| zip32::safe_path(name))
            .ok_or(XlsxError::Package)?;
        let target = format!("{parent}{target}");
        if !zip32::safe_path(&target) || !targets.insert(target.clone()) {
            return Err(XlsxError::Package);
        }
        let kind = child
            .attr("Type")
            .and_then(relationship_kind)
            .ok_or(XlsxError::Unsupported)?;
        if links.insert(id.to_owned(), Link { kind, target }).is_some() {
            return Err(XlsxError::Package);
        }
    }
    Ok(links)
}

fn take_part<'a>(
    parts: &'a zip32::Parts<'_>,
    types: &mut BTreeMap<String, PartKind>,
    link: &Link,
) -> Result<&'a [u8], XlsxError> {
    if types.remove(&link.target) != Some(link.kind) {
        return Err(XlsxError::Package);
    }
    parts
        .get(link.target.as_str())
        .map(|part| part.as_slice())
        .ok_or(XlsxError::Package)
}

fn get<'a>(parts: &'a zip32::Parts<'_>, name: &str) -> Result<&'a [u8], XlsxError> {
    parts
        .get(name)
        .map(|data| data.as_slice())
        .ok_or(XlsxError::Package)
}

pub(in crate::created_vault::spreadsheet_import) struct Workbook {
    sheets: Vec<(Text, Sheet)>,
}

impl Workbook {
    #[deny(clippy::arithmetic_side_effects)]
    pub(in crate::created_vault::spreadsheet_import) fn read(
        input: &[u8],
    ) -> Result<Self, XlsxError> {
        let parts = zip32::read(input)?;
        let mut types = content_types(get(&parts, "[Content_Types].xml")?)?;
        let root = links(get(&parts, "_rels/.rels")?, "")?;
        let mut root = root.into_values();
        let book = root
            .next()
            .filter(|link| link.kind == PartKind::Workbook)
            .ok_or(XlsxError::Package)?;
        let expected_parts = types.len().checked_add(3).ok_or(XlsxError::Limit)?;
        if root.next().is_some() || parts.len() != expected_parts {
            return Err(XlsxError::Unsupported);
        }
        let manifest = take_part(&parts, &mut types, &book)?;
        let (parent, file) = book
            .target
            .rsplit_once('/')
            .map_or((String::new(), book.target.as_str()), |(parent, file)| {
                (format!("{parent}/"), file)
            });
        let rels_name = format!("{parent}_rels/{file}.rels");
        let mut links = links(get(&parts, &rels_name)?, &parent)?;
        let node = xml_at(manifest, MAIN, true)?;
        node.check_container("workbook", &[])?;
        let [list] = node.children.as_slice() else {
            return Err(XlsxError::Unsupported);
        };
        list.check_container("sheets", &[])?;
        if !(1..=MAX_SHEETS).contains(&list.children.len()) {
            return Err(XlsxError::Limit);
        }
        let mut sheets = Vec::new();
        let mut names: Vec<Text> = Vec::new();
        let mut ids = BTreeSet::new();
        for sheet in &list.children {
            if !xml_space(sheet.leaf("sheet", &["name", "sheetId", "relationship-id"])?) {
                return Err(XlsxError::Unsupported);
            }
            let name = sheet
                .attr("name")
                .filter(|name| {
                    !name.trim().is_empty()
                        && name.encode_utf16().count() <= 31
                        && !name.chars().any(|ch| {
                            ch.is_control()
                                || matches!(ch, '[' | ']' | ':' | '?' | '*' | '/' | '\\')
                        })
                })
                .ok_or(XlsxError::Package)?;
            let id = sheet
                .attr("sheetId")
                .ok_or(XlsxError::Package)
                .and_then(uint)?;
            let folded = Zeroizing::new(name.to_lowercase());
            if id == 0
                || !ids.insert(id)
                || names.iter().any(|prior| prior.as_str() == folded.as_str())
            {
                return Err(XlsxError::Package);
            }
            names.push(folded);
            let relation = sheet.attr("relationship-id").ok_or(XlsxError::Package)?;
            let link = links
                .remove(relation)
                .filter(|link| link.kind == PartKind::Sheet)
                .ok_or(XlsxError::Package)?;
            sheets.push((
                Zeroizing::new(name.to_owned()),
                take_part(&parts, &mut types, &link)?,
            ));
        }
        let (mut shared, mut styles) = (None, None);
        for link in links.into_values() {
            let slot = match link.kind {
                PartKind::Strings => &mut shared,
                PartKind::Styles => &mut styles,
                _ => return Err(XlsxError::Unsupported),
            };
            if slot
                .replace(take_part(&parts, &mut types, &link)?)
                .is_some()
            {
                return Err(XlsxError::Package);
            }
        }
        if !types.is_empty() {
            return Err(XlsxError::Package);
        }
        let refs: Vec<_> = sheets.iter().map(|(_, sheet)| *sheet).collect();
        let workbook = WorkbookParts {
            sheets: &refs,
            shared,
            styles,
        };
        Ok(Self {
            sheets: (1..=sheets.len())
                .zip(sheets)
                .map(|(index, (name, _))| Ok((name, workbook.select(index)?)))
                .collect::<Result<_, XlsxError>>()?,
        })
    }

    pub(in crate::created_vault::spreadsheet_import) fn names(&self) -> impl Iterator<Item = &str> {
        self.sheets.iter().map(|(name, _)| name.as_str())
    }

    pub(in crate::created_vault::spreadsheet_import) fn headers(
        &self,
        index: usize,
        name: &str,
    ) -> Result<Vec<&str>, XlsxError> {
        self.select(index, name)?.headers()
    }

    pub(in crate::created_vault::spreadsheet_import) fn project(
        &self,
        index: usize,
        name: &str,
        mapping: &[Column<'_>],
        group_label: &str,
    ) -> Result<(super::super::Table, Vec<Projection>), XlsxError> {
        self.select(index, name)?.project(mapping, group_label)
    }

    fn select(&self, index: usize, expected_name: &str) -> Result<&Sheet, XlsxError> {
        self.sheets
            .get(index.checked_sub(1).ok_or(XlsxError::Selection)?)
            .filter(|(name, _)| name.as_str() == expected_name)
            .map(|(_, sheet)| sheet)
            .ok_or(XlsxError::Selection)
    }
}

pub(in crate::created_vault::spreadsheet_import) struct Projection {
    pub number: u32,
    pub flags: u32,
    pub mapped: Option<usize>,
}

impl Sheet {
    #[deny(clippy::cast_possible_truncation, clippy::arithmetic_side_effects)]
    fn project(
        &self,
        mapping: &[Column<'_>],
        group_label: &str,
    ) -> Result<(super::super::Table, Vec<Projection>), XlsxError> {
        let headers = self.headers()?;
        if mapping.len() != headers.len() {
            return Err(XlsxError::Mapping);
        }
        // Include the rectangular row slots and the two labels added to every
        // eligible row when the projected table is bound to its destination.
        let width = headers
            .len()
            .checked_add(ROUTE_HEADERS.len())
            .ok_or(XlsxError::Limit)?;
        let mut cells_left = MAX_PROJECTED_CELLS
            .checked_sub(width)
            .ok_or(XlsxError::Limit)?;
        let mut bytes_left = MAX_INPUT;
        let mut charge = |text: &str| -> Result<(), XlsxError> {
            bytes_left = bytes_left.checked_sub(text.len()).ok_or(XlsxError::Limit)?;
            Ok(())
        };
        for header in headers.iter().copied().chain(ROUTE_HEADERS) {
            charge(header)?;
        }

        let mut projection = Vec::new();
        let mut eligible = Vec::new();
        for &number in self.rows.range(2..) {
            let mut flags = 0;
            for (_, cell) in self.cells.range((number, 1)..=(number, MAX_COLUMNS)) {
                match cell {
                    Cell::Review(Kind::Formula { .. }) => flags |= 64,
                    Cell::Review(Kind::Numeric { .. }) => flags |= 128,
                    _ => {}
                }
            }
            for (column, field) in (1..=mapping.len()).zip(mapping) {
                if *field == Column::Ignore {
                    continue;
                }
                let coordinate = (number, column);
                match self.text(coordinate) {
                    None if !self.cells.contains_key(&coordinate) => flags |= 256,
                    Some("") => flags |= 512,
                    _ => {}
                }
            }
            let mapped = if flags & (64 | 128 | 256) != 0 {
                flags |= 1;
                None
            } else {
                cells_left = cells_left.checked_sub(width).ok_or(XlsxError::Limit)?;
                charge(ROUTE_VAULT_LABEL)?;
                charge(group_label)?;
                for (column, field) in (1..=mapping.len()).zip(mapping) {
                    if *field != Column::Ignore {
                        charge(self.text((number, column)).unwrap_or_default())?;
                    }
                }
                let index = eligible.len();
                eligible.push(number);
                Some(index)
            };
            let number = number
                .checked_sub(1)
                .and_then(|index| u32::try_from(index).ok())
                .ok_or(XlsxError::Coordinates)?;
            projection.push(Projection {
                number,
                flags,
                mapped,
            });
        }

        // No projected cell text is owned until the entire worksheet fits.
        let rows = eligible
            .into_iter()
            .map(|number| {
                (1..=mapping.len())
                    .zip(mapping)
                    .map(|(column, field)| {
                        let text = if *field == Column::Ignore {
                            ""
                        } else {
                            self.text((number, column)).unwrap_or_default()
                        };
                        Text::new(text.to_owned())
                    })
                    .collect()
            })
            .collect();
        let headers = headers
            .into_iter()
            .map(|header| Text::new(header.to_owned()))
            .collect();
        Ok((super::super::Table { headers, rows }, projection))
    }
}

#[cfg(test)]
impl Sheet {
    fn stage_text_rows<'a>(
        &self,
        columns: &'a [Column<'a>],
        decisions: &[super::super::staging::Decision],
        authorization: &super::super::staging::Authorized,
        editor: &crate::created_vault::CreatedVault,
    ) -> Result<super::super::staging::Stage, super::super::staging::StagingError> {
        use super::super::staging::{Decision, Review, StagingError};
        self.preview(columns)
            .map_err(|error| StagingError::WorkbookPreview(error.into()))?;
        let (table, projection) = self
            .project(columns, "")
            .map_err(|error| StagingError::WorkbookProjection(error.into()))?;
        if decisions.len() != projection.len() {
            return Err(StagingError::Review);
        }
        let mut selections = Vec::new();
        for (row, &choice) in projection.iter().zip(decisions) {
            if row.mapped.is_some() {
                selections.push(choice);
            } else if matches!(choice, Decision::Add { .. }) {
                return Err(StagingError::Review);
            }
        }
        let review = Review::new(
            &table,
            columns,
            &selections,
            std::slice::from_ref(authorization),
        )?;
        let mut candidates = review.stage_checked(&[editor], || false)?;
        candidates.pop().ok_or(StagingError::Destination)
    }
}
