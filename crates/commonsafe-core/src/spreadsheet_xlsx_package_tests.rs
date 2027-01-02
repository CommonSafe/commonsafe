use super::super::super::staging::{Authorized, Decision, Route, StagingError};
use super::super::super::tests::FixtureResult;
use super::*;
use crate::{
    atomic_save::created_store::CreatedStore, created_vault::CreatedVault, with_session_result,
    Vault,
};
use keepass::db::{fields, GroupId};
use std::{fs, path::PathBuf};

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../fixtures/spreadsheet-import/xlsx-packages/",
            $name,
            ".xlsx"
        ))
    };
}

const PASSWORD: &str = "Fictional XLSX package fixture only";

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn xlsx_packages_resolve_exact_sheet_links_and_preserve_typed_values() -> Result<(), XlsxError> {
    for bytes in [
        fixture!("selected-stored").as_slice(),
        fixture!("selected-deflated").as_slice(),
    ] {
        let workbook = Workbook::read(bytes)?;
        assert_eq!(workbook.sheets.len(), 2);
        assert!(workbook.select(0, "Synthetic Family").is_err());
        assert!(workbook.select(1, "Synthetic Other").is_err());
        let family = workbook.select(1, "Synthetic Family")?;
        let other = workbook.select(2, "Synthetic Other")?;
        assert_eq!(family.text((2, 5)), Some("line one\nline two, \"quoted\""));
        assert_eq!(family.text((3, 4)), Some("00043820"));
        assert_eq!(family.text((4, 3)), Some(""));
        assert_eq!(family.text((8, 6)), None);
        assert_eq!(other.text((2, 4)), Some("=literal-password-000"));
        let mapping = super::super::super::tests::mapping();
        let preview = family.preview(&mapping)?;
        assert!(preview
            .iter()
            .any(|cell| cell.coordinate == (8, 4) && cell.kind == Kind::Formula { cached: true }));
        assert!(preview
            .iter()
            .any(|cell| cell.coordinate == (8, 3) && cell.kind == Kind::Numeric { format: 164 }));
        assert!(!format!("{preview:?}").contains("00043820"));
    }
    Ok(())
}

#[test]
fn xlsx_packages_refuse_unsafe_parts_links_and_xml_before_selection() {
    for bytes in [
        fixture!("path").as_slice(),
        fixture!("collision"),
        fixture!("oversized"),
        fixture!("oversized-total"),
        fixture!("external"),
        fixture!("target-path"),
        fixture!("macro"),
        fixture!("active"),
        fixture!("formula"),
        fixture!("xml"),
        fixture!("wrong-namespace"),
    ] {
        assert!(Workbook::read(bytes).is_err());
    }
}

// These helpers are for the checked-in fictional package mutations, not the
// production ZIP reader. Invalid fixture offsets must fail the test rather
// than panic or silently mutate another field.
fn fixture_field<const N: usize>(
    input: &[u8],
    base: usize,
    offset: usize,
) -> std::io::Result<&[u8; N]> {
    input
        .get(base..)
        .and_then(|bytes| bytes.get(offset..))
        .and_then(|bytes| bytes.first_chunk())
        .fixture("Read fixed-width package fixture field")
}

fn fixture_field_mut<const N: usize>(
    input: &mut [u8],
    base: usize,
    offset: usize,
) -> std::io::Result<&mut [u8; N]> {
    input
        .get_mut(base..)
        .and_then(|bytes| bytes.get_mut(offset..))
        .and_then(|bytes| bytes.first_chunk_mut())
        .fixture("Write fixed-width package fixture field")
}

fn central(input: &[u8], wanted: &[u8]) -> std::io::Result<(usize, usize)> {
    let footer = input
        .last_chunk::<6>()
        .fixture("Read package fixture footer")?;
    let offset = u32::from_le_bytes(*fixture_field(footer, 0, 0)?);
    let mut position = usize::try_from(offset).fixture("Convert central fixture offset")?;
    loop {
        let entry = input
            .get(position..)
            .fixture("Read central fixture entry")?;
        if entry.first_chunk::<4>() != Some(b"PK\x01\x02") {
            return Err(std::io::Error::other("Expected central fixture entry"));
        }
        let len = usize::from(u16::from_le_bytes(*fixture_field(entry, 0, 28)?));
        let name = entry
            .get(46..)
            .and_then(|bytes| bytes.get(..len))
            .fixture("Read central fixture name")?;
        if name == wanted {
            let local = u32::from_le_bytes(*fixture_field(entry, 0, 42)?);
            return Ok((
                position,
                usize::try_from(local).fixture("Convert local fixture offset")?,
            ));
        }
        position = position
            .checked_add(46)
            .and_then(|first| first.checked_add(len))
            .fixture("Advance central fixture entry")?;
    }
}

#[test]
fn fixture_central_lookup_fails_without_panicking() {
    assert!(central(&[], b"missing.xml").is_err());
    assert!(central(fixture!("selected-stored"), b"missing.xml").is_err());
    assert!(fixture_field::<4>(&[0; 3], 0, 0).is_err());
    assert!(fixture_field_mut::<4>(&mut [0; 3], 0, 0).is_err());
    assert!(fixture_field::<1>(&[0], usize::MAX, 1).is_err());
}

#[test]
fn xlsx_packages_reject_crc_overlap_unsupported_flags_and_actual_expansion_mismatch(
) -> std::io::Result<()> {
    let stored = fixture!("selected-stored");
    let (first, local) = central(stored, b"[Content_Types].xml")?;
    let (second, _) = central(stored, b"_rels/.rels")?;
    let mut mutations = Vec::new();
    let mut crc = stored.to_vec();
    let crc_offset = 30usize
        .checked_add("[Content_Types].xml".len())
        .fixture("Locate fixture CRC mutation")?;
    let [byte] = fixture_field_mut(&mut crc, local, crc_offset)?;
    *byte ^= 1;
    mutations.push(crc);
    let mut overlap = stored.to_vec();
    *fixture_field_mut(&mut overlap, second, 42)? = u32::try_from(local)
        .fixture("Encode local fixture offset")?
        .to_le_bytes();
    mutations.push(overlap);
    let mut inconsistent = stored.to_vec();
    let [byte] = fixture_field_mut(&mut inconsistent, local, 6)?;
    *byte ^= 0x08;
    mutations.push(inconsistent);
    let mut encrypted = stored.to_vec();
    let [byte] = fixture_field_mut(&mut encrypted, local, 6)?;
    *byte |= 1;
    let [byte] = fixture_field_mut(&mut encrypted, first, 8)?;
    *byte |= 1;
    mutations.push(encrypted);
    let mut symlink = stored.to_vec();
    *fixture_field_mut(&mut symlink, first, 38)? = (0o120777u32 << 16).to_le_bytes();
    mutations.push(symlink);
    let mut multidisk = stored.to_vec();
    let footer = multidisk
        .last_chunk_mut::<18>()
        .fixture("Read multidisk fixture footer")?;
    let [byte] = fixture_field_mut(footer, 0, 0)?;
    *byte = 1;
    mutations.push(multidisk);
    let mut zip64 = stored.to_vec();
    let [byte] = fixture_field_mut(&mut zip64, first, 6)?;
    *byte = 45;
    mutations.push(zip64);
    let mut trailing = stored.to_vec();
    trailing.push(0);
    mutations.push(trailing);
    let mut expanded = fixture!("oversized").to_vec();
    let (entry, offset) = central(&expanded, b"doc/tabs/alpha.xml")?;
    *fixture_field_mut(&mut expanded, entry, 24)? = 32u32.to_le_bytes();
    *fixture_field_mut(&mut expanded, offset, 22)? = 32u32.to_le_bytes();
    mutations.push(expanded);
    assert!(mutations.iter().all(|bytes| Workbook::read(bytes).is_err()));
    Ok(())
}

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
    }
}

#[test]
fn xlsx_packages_stage_only_selected_text_and_preserve_encrypted_original() -> std::io::Result<()> {
    let workbook =
        Workbook::read(fixture!("selected-deflated")).fixture("Open workbook fixture")?;
    let family = workbook
        .select(1, "Synthetic Family")
        .fixture("Select Family sheet")?;
    let other = workbook
        .select(2, "Synthetic Other")
        .fixture("Select Other sheet")?;
    let columns = super::super::super::tests::mapping();
    let mut editor = CreatedVault::new(PASSWORD).fixture("Create XLSX staging fixture")?;
    let _cleanup = Cleanup(editor.workspace.path().to_owned());
    let groups = with_session_result(editor.session(), |vault| {
        let mut root = vault.db.root_mut();
        root.add_entry()
            .set_unprotected(fields::TITLE, "Fictional worksheet sentinel");
        Some(["Mail", "Finance", "Infrastructure"].map(|name| {
            let mut group = root.add_group();
            group.name = name.to_owned();
            group.id()
        }))
    })
    .fixture("Read XLSX fixture groups")?;
    editor
        .save()
        .fixture("Save original workbook destination")?;
    let auth = Authorized::bind(&editor).fixture("Authorize XLSX destination")?;
    let base = editor
        .verified_latest()
        .fixture("Read original XLSX destination")?;
    let choose = |group, literal, separate| Decision::Add {
        route: Route {
            vault: editor.workspace.id(),
            group,
        },
        literal,
        separate,
    };
    let mut selected = [Decision::Skip; 7];
    selected[0] = choose(groups[0], false, true);
    selected[1] = choose(groups[1], false, false);
    selected[6] = choose(groups[0], true, true);
    assert_eq!(
        family
            .stage_text_rows(&columns, &selected, &auth, &editor)
            .err(),
        Some(StagingError::Review)
    );
    selected[6] = Decision::Skip;
    selected[0] = choose(groups[0], false, false);
    assert_eq!(
        family
            .stage_text_rows(&columns, &selected, &auth, &editor)
            .err(),
        Some(StagingError::Review)
    );
    selected[0] = choose(groups[0], false, true);
    let exact = family
        .stage_text_rows(&columns, &selected, &auth, &editor)
        .fixture("Stage exact Family rows")?;
    let mut literal = [Decision::Skip; 4];
    literal[0] = choose(groups[2], false, false);
    assert_eq!(
        other
            .stage_text_rows(&columns, &literal, &auth, &editor)
            .err(),
        Some(StagingError::Review)
    );
    literal[0] = choose(groups[2], true, false);
    let reviewed = other
        .stage_text_rows(&columns, &literal, &auth, &editor)
        .fixture("Stage reviewed Other rows")?;
    for (kind, stage, expected) in [
        ("family", exact, &["Fixture Mail", "Fixture Bank"][..]),
        ("other", reviewed, &["Fixture Router"][..]),
    ] {
        let scratch = CreatedStore::new().fixture("Create XLSX readback workspace")?;
        let _candidate_cleanup = Cleanup(scratch.path().to_owned());
        let published = scratch
            .publish(None, &stage.bytes, |_| {})
            .fixture("Publish disposable XLSX candidate")?;
        let path = scratch.path().join(
            published
                .name
                .to_str()
                .fixture("Decode staged generation name")?,
        );
        let encrypted = fs::read(path).fixture("Read staged XLSX bytes")?;
        assert!(encrypted == stage.bytes);
        let candidate = Vault::open(&encrypted, PASSWORD).fixture("Open staged XLSX candidate")?;
        assert_eq!(stage.vault, editor.workspace.id());
        assert!(candidate.write_key().is_none());
        assert_eq!(candidate.db.iter_all_entries().count(), expected.len() + 1);
        for title in expected {
            assert!(candidate.entries().any(|(_, actual)| actual == *title));
        }
        assert!(!candidate
            .entries()
            .any(|(_, title)| title == "Fixture Formula Review"));
        let original_path = editor.workspace.path().join(
            editor
                .latest
                .as_ref()
                .fixture("Read committed XLSX generation")?
                .name
                .to_str()
                .fixture("Decode committed XLSX name")?,
        );
        assert!(fs::read(original_path).fixture("Read original XLSX bytes")? == base.bytes);
        independent(kind, &base.bytes, &encrypted)?;
    }
    let other_id = GroupId::from_uuid(uuid::Uuid::new_v4());
    selected[0] = choose(other_id, false, true);
    assert_eq!(
        family
            .stage_text_rows(&columns, &selected, &auth, &editor)
            .err(),
        Some(StagingError::Destination)
    );
    Ok(())
}

fn independent(kind: &str, original: &[u8], candidate: &[u8]) -> std::io::Result<()> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let Some(python) = std::env::var_os("COMMONSAFE_XLSX_FIXTURE_PYTHON") else {
        return Ok(());
    };
    let check = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/spreadsheet-import/xlsx-packages/check_staging.py");
    let mut process = Command::new(python)
        .arg(check)
        .arg(kind)
        .stdin(Stdio::piped())
        .spawn()
        .fixture("Launch workbook fixture reader")?;
    let mut pipe = process.stdin.take().fixture("Get workbook reader input")?;
    for bytes in [original, candidate] {
        let length = u32::try_from(bytes.len()).fixture("XLSX fixture frame exceeds u32")?;
        pipe.write_all(&length.to_le_bytes())
            .fixture("Write XLSX frame length")?;
        pipe.write_all(bytes).fixture("Write XLSX frame bytes")?;
    }
    drop(pipe);
    assert!(process
        .wait()
        .fixture("Wait for XLSX fixture reader")?
        .success());
    Ok(())
}

#[deny(clippy::arithmetic_side_effects)]
fn repeated_text_sheet(last_row: usize, tail: usize) -> Workbook {
    let headers = [((1, 1), Cell::Inline(Text::new("Text".to_owned())))];
    let cells = headers
        .into_iter()
        .chain((2..=last_row).map(|row| ((row, 1), Cell::Shared(usize::from(row == last_row)))));
    Workbook {
        sheets: vec![(
            Text::new("Synthetic Budget".to_owned()),
            Sheet {
                rows: (1..=last_row).collect(),
                cells: cells.collect(),
                shared: vec![
                    Text::new("x".repeat(MAX_FIELD)),
                    Text::new("y".repeat(tail)),
                ],
            },
        )],
    }
}

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn xlsx_projection_counts_expanded_text_and_does_not_retain_ignored_values() -> Result<(), XlsxError>
{
    let group = "Fictional destination";
    let headers = "Text".len() + ROUTE_HEADERS.iter().map(|name| name.len()).sum::<usize>();
    let route_bytes = ROUTE_VAULT_LABEL.len() + group.len();
    let rows = (MAX_INPUT - headers) / (MAX_FIELD + route_bytes) + 1;
    let tail = MAX_INPUT - headers - (rows - 1) * MAX_FIELD - rows * route_bytes;
    let last_row = rows.checked_add(1).ok_or(XlsxError::Limit)?;
    let at = repeated_text_sheet(last_row, tail);
    let (table, _) = at.project(1, "Synthetic Budget", &[Column::Notes], group)?;
    assert_eq!(
        table
            .rows
            .last()
            .and_then(|row| row.first())
            .map(|text| text.len()),
        Some(tail)
    );
    assert!(matches!(
        at.project(
            1,
            "Synthetic Budget",
            &[Column::Notes],
            "A longer fictional destination"
        ),
        Err(XlsxError::Limit)
    ));
    let over = repeated_text_sheet(last_row, tail + 1);
    assert!(matches!(
        over.project(1, "Synthetic Budget", &[Column::Notes], group),
        Err(XlsxError::Limit)
    ));
    let (table, _) = over.project(1, "Synthetic Budget", &[Column::Ignore], group)?;
    assert_eq!(table.rows.len(), rows);
    assert!(table
        .rows
        .iter()
        .all(|row| row.first().is_some_and(|cell| cell.is_empty())));
    Ok(())
}

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn xlsx_projection_limits_rectangular_slots_even_for_empty_ignored_cells() -> Result<(), XlsxError>
{
    let mapping: Vec<_> = (0..MAX_COLUMNS).map(|_| Column::Ignore).collect();
    let fit = MAX_PROJECTED_CELLS / (MAX_COLUMNS + ROUTE_HEADERS.len()) - 1;
    let mut sheet = Sheet {
        rows: (1..=fit + 1).collect(),
        cells: (1..=MAX_COLUMNS)
            .map(|column| {
                (
                    (1, column),
                    Cell::Inline(Text::new(format!("Fictional {column}"))),
                )
            })
            .collect(),
        shared: Vec::new(),
    };
    assert_eq!(sheet.project(&mapping, "")?.0.rows.len(), fit);
    sheet.rows.insert(fit + 2);
    assert!(matches!(sheet.project(&mapping, ""), Err(XlsxError::Limit)));
    Ok(())
}

#[test]
fn oversized_xlsx_destination_review_creates_no_recovery_candidate() -> std::io::Result<()> {
    use super::super::super::browser::BrowserCsv;
    let mut workbook = repeated_text_sheet(MAX_INPUT / MAX_FIELD + 2, MAX_FIELD);
    let sheet = &mut workbook
        .sheets
        .first_mut()
        .fixture("Missing oversized fixture sheet")?
        .1;
    for (index, name) in ["Title", "Address", "User"].into_iter().enumerate() {
        let column = index + 2;
        sheet
            .cells
            .insert((1, column), Cell::Inline(Text::new(name.to_owned())));
        for &row in sheet.rows.range(2..) {
            sheet
                .cells
                .insert((row, column), Cell::Inline(Text::new("fixture".to_owned())));
        }
    }
    let mut editor =
        CreatedVault::new(PASSWORD).fixture("Create oversized workbook fixture destination")?;
    let _cleanup = Cleanup(editor.workspace.path().to_owned());
    let group = with_session_result(editor.session(), |live| Some(live.db.root().id()))
        .fixture("Locate oversized workbook destination group")?;
    editor
        .save()
        .fixture("Save oversized workbook destination")?;
    let base = editor
        .workspace
        .load()
        .fixture("Read oversized workbook fixture head")?;
    let review = BrowserCsv::bind_workbook(
        &editor,
        group,
        &workbook,
        1,
        "Synthetic Budget",
        vec![
            Column::Password,
            Column::Title,
            Column::BrowserAddress {
                firefox: false,
                chrome: false,
            },
            Column::Username,
        ],
    );
    assert!(matches!(review, Err(XlsxError::Limit)));
    assert!(
        editor
            .workspace
            .load()
            .fixture("Verify oversized workbook fixture head")?
            == base
    );
    assert!(editor.workspace.recovery_slot_empty(&base));
    Ok(())
}
