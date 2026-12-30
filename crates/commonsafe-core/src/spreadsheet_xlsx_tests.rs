#![deny(clippy::indexing_slicing, clippy::unwrap_used)]

use super::*;

const FAMILY: &[u8] = include_bytes!("../../../fixtures/spreadsheet-import/xlsx-parts/family.xml");
const OTHER: &[u8] = include_bytes!("../../../fixtures/spreadsheet-import/xlsx-parts/other.xml");
const SHARED: &[u8] = include_bytes!("../../../fixtures/spreadsheet-import/xlsx-parts/shared.xml");
const STYLES: &[u8] = include_bytes!("../../../fixtures/spreadsheet-import/xlsx-parts/styles.xml");

#[test]
fn xlsx_selected_sheet_retains_text_coordinates_and_redacts_preview() -> Result<(), XlsxError> {
    let parts = WorkbookParts {
        sheets: &[FAMILY, OTHER],
        shared: Some(SHARED),
        styles: Some(STYLES),
    };
    assert_eq!(parts.select(0).err(), Some(XlsxError::Selection));
    assert_eq!(parts.select(3).err(), Some(XlsxError::Selection));
    let family = parts.select(1)?;
    let other = parts.select(2)?;
    assert_eq!(family.rows.len(), 8);
    assert_eq!(other.rows.len(), 5);
    assert_eq!(family.text((2, 4)), Some("  fixture,\"quoted\"👩‍💻  "));
    assert_eq!(family.text((2, 5)), Some("line one\nline two, \"quoted\""));
    assert_eq!(family.text((3, 8)), Some("009900"));
    assert_eq!(family.text((8, 1)), Some("Fixture Formula Review"));
    assert_eq!(family.text((8, 3)), None);
    assert_eq!(family.text((8, 4)), None);
    assert_eq!(family.text((4, 3)), Some(""));
    assert_eq!(family.text((8, 6)), None);
    assert_eq!(family.text((8, 8)), Some(""));
    assert_eq!(family.text((8, 9)), None);
    assert_eq!(other.text((2, 4)), Some("=literal-password-000"));

    let columns = super::super::tests::mapping();
    let preview = family.preview(&columns)?;
    assert_eq!(preview.len(), 7 * 9);
    let find = |row, column| {
        preview
            .iter()
            .find(|cell| cell.coordinate == (row, column))
            .ok_or(XlsxError::Coordinates)
    };
    assert_eq!(find(8, 1)?.kind, Kind::SharedText);
    assert_eq!(find(8, 3)?.kind, Kind::Numeric { format: 164 });
    assert_eq!(find(8, 4)?.kind, Kind::Formula { cached: true });
    assert!(find(8, 4)?.protected);
    assert_eq!(find(8, 6)?.kind, Kind::Missing);
    assert_eq!(find(8, 9)?.kind, Kind::Missing);
    assert_eq!(find(4, 3)?.kind, Kind::EmptyText);
    assert_eq!(find(8, 8)?.kind, Kind::EmptyText);
    let other_preview = other.preview(&columns)?;
    assert_eq!(other_preview.len(), 4 * 9);
    let literal = other_preview.get(3).ok_or(XlsxError::Coordinates)?;
    assert_eq!(literal.coordinate, (2, 4));
    assert_eq!(literal.kind, Kind::InlineText);
    assert!(literal.literal_review && literal.protected);
    let formatted = format!("{preview:?} {other_preview:?}");
    for text in [
        "Fixture Formula Review",
        "000000",
        "1+0",
        "00043820",
        "literal-password",
        "quoted",
    ] {
        assert!(!formatted.contains(text));
    }
    Ok(())
}

fn simple_sheet(xml: &str, shared: Option<&[u8]>) -> Result<Sheet, XlsxError> {
    let sheet = format!("<worksheet xmlns=\"{MAIN}\"><sheetData>{xml}</sheetData></worksheet>");
    WorkbookParts {
        sheets: &[sheet.as_bytes()],
        shared,
        styles: None,
    }
    .select(1)
}

#[test]
fn xlsx_strict_parts_reject_unsafe_and_ambiguous_markup_without_data() -> Result<(), XlsxError> {
    for xml in [
        "<row r='1'><c r='A2' t='inlineStr'><is><t>text</t></is></c></row>",
        "<row r='1'><c r='A1'><v>1</v></c><c r='A1'><v>2</v></c></row>",
        "<row r='1'/><row r='1'/>",
        "<row r='1'><c r='AG1'/></row>",
        "<row r='4098'><c r='A4098'/></row>",
        "<row r='1'><c r='A1' t='s'><v>1</v></c></row>",
        "<row r='1'><c r='A1' t='b'><v>1</v></c></row>",
        "<row r='1'><c r='A1'><f t='shared'>1</f><v>1</v></c></row>",
        "<row r='1'><c r='A1' t='inlineStr'><is><t>&custom;</t></is></c></row>",
        "<row r='1'><c r='A1' t='inlineStr'><is><t>_x000D_</t></is></c></row>",
        "<row r='1'><c r='A1' t='inlineStr'><is><r><t>rich</t></r></is></c></row>",
        "<row xmlns='urn:unrelated' r='1'/>",
        "<row r='1'><c r='A1' s='1'><v>123</v></c></row>",
        "<row r='1'><c r='A1'><v>NaN</v></c></row>",
    ] {
        assert!(simple_sheet(xml, Some(SHARED)).is_err());
    }
    for source in [
        FAMILY.split_last().ok_or(XlsxError::Xml)?.1.to_vec(),
        [
            b"<!DOCTYPE worksheet [<!ENTITY external SYSTEM 'file:///blocked'>]>".as_slice(),
            FAMILY,
        ]
        .concat(),
        vec![b' '; MAX_PART_BYTES + 1],
    ] {
        assert!(WorkbookParts {
            sheets: &[&source],
            shared: None,
            styles: None
        }
        .select(1)
        .is_err());
    }
    Ok(())
}

#[test]
fn xlsx_xml_character_references_and_missing_columns_keep_exact_meaning() -> Result<(), XlsxError> {
    let sheet = simple_sheet(
        "<row r='1'><c r='A1' t='inlineStr'><is><t>Header</t></is></c></row>\
         <row r='3'><c r='A3' t='inlineStr'><is><t> &amp;&lt;&#xD;&#10;é </t></is></c></row>",
        None,
    )?;
    assert_eq!(sheet.text((3, 1)), Some(" &<\r\né "));
    assert_eq!(sheet.text((2, 1)), None);
    Ok(())
}

#[test]
fn xlsx_part_totals_and_header_mapping_fail_closed() -> Result<(), XlsxError> {
    let max_part = vec![b' '; MAX_PART_BYTES];
    let parts = WorkbookParts {
        sheets: &[FAMILY, &max_part, &max_part, &max_part, &max_part],
        shared: None,
        styles: None,
    };
    assert_eq!(parts.select(1).err(), Some(XlsxError::Limit));
    let deep = format!(
        "{open}{close}",
        open = "<x>".repeat(MAX_XML_DEPTH),
        close = "</x>".repeat(MAX_XML_DEPTH)
    );
    assert_eq!(simple_sheet(&deep, None).err(), Some(XlsxError::Limit));

    let sheet = simple_sheet(
        "<row r='1'><c r='A1' t='inlineStr'><is><t>Name</t></is></c><c r='B1' t='inlineStr'><is><t> NAME </t></is></c><c r='C1' t='inlineStr'><is><t>Group</t></is></c></row>",
        None,
    )?;
    assert_eq!(
        sheet
            .preview(&[Column::Title, Column::Vault, Column::Group])
            .err(),
        Some(XlsxError::Mapping)
    );
    Ok(())
}

#[test]
fn rejects_invalid_xml_with_redacted_typed_causes() -> Result<(), XlsxError> {
    assert!(matches!(
        xml(b"\xff"),
        Err(XlsxError::XmlEncoding(error)) if error.valid_up_to() == 0
    ));

    let text = format!(r#"<worksheet xmlns="{MAIN}"><FictionalMarker></OtherMarker></worksheet>"#);
    let Some(structure) = xml(text.as_bytes()).err() else {
        return Err(XlsxError::Xml);
    };
    assert_eq!(structure, XlsxError::XmlRead(XmlReadFailure::Structure));
    assert!(!format!("{structure:?}").contains("Marker"));

    let text = format!(r#"<worksheet xmlns="{MAIN}" name="first" name="second"/>"#);
    assert!(matches!(
        xml(text.as_bytes()),
        Err(XlsxError::XmlAttribute(AttrError::Duplicated(..)))
    ));

    let overflow = format!("{}0", usize::MAX);
    assert_eq!(uint(&overflow), Err(XlsxError::Limit));
    Ok(())
}

#[test]
fn review_diagnostics_keep_only_closed_workbook_categories() -> std::io::Result<()> {
    assert_eq!(
        XlsxError::authorization_rejected(StagingError::Destination),
        XlsxError::AuthorizationRejected(WorkbookAuthorizationCause::Destination)
    );
    assert_eq!(
        XlsxError::mapping_rejected(PresetError::Csv(Failure::Mapping)),
        XlsxError::MappingRejected(WorkbookMappingCause::Csv(CsvReviewCause::Mapping))
    );
    let fictional = vec![b'x', 0xff];
    let encoding = std::str::from_utf8(&fictional)
        .err()
        .ok_or_else(|| std::io::Error::other("Synthetic review encoding error unavailable"))?;
    let failure = XlsxError::columns_rejected(Failure::Encoding(encoding));
    assert_eq!(
        failure,
        XlsxError::MappingRejected(WorkbookMappingCause::Csv(CsvReviewCause::Encoding))
    );
    assert!(!format!("{failure:?}").contains("valid_up_to"));
    Ok(())
}

#[test]
fn stage_review_diagnostics_distinguish_preview_and_projection_without_offsets(
) -> std::io::Result<()> {
    let fictional = vec![b'x', 0xff];
    let encoding = std::str::from_utf8(&fictional)
        .err()
        .ok_or_else(|| std::io::Error::other("Synthetic workbook encoding error unavailable"))?;
    let preview = StagingError::WorkbookPreview(XlsxError::XmlEncoding(encoding).into());
    let projection = StagingError::WorkbookProjection(XlsxError::Mapping.into());
    assert_eq!(
        preview,
        StagingError::WorkbookPreview(WorkbookReviewCause::XmlEncoding)
    );
    assert_eq!(
        projection,
        StagingError::WorkbookProjection(WorkbookReviewCause::Mapping)
    );
    assert!(!format!("{preview:?}").contains("valid_up_to"));
    Ok(())
}
