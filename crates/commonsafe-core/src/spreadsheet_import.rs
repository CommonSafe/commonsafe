//! Local delimited-text import and redacted preview. Used by the experimental Mac fixture editor.

use crate::created_model::custom;
use std::{collections::BTreeMap, str::Utf8Error};
use zeroize::Zeroizing;

#[cfg(test)]
#[path = "spreadsheet_import_tests.rs"]
pub(super) mod tests;

#[path = "spreadsheet_staging.rs"]
mod staging;

#[path = "browser_csv_import.rs"]
mod browser;

#[path = "native_import_review.rs"]
mod native;

const MAX_INPUT: usize = 2 * 1024 * 1024;
const MAX_ROWS: usize = 4096;
const MAX_COLUMNS: usize = 32;
const MAX_FIELD: usize = 4096;

enum Format {
    Csv,
    Tsv,
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Empty,
    Encoding(Utf8Error),
    ControlCharacter,
    Limit,
    Syntax,
    Header,
    Width,
    Mapping,
}

type Text = Zeroizing<String>;
type Row = Vec<Text>;

struct Table {
    headers: Row,
    rows: Vec<Row>,
}

#[derive(PartialEq, Eq)]
enum Column<'a> {
    Title,
    Url,
    BrowserAddress { firefox: bool, chrome: bool },
    OtpAuth,
    Username,
    Password,
    Notes,
    Group,
    BoundGroup,
    Vault,
    Custom { name: &'a str, protected: bool },
    Ignore,
}

#[derive(Debug)]
struct CellPreview {
    ignored: bool,
    empty: bool,
    protected: bool,
    formula_like: bool,
}

#[derive(Debug)]
struct RowPreview {
    cells: Vec<CellPreview>,
    incomplete_identity: bool,
    duplicate_of: Option<usize>,
    competing_values: bool,
}

#[deny(clippy::indexing_slicing)]
impl Table {
    #[deny(clippy::map_err_ignore)]
    fn parse(input: &[u8], format: Format) -> Result<Self, Failure> {
        if input.len() > MAX_INPUT {
            return Err(Failure::Limit);
        }
        let input = input.strip_prefix(b"\xef\xbb\xbf").unwrap_or(input);
        let mut source = std::str::from_utf8(input).map_err(Failure::Encoding)?;
        if input
            .iter()
            .any(|&byte| byte < 32 && !matches!(byte, b'\t' | b'\n' | b'\r'))
        {
            return Err(Failure::ControlCharacter);
        }
        if source.is_empty() {
            return Err(Failure::Empty);
        }
        let separator = match format {
            Format::Csv => ',',
            Format::Tsv => '\t',
        };
        let headers = record(&mut source, separator)?;
        let mut names: Vec<Text> = Vec::new();
        for name in &headers {
            let key = Zeroizing::new(name.trim().to_lowercase());
            if key.is_empty()
                || name.chars().any(|ch| ch.is_control() || ch == '\u{feff}')
                || names.iter().any(|known| known.as_str() == key.as_str())
            {
                return Err(Failure::Header);
            }
            names.push(key);
        }
        drop(names);
        let mut rows = Vec::new();
        while !source.is_empty() {
            if rows.len() == MAX_ROWS {
                return Err(Failure::Limit);
            }
            let row = record(&mut source, separator)?;
            if row.len() != headers.len() {
                return Err(Failure::Width);
            }
            rows.push(row);
        }
        if rows.is_empty() {
            return Err(Failure::Empty);
        }
        Ok(Self { headers, rows })
    }

    fn preview(&self, columns: &[Column<'_>]) -> Result<Vec<RowPreview>, Failure> {
        use Column::{Group, Title, Url, Username, Vault};
        validate_mapping(self.headers.len(), columns)?;
        let index = |column| columns.iter().position(|mapped| *mapped == column);
        let title = index(Title).ok_or(Failure::Mapping)?;
        let vault = index(Vault).ok_or(Failure::Mapping)?;
        let group = index(Group)
            .or_else(|| index(Column::BoundGroup))
            .ok_or(Failure::Mapping)?;
        let address = index(Url).or_else(|| {
            columns
                .iter()
                .position(|column| matches!(column, Column::BrowserAddress { .. }))
        });
        let credentials = address.zip(index(Username));
        let bound_group = index(Column::BoundGroup).is_some();

        let mut result = Vec::with_capacity(self.rows.len());
        let mut by_identity = BTreeMap::<_, Vec<usize>>::new();
        for (row_index, row) in self.rows.iter().enumerate() {
            if row.len() != columns.len() {
                return Err(Failure::Width);
            }
            let mut complete = false;
            if let Some((url, username)) = credentials {
                let cell = |position| {
                    row.get(position)
                        .map(|value: &Text| value.as_str())
                        .ok_or(Failure::Width)
                };
                let identity = [cell(vault)?, cell(group)?, cell(url)?, cell(username)?];
                let [vault_label, group_label, url, username] = identity;
                complete = [vault_label, url, username, cell(title)?]
                    .iter()
                    .all(|text| !text.trim().is_empty())
                    && (bound_group || !group_label.trim().is_empty());
                if complete {
                    by_identity.entry(identity).or_default().push(row_index);
                }
            }
            result.push(RowPreview {
                cells: row
                    .iter()
                    .zip(columns)
                    .map(|(value, field)| {
                        let ignored = field == &Column::Ignore;
                        CellPreview {
                            ignored,
                            empty: !ignored && value.is_empty(),
                            protected: field.is_protected(),
                            formula_like: !ignored
                                && value.trim_start().starts_with(['=', '+', '-', '@']),
                        }
                    })
                    .collect(),
                incomplete_identity: !complete,
                duplicate_of: None,
                competing_values: false,
            });
        }
        for group in by_identity.values().filter(|group| group.len() > 1) {
            let mut copies = BTreeMap::new();
            for &row in group {
                let values: Vec<_> = self
                    .rows
                    .get(row)
                    .ok_or(Failure::Width)?
                    .iter()
                    .zip(columns)
                    .filter(|(_, column)| **column != Column::Ignore)
                    .map(|(cell, _)| cell.as_str())
                    .collect();
                let first = *copies.entry(values).or_insert(row);
                if row != first {
                    result.get_mut(row).ok_or(Failure::Width)?.duplicate_of =
                        Some(first.checked_add(1).ok_or(Failure::Limit)?);
                }
            }
            if copies.len() > 1 {
                for &row in group {
                    result.get_mut(row).ok_or(Failure::Width)?.competing_values = true;
                }
            }
        }
        Ok(result)
    }
}

#[deny(clippy::indexing_slicing)]
fn validate_mapping(width: usize, columns: &[Column<'_>]) -> Result<(), Failure> {
    use Column::{Group, Title, Vault};
    if columns.len() != width {
        return Err(Failure::Mapping);
    }
    let mut custom_names: Vec<Text> = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        match column {
            Column::Ignore => {}
            Column::Custom { name, .. } => {
                if !custom::valid_name(name) || !custom::valid_name(name.trim()) {
                    return Err(Failure::Mapping);
                }
                let key = Zeroizing::new(name.trim().to_lowercase());
                if key.as_str() == "email"
                    || custom_names
                        .iter()
                        .any(|known| known.as_str() == key.as_str())
                {
                    return Err(Failure::Mapping);
                }
                custom_names.push(key);
            }
            _ if columns
                .get(..index)
                .ok_or(Failure::Mapping)?
                .contains(column) =>
            {
                return Err(Failure::Mapping)
            }
            _ => {}
        }
    }
    if ![Title, Vault]
        .iter()
        .all(|required| columns.contains(required))
        || columns.contains(&Group) == columns.contains(&Column::BoundGroup)
    {
        return Err(Failure::Mapping);
    }
    Ok(())
}

impl Column<'_> {
    fn is_protected(&self) -> bool {
        matches!(
            self,
            Self::Password
                | Self::Notes
                | Self::BrowserAddress { .. }
                | Self::OtpAuth
                | Self::Custom {
                    protected: true,
                    ..
                }
        )
    }
}

#[deny(clippy::string_slice)]
fn record(source: &mut &str, separator: char) -> Result<Row, Failure> {
    let mut row = Vec::new();
    loop {
        if row.len() == MAX_COLUMNS {
            return Err(Failure::Limit);
        }
        row.push(field(source, separator)?);
        if let Some(rest) = source.strip_prefix(separator) {
            *source = rest;
            continue;
        }
        *source = match *source {
            "" => "",
            tail => tail
                .strip_prefix("\r\n")
                .or_else(|| tail.strip_prefix('\n'))
                .ok_or(Failure::Syntax)?,
        };
        return Ok(row);
    }
}

#[deny(clippy::string_slice)]
fn field(source: &mut &str, separator: char) -> Result<Text, Failure> {
    if let Some(quoted) = source.strip_prefix('"') {
        let mut tail = quoted;
        let mut size = 0usize;
        loop {
            let (chunk, rest) = tail.split_once('"').ok_or(Failure::Syntax)?;
            size = size.checked_add(chunk.len()).ok_or(Failure::Limit)?;
            if let Some(escaped) = rest.strip_prefix('"') {
                size = size.checked_add(1).ok_or(Failure::Limit)?;
                if size > MAX_FIELD {
                    return Err(Failure::Limit);
                }
                tail = escaped;
                continue;
            }
            if size > MAX_FIELD {
                return Err(Failure::Limit);
            }
            let raw_len = quoted
                .len()
                .checked_sub(rest.len())
                .and_then(|len| len.checked_sub(1))
                .ok_or(Failure::Syntax)?;
            let raw = quoted.get(..raw_len).ok_or(Failure::Syntax)?;
            let mut decoded = Zeroizing::new(String::with_capacity(size));
            for (index, chunk) in raw.split("\"\"").enumerate() {
                if index != 0 {
                    decoded.push('"');
                }
                decoded.push_str(chunk);
            }
            *source = rest;
            return Ok(decoded);
        }
    }

    let end = source
        .find([separator, '\r', '\n', '"'])
        .unwrap_or(source.len());
    if end > MAX_FIELD {
        return Err(Failure::Limit);
    }
    let (text, rest) = source.split_at_checked(end).ok_or(Failure::Syntax)?;
    if rest.starts_with('"') {
        return Err(Failure::Syntax);
    }
    *source = rest;
    Ok(Zeroizing::new(text.to_owned()))
}

#[path = "spreadsheet_xlsx.rs"]
mod xlsx;
