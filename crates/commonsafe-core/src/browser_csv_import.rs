//! Source presets over the private M01 CSV review and staging fixture.

use super::{
    staging::{Authorized, Decision, Review, Route, Stage, StagingError},
    xlsx::{
        package::{Projection, Workbook},
        XlsxError,
    },
    Column, Failure, Format, RowPreview, Table, Text,
};
use crate::{created_vault::CreatedVault, group_is_live, with_session_result};
use keepass::db::{fields, GroupId};
use std::{collections::BTreeMap, num::ParseIntError};
use uuid::Uuid;

#[cfg(test)]
#[path = "browser_csv_import_tests.rs"]
mod tests;

pub(super) const FIREFOX_ADDRESS: &str = "Firefox login URL";
pub(super) const ANDROID_FACET: &str = "Chrome Android app facet";

pub(super) const ROUTE_HEADERS: [&str; 2] = ["Vault", "Group"];
pub(super) const ROUTE_VAULT_LABEL: &str = "Selected vault";

const FIREFOX_REALM: &str = "Firefox HTTP realm";
const FIREFOX_FORM: &str = "Firefox form action";
const FIREFOX_GUID: &str = "Firefox source GUID";
const FIREFOX_CREATED: &str = "Firefox created (Unix ms)";
const FIREFOX_USED: &str = "Firefox last used (Unix ms)";
const FIREFOX_CHANGED: &str = "Firefox password changed (Unix ms)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Chrome,
    Firefox,
    Apple,
    Generic,
}

const SOURCES: [Source; 3] = [Source::Chrome, Source::Firefox, Source::Apple];

const CHROME_REQUIRED: &[&str] = &["name", "url", "username", "password"];
const FIREFOX_REQUIRED: &[&str] = &[
    "url",
    "username",
    "password",
    "httpRealm",
    "formActionOrigin",
    "guid",
    "timeCreated",
    "timeLastUsed",
    "timePasswordChanged",
];
const APPLE_REQUIRED: &[&str] = &["Title", "Username", "Password"];

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PresetError {
    Csv(Failure),
    ChooseSourceOrMapping,
    HeaderMismatch,
}

fn custom(name: &'static str) -> Column<'static> {
    Column::Custom {
        name,
        protected: true,
    }
}

impl Source {
    fn column(self, header: &str) -> Option<Column<'static>> {
        use Column::{Notes, OtpAuth, Password, Title, Username};
        match (self, header) {
            (Self::Chrome, "name") | (Self::Apple, "Title") => Some(Title),
            (Self::Chrome | Self::Firefox, "url") | (Self::Apple, "URL" | "Url") => {
                Some(self.address_column())
            }
            (Self::Apple, "Username") | (Self::Chrome | Self::Firefox, "username") => {
                Some(Username)
            }
            (Self::Apple, "Password") | (Self::Chrome | Self::Firefox, "password") => {
                Some(Password)
            }
            (Self::Chrome, "note") | (Self::Apple, "Notes") => Some(Notes),
            (Self::Apple, "OTPAuth") => Some(OtpAuth),
            (Self::Firefox, "httpRealm") => Some(custom(FIREFOX_REALM)),
            (Self::Firefox, "formActionOrigin") => Some(custom(FIREFOX_FORM)),
            (Self::Firefox, "guid") => Some(custom(FIREFOX_GUID)),
            (Self::Firefox, "timeCreated") => Some(custom(FIREFOX_CREATED)),
            (Self::Firefox, "timeLastUsed") => Some(custom(FIREFOX_USED)),
            (Self::Firefox, "timePasswordChanged") => Some(custom(FIREFOX_CHANGED)),
            _ => None,
        }
    }

    fn address_column(self) -> Column<'static> {
        Column::BrowserAddress {
            firefox: self == Self::Firefox,
            chrome: self == Self::Chrome,
        }
    }

    fn mapping(self, headers: &[Text]) -> Option<Vec<Column<'static>>> {
        let required = match self {
            Self::Chrome => CHROME_REQUIRED,
            Self::Firefox => FIREFOX_REQUIRED,
            Self::Apple => APPLE_REQUIRED,
            Self::Generic => return None,
        };
        let has = |name: &str| headers.iter().any(|header| header.as_str() == name);
        if !required.iter().all(|header| has(header))
            || (self == Self::Apple && !(has("URL") || has("Url")))
        {
            return None;
        }
        headers.iter().map(|header| self.column(header)).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Address {
    Web,
    FirefoxMetadata,
    AndroidMetadata,
}

// Share the same qualification for review and write. URLs outside this
// conservative subset have no active-link representation in this preset.
pub(super) fn address(text: &str, firefox: bool, chrome: bool) -> Option<Address> {
    if web_origin(text).is_some() {
        return Some(if firefox {
            Address::FirefoxMetadata
        } else {
            Address::Web
        });
    }
    let facet = text.strip_prefix("android://")?;
    let (signer, package) = facet.strip_suffix('/').unwrap_or(facet).split_once('@')?;
    let token = signer.trim_end_matches('=');
    let padding = signer.len().checked_sub(token.len())?;
    (!firefox
        && chrome
        && !token.is_empty()
        && padding <= 2
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        && package.contains('.')
        && package.split('.').all(|label| {
            label
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        }))
    .then_some(Address::AndroidMetadata)
}

#[deny(clippy::string_slice)]
fn web_origin(value: &str) -> Option<(&str, &str, u16)> {
    if !value.is_ascii()
        || value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control() || byte == b'\\')
    {
        return None;
    }
    let (scheme, rest) = value.split_once("://")?;
    let default_port = if scheme.eq_ignore_ascii_case("https") {
        443
    } else if scheme.eq_ignore_ascii_case("http") {
        80
    } else {
        return None;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, suffix) = rest.split_at_checked(end)?;
    let (host, port) = if let Some((host, port)) = authority.split_once(':') {
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        (host, port.parse::<u16>().ok()?)
    } else {
        (authority, default_port)
    };
    if port == 0
        || host.len() > 253
        || !host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    let mut suffix = suffix.bytes();
    while let Some(byte) = suffix.next() {
        if byte == b'%'
            && ![suffix.next(), suffix.next()]
                .into_iter()
                .all(|part| part.is_some_and(|part| part.is_ascii_hexdigit()))
        {
            return None;
        }
    }
    Some((scheme, host, port))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum AddressKey<'a> {
    Origin(String, String, u16),
    Literal(&'a str),
}

fn address_key(value: &str) -> AddressKey<'_> {
    match web_origin(value) {
        Some((scheme, host, port)) => {
            AddressKey::Origin(scheme.to_ascii_lowercase(), host.to_ascii_lowercase(), port)
        }
        None => AddressKey::Literal(value),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum SourceTimeError {
    NonDecimal,
    Integer(ParseIntError),
}

fn millis(text: &str) -> Result<Option<i64>, SourceTimeError> {
    if text.is_empty() {
        return Ok(None);
    }
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(SourceTimeError::NonDecimal);
    }
    let value = text.parse::<i64>().map_err(SourceTimeError::Integer)?;
    Ok((value != 0).then_some(value))
}

#[derive(Debug, PartialEq, Eq)]
enum Issue {
    UnsafeAddress,
    UnsafeScope,
    SourceId,
    SourceTime,
    UnsupportedOtp,
    InvalidField,
    MissingIdentity,
}

#[derive(Debug)]
pub(super) struct BrowserPreview {
    review: RowPreview,
    address: Option<Address>,
    issue: Option<Issue>,
    unknown_source_times: u8,
    competing_account: bool,
}

impl BrowserPreview {
    pub(super) fn flags(&self) -> u32 {
        u32::from(self.issue.is_some() || self.review.incomplete_identity)
            | (u32::from(self.review.cells.iter().any(|cell| cell.formula_like)) << 1)
            | (u32::from(
                self.competing_account
                    || self.review.duplicate_of.is_some()
                    || self.review.competing_values,
            ) << 2)
            | (u32::from(self.address.is_some_and(|address| address != Address::Web)) << 3)
            | (u32::from(self.unknown_source_times != 0) << 4)
            | (u32::from(
                self.review
                    .cells
                    .iter()
                    .any(|cell| cell.protected && !cell.empty && !cell.ignored),
            ) << 5)
    }
}

pub(super) struct BrowserCsv {
    source: Source,
    table: Table,
    mapping: Vec<Column<'static>>,
}

impl BrowserCsv {
    pub(super) fn parse(input: &[u8], explicit: Option<Source>) -> Result<Self, PresetError> {
        let mut table = Table::parse(input, Format::Csv).map_err(PresetError::Csv)?;
        let sources = explicit.as_ref().map_or(&SOURCES[..], std::slice::from_ref);
        let mut matches = sources.iter().filter_map(|&source| {
            source
                .mapping(&table.headers)
                .map(|mapping| (source, mapping))
        });
        let (source, mut mapping) = match (matches.next(), matches.next()) {
            (Some(preset), None) => preset,
            _ if explicit.is_some() => return Err(PresetError::HeaderMismatch),
            _ => return Err(PresetError::ChooseSourceOrMapping),
        };
        if source == Source::Firefox {
            table.headers.push(Text::new(String::from("Title")));
            mapping.push(Column::Title);
            for row in &mut table.rows {
                row.push(Text::new(String::from("Firefox login")));
            }
        }
        Ok(Self {
            source,
            table,
            mapping,
        })
    }

    pub(super) fn mapped(
        input: &[u8],
        format: Format,
        mapping: Vec<Column<'static>>,
    ) -> Result<Self, PresetError> {
        let table = Table::parse(input, format).map_err(PresetError::Csv)?;
        Self::mapped_table(table, mapping)
    }

    pub(super) fn mapped_table(
        table: Table,
        mapping: Vec<Column<'static>>,
    ) -> Result<Self, PresetError> {
        if table.headers.len() != mapping.len()
            || [
                Column::Title,
                Column::Username,
                Column::Password,
                Source::Generic.address_column(),
            ]
            .iter()
            .any(|required| !mapping.contains(required))
        {
            return Err(PresetError::Csv(Failure::Mapping));
        }
        Ok(Self {
            source: Source::Generic,
            table,
            mapping,
        })
    }

    pub(super) fn bind(
        self,
        editor: &CreatedVault,
        group: GroupId,
    ) -> Result<BoundBrowserCsv, StagingError> {
        let auth = Authorized::bind(editor)?;
        let label = destination_label(editor, group).ok_or(StagingError::Destination)?;
        Ok(self.bind_route(auth, editor, group, &label))
    }

    pub(super) fn bind_workbook(
        editor: &CreatedVault,
        group: GroupId,
        workbook: &Workbook,
        index: usize,
        name: &str,
        mapping: Vec<Column<'static>>,
    ) -> Result<(BoundBrowserCsv, Vec<Projection>), XlsxError> {
        let auth = Authorized::bind(editor).map_err(XlsxError::authorization_rejected)?;
        let label = destination_label(editor, group).ok_or(XlsxError::Selection)?;
        let (table, rows) = workbook.project(index, name, &mapping, &label)?;
        let csv = Self::mapped_table(table, mapping).map_err(XlsxError::mapping_rejected)?;
        Ok((csv.bind_route(auth, editor, group, &label), rows))
    }

    fn bind_route(
        mut self,
        auth: Authorized,
        editor: &CreatedVault,
        group: GroupId,
        label: &str,
    ) -> BoundBrowserCsv {
        self.table
            .headers
            .extend(ROUTE_HEADERS.map(|name| Text::new(name.to_owned())));
        self.mapping.extend([Column::Vault, Column::BoundGroup]);
        for row in &mut self.table.rows {
            row.extend([
                Text::new(ROUTE_VAULT_LABEL.to_owned()),
                Text::new(label.to_owned()),
            ]);
        }
        BoundBrowserCsv {
            csv: self,
            auth: [auth],
            route: Route {
                vault: editor.workspace.id(),
                group,
            },
        }
    }
}

fn destination_label(editor: &CreatedVault, group: GroupId) -> Option<String> {
    with_session_result(editor.session(), |live| {
        if !group_is_live(&live.db, group) {
            return None;
        }
        Some(live.db.group(group)?.name.clone())
    })
}

pub(super) struct BoundBrowserCsv {
    csv: BrowserCsv,
    auth: [Authorized; 1],
    route: Route,
}

#[derive(Clone, Copy)]
pub(super) enum RowDecision {
    Skip,
    Add { literal: bool, separate: bool },
}

pub(super) struct BrowserStage {
    pub(super) candidate: Stage,
    pub(super) added: usize,
    pub(super) skipped: usize,
}

impl BoundBrowserCsv {
    pub(super) fn preview(
        &self,
        editor: &CreatedVault,
    ) -> Result<Vec<BrowserPreview>, StagingError> {
        if !self.auth[0].matches(editor) {
            return Err(StagingError::Destination);
        }
        let csv = &self.csv;
        let preview = csv
            .table
            .preview(&csv.mapping)
            .map_err(StagingError::Preview)?;
        let column = |kind: Column<'_>| csv.mapping.iter().position(|mapped| *mapped == kind);
        let username = column(Column::Username).ok_or(StagingError::Review)?;
        let uri = column(csv.source.address_column()).ok_or(StagingError::Review)?;
        with_session_result(editor.session(), |live| {
            let group = live.db.group(self.route.group)?;
            let entries: Vec<_> = group.entries().collect();
            let mut competing_identities = BTreeMap::new();
            for entry in &entries {
                if let Some(user) = entry.get_username() {
                    for key in [fields::URL, FIREFOX_ADDRESS, ANDROID_FACET] {
                        if let Some(value) = entry.get(key) {
                            competing_identities
                                .entry((user, address_key(value)))
                                .and_modify(|competing| *competing = true)
                                .or_insert(false);
                        }
                    }
                }
            }
            for row in &csv.table.rows {
                let user = row.get(username)?.as_str();
                let value = row.get(uri)?;
                competing_identities
                    .entry((user, address_key(value)))
                    .and_modify(|competing| *competing = true)
                    .or_insert(false);
            }
            csv.table
                .rows
                .iter()
                .zip(preview)
                .map(|(row, mut review)| {
                    let user = row.get(username)?.as_str();
                    let value = row.get(uri)?;
                    let class = address(
                        value,
                        csv.source == Source::Firefox,
                        csv.source == Source::Chrome,
                    );
                    let (issue, unknown_source_times) = row_issue(row, &csv.mapping, class);
                    review.cells.get_mut(uri)?.protected = class != Some(Address::Web);
                    let competing_account =
                        *competing_identities.get(&(user, address_key(value)))?;
                    Some(BrowserPreview {
                        review,
                        address: class,
                        issue,
                        unknown_source_times,
                        competing_account,
                    })
                })
                .collect()
        })
        .ok_or(StagingError::Destination)
    }

    #[deny(clippy::arithmetic_side_effects, clippy::map_err_ignore)]
    pub(super) fn stage(
        &self,
        editor: &CreatedVault,
        decisions: &[RowDecision],
        cancelled: impl Fn() -> bool + std::panic::RefUnwindSafe,
    ) -> Result<BrowserStage, StagingError> {
        if cancelled() {
            return Err(StagingError::Destination);
        }
        if decisions.len() != self.csv.table.rows.len() {
            return Err(StagingError::Review);
        }
        let preview = self.preview(editor)?;
        let reviewed = decisions
            .iter()
            .zip(preview)
            .map(|(decision, row)| match *decision {
                RowDecision::Skip => Ok(Decision::Skip),
                RowDecision::Add { literal, separate } => {
                    if row.issue.is_some() || (row.competing_account && !separate) {
                        return Err(StagingError::Review);
                    }
                    Ok(Decision::Add {
                        route: self.route,
                        literal,
                        separate,
                    })
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let added = reviewed
            .iter()
            .filter(|decision| matches!(decision, Decision::Add { .. }))
            .count();
        let skipped = decisions
            .len()
            .checked_sub(added)
            .ok_or(StagingError::Review)?;
        let review = Review::new(&self.csv.table, &self.csv.mapping, &reviewed, &self.auth)?;
        let Ok([candidate]) = <[Stage; 1]>::try_from(review.stage_checked(&[editor], cancelled)?)
        else {
            return Err(StagingError::Destination);
        };
        Ok(BrowserStage {
            candidate,
            added,
            skipped,
        })
    }
}

fn row_issue(
    row: &[Text],
    mapping: &[Column<'_>],
    address: Option<Address>,
) -> (Option<Issue>, u8) {
    use crate::{valid_edit_value, EntryField};
    if address.is_none() {
        return (Some(Issue::UnsafeAddress), 0);
    }
    let lookup = |name| {
        row.iter()
            .zip(mapping)
            .find_map(|(value, column)| (*column == custom(name)).then_some(value.as_str()))
    };
    if let (Some(realm), Some(form)) = (lookup(FIREFOX_REALM), lookup(FIREFOX_FORM)) {
        if (!realm.is_empty() && !form.is_empty())
            || (!form.is_empty() && web_origin(form).is_none())
        {
            return (Some(Issue::UnsafeScope), 0);
        }
    }
    let mut unknown = 0u8;
    for (value, column) in row.iter().zip(mapping) {
        let issue = match column {
            Column::OtpAuth if !value.is_empty() => crate::totp::validate_created_uri(value)
                .is_err()
                .then_some(Issue::UnsupportedOtp),
            Column::Custom {
                name: FIREFOX_GUID, ..
            } if !value.is_empty() => {
                let id = value
                    .strip_prefix('{')
                    .and_then(|rest| rest.strip_suffix('}'))
                    .unwrap_or(value);
                (id.len() != 36 || Uuid::parse_str(id).is_err()).then_some(Issue::SourceId)
            }
            Column::Custom {
                name: FIREFOX_CREATED | FIREFOX_USED | FIREFOX_CHANGED,
                ..
            } => match millis(value) {
                Ok(Some(_)) => None,
                Ok(None) => {
                    unknown = unknown.saturating_add(1);
                    None
                }
                Err(_) => Some(Issue::SourceTime),
            },
            Column::Title | Column::Username if value.trim().is_empty() => {
                Some(Issue::MissingIdentity)
            }
            Column::Password if value.is_empty() => Some(Issue::MissingIdentity),
            Column::Title | Column::Username => {
                let kind = if *column == Column::Title {
                    EntryField::Title
                } else {
                    EntryField::Username
                };
                (!valid_edit_value(kind, value)).then_some(Issue::InvalidField)
            }
            _ => None,
        };
        if issue.is_some() {
            return (issue, unknown);
        }
    }
    (None, unknown)
}
