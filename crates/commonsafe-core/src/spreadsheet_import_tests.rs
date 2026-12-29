#![deny(clippy::indexing_slicing, clippy::unwrap_used)]

use super::*;
use sha2::{Digest, Sha256};

const CSV: &[u8] = include_bytes!("../../../fixtures/spreadsheet-import/valid-and-conflicts.csv");
const TSV: &[u8] = include_bytes!("../../../fixtures/spreadsheet-import/alternate-delimiter.tsv");

pub(super) fn mapping() -> [Column<'static>; 9] {
    [
        Column::Title,
        Column::Url,
        Column::Username,
        Column::Password,
        Column::Notes,
        Column::Group,
        Column::Vault,
        Column::Custom {
            name: "Recovery Code",
            protected: true,
        },
        Column::Custom {
            name: "Other Info",
            protected: false,
        },
    ]
}

#[derive(serde::Deserialize)]
struct CorpusExpectations {
    hashes: BTreeMap<String, String>,
    records_exact: Vec<Vec<String>>,
}

#[test]
fn csv_and_tsv_match_independent_exact_corpus() -> Result<(), Box<dyn std::error::Error>> {
    let expected: CorpusExpectations = serde_json::from_slice(include_bytes!(
        "../../../fixtures/spreadsheet-import/expected.json"
    ))?;
    assert_eq!(
        Some(&data_encoding::HEXLOWER.encode(&Sha256::digest(CSV))),
        expected.hashes.get("valid-and-conflicts.csv")
    );
    assert_eq!(
        Some(&data_encoding::HEXLOWER.encode(&Sha256::digest(TSV))),
        expected.hashes.get("alternate-delimiter.tsv")
    );
    let rows = expected.records_exact;
    let (tsv_rows, _) = rows
        .split_first_chunk::<3>()
        .ok_or("TSV fixture needs three expected rows")?;
    for (format, bytes, expected_rows) in [
        (Format::Csv, CSV, rows.as_slice()),
        (Format::Tsv, TSV, tsv_rows),
    ] {
        let table = Table::parse(bytes, format)
            .map_err(|error| format!("Could not parse corpus: {error:?}"))?;
        assert!(table.headers.iter().map(|header| header.as_str()).eq([
            "Account Name",
            "Website",
            "Login",
            "Secret",
            "Notes",
            "Group",
            "Vault",
            "Recovery Code",
            "Other Info",
        ]));
        assert_eq!(table.rows.len(), expected_rows.len());
        for (actual, exact) in table.rows.iter().zip(expected_rows) {
            assert!(actual
                .iter()
                .map(|cell| cell.as_str())
                .eq(exact.iter().map(String::as_str)));
        }
    }
    Ok(())
}

#[test]
fn preview_redacts_every_value_and_distinguishes_exact_duplicate_and_conflict(
) -> Result<(), Failure> {
    let table = Table::parse(CSV, Format::Csv)?;
    let preview = table.preview(&mapping())?;
    assert_eq!(preview.len(), 10);
    for index in [0, 5, 6] {
        assert_eq!(
            preview.get(index).map(|row| row.competing_values),
            Some(true)
        );
    }
    assert_eq!(preview.get(6).and_then(|row| row.duplicate_of), Some(1));
    assert!(preview
        .iter()
        .enumerate()
        .filter(|(i, _)| ![0, 5, 6].contains(i))
        .all(|(_, row)| { !row.competing_values && row.duplicate_of.is_none() }));
    let cell = |row: usize, column| {
        preview
            .get(row)
            .and_then(|preview| preview.cells.get(column))
    };
    assert!(cell(2, 3).is_some_and(|entry| entry.formula_like && !entry.empty));
    assert!(cell(3, 3).is_some_and(|entry| entry.empty));
    for (column, protected) in [(3, true), (4, true), (7, true), (8, false)] {
        assert_eq!(
            cell(0, column).map(|entry| entry.protected),
            Some(protected)
        );
    }
    let rendered = format!("{preview:?}");
    for marker in [
        "Fixture Mail",
        "demo@",
        "fixture-admin",
        "000018",
        "literal-password",
        "Family",
        "Recovery Code",
    ] {
        assert!(!rendered.contains(marker));
    }
    Ok(())
}

#[test]
fn supplied_negative_fixtures_and_strict_quoting_fail_without_partial_result() -> Result<(), Failure>
{
    for (bytes, error) in [
        (
            include_bytes!("../../../fixtures/spreadsheet-import/duplicate-headers.csv").as_slice(),
            Failure::Header,
        ),
        (
            include_bytes!("../../../fixtures/spreadsheet-import/nonrectangular.csv").as_slice(),
            Failure::Width,
        ),
        (
            include_bytes!("../../../fixtures/spreadsheet-import/malformed-unclosed-quote.csv")
                .as_slice(),
            Failure::Syntax,
        ),
        (b"A,B\nnot\"quoted,no\n".as_slice(), Failure::Syntax),
        (b"A,B\n\"value\" ,no\n".as_slice(), Failure::Syntax),
        (b"A,B\rbare,no\n".as_slice(), Failure::Syntax),
        (b"A,B\n\x00,no\n".as_slice(), Failure::ControlCharacter),
        (b"Name, name \nno,no\n".as_slice(), Failure::Header),
        (b"A,B\n\n".as_slice(), Failure::Width),
        (b"A,B\n".as_slice(), Failure::Empty),
    ] {
        assert_eq!(Table::parse(bytes, Format::Csv).err(), Some(error));
    }
    assert!(matches!(
        Table::parse(b"A,B\n\xff,no\n", Format::Csv),
        Err(Failure::Encoding(error)) if error.valid_up_to() == 4 && error.error_len() == Some(1)
    ));
    let table = Table::parse(b"A,B,C\n\t=literal,0000,\n", Format::Csv)?;
    assert_eq!(table.rows.len(), 1);
    let row = table.rows.first().ok_or(Failure::Width)?;
    assert_eq!(row.first().map(|cell| cell.as_str()), Some("\t=literal"));
    assert_eq!(row.get(2).map(|cell| cell.as_str()), Some(""));
    Ok(())
}

#[test]
fn malformed_mapping_is_rejected_and_unscoped_rows_do_not_match() -> Result<(), Failure> {
    let table = Table::parse(CSV, Format::Csv)?;
    let mut columns = mapping();
    columns[1] = Column::Title;
    assert_eq!(table.preview(&columns).err(), Some(Failure::Mapping));
    for reserved in [
        "otp",
        " kPeX_pAsSkEy_future ",
        "password",
        " password ",
        "Email",
    ] {
        let mut columns = mapping();
        columns[7] = Column::Custom {
            name: reserved,
            protected: true,
        };
        assert_eq!(table.preview(&columns).err(), Some(Failure::Mapping));
    }
    let mut columns = mapping();
    columns[7] = Column::Custom {
        name: " OTHER INFO ",
        protected: true,
    };
    assert_eq!(table.preview(&columns).err(), Some(Failure::Mapping));
    columns = mapping();
    columns[8] = Column::Ignore;
    let preview = table.preview(&columns)?;
    assert!(preview
        .first()
        .and_then(|row| row.cells.get(8))
        .is_some_and(|cell| cell.ignored));
    let (_, narrowed) = columns.split_last().ok_or(Failure::Mapping)?;
    assert_eq!(table.preview(narrowed).err(), Some(Failure::Mapping));

    let table = Table::parse(
        b"Title,Url,Login,Group,Vault\nOne,url,user,g,\nTwo,url,user,g,\n",
        Format::Csv,
    )?;
    let preview = table.preview(&[
        Column::Title,
        Column::Url,
        Column::Username,
        Column::Group,
        Column::Vault,
    ])?;
    assert!(preview
        .iter()
        .all(|row| row.incomplete_identity && row.duplicate_of.is_none() && !row.competing_values));
    Ok(())
}

#[test]
fn byte_field_column_and_row_limits_fail_closed() -> Result<(), Failure> {
    assert_eq!(
        Table::parse(&vec![b'A'; MAX_INPUT + 1], Format::Csv).err(),
        Some(Failure::Limit)
    );
    let field = "x".repeat(MAX_FIELD);
    assert!(Table::parse(format!("A\n{field}").as_bytes(), Format::Csv).is_ok());
    assert_eq!(
        Table::parse(format!("A\n{field}x").as_bytes(), Format::Csv).err(),
        Some(Failure::Limit)
    );
    let quoted = "\"\"".repeat(MAX_FIELD);
    assert!(Table::parse(format!("A\n\"{quoted}\"\n").as_bytes(), Format::Csv).is_ok());
    assert_eq!(
        Table::parse(format!("A\n\"{quoted}x\"\n").as_bytes(), Format::Csv).err(),
        Some(Failure::Limit)
    );
    let rows = "x\n".repeat(MAX_ROWS);
    assert_eq!(
        Table::parse(format!("A\n{rows}").as_bytes(), Format::Csv)?
            .rows
            .len(),
        MAX_ROWS
    );
    assert_eq!(
        Table::parse(format!("A\n{rows}x\n").as_bytes(), Format::Csv).err(),
        Some(Failure::Limit)
    );
    let wide = (0..MAX_COLUMNS + 1)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        Table::parse(wide.as_bytes(), Format::Csv).err(),
        Some(Failure::Limit)
    );
    Ok(())
}

#[test]
fn preview_refuses_nonrectangular_internal_rows_regardless_of_mapping() -> Result<(), Failure> {
    for row in [0, 10] {
        let mut table = Table::parse(CSV, Format::Csv)?;
        table
            .rows
            .first_mut()
            .ok_or(Failure::Width)?
            .resize_with(row, || Text::new(String::new()));
        assert_eq!(table.preview(&mapping()).err(), Some(Failure::Width));
    }
    Ok(())
}

#[test]
fn quoted_and_unquoted_fields_preserve_multibyte_boundaries_at_the_byte_limit(
) -> Result<(), Failure> {
    let unicode = "界".repeat(MAX_FIELD / 3);
    let exact = format!("{unicode}\"edge");
    let quoted_exact = format!("{unicode}\"\"");
    let unquoted_exact = format!("{unicode}e");
    let csv = format!("A,B\r\n\"{quoted_exact}\",思\r\n{unquoted_exact},終\r\n");
    let table = Table::parse(csv.as_bytes(), Format::Csv)?;
    assert!(table
        .rows
        .iter()
        .zip([format!("{unicode}\""), unquoted_exact])
        .all(|(row, expected)| {
            row.first().map(|cell| cell.as_str()) == Some(expected.as_str())
        }));
    let oversized = format!("A\n\"{}\"", exact.replace('"', "\"\""));
    assert_eq!(
        Table::parse(oversized.as_bytes(), Format::Csv).err(),
        Some(Failure::Limit)
    );
    Ok(())
}

pub(in crate::created_vault) trait FixtureResult<T> {
    fn fixture(self, context: &'static str) -> std::io::Result<T>;
}

impl<T> FixtureResult<T> for Option<T> {
    fn fixture(self, context: &'static str) -> std::io::Result<T> {
        self.ok_or_else(|| std::io::Error::other(context))
    }
}

impl<T, E: std::fmt::Debug> FixtureResult<T> for Result<T, E> {
    fn fixture(self, context: &'static str) -> std::io::Result<T> {
        self.map_err(|error| std::io::Error::other(format!("{context}: {error:?}")))
    }
}
