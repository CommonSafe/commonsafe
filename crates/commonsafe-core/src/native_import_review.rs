//! Mac synthetic-library import ABI. The file choices are compiled-in,
//! fictional fixtures whose bytes never cross into Swift.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::{
    browser::{BoundBrowserCsv, BrowserCsv, RowDecision, Source},
    xlsx::{
        package::{Projection, Workbook},
        XlsxError,
    },
    Column, Format,
};
use crate::{
    atomic_save::created_store::ImportFile,
    created_vault::{Access, Committed, CreatedVault},
    with_session_result, with_session_state,
};
use keepass::db::GroupId;
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use uuid::Uuid;

#[path = "native_multi_import.rs"]
mod multi;

struct Scope {
    workspace: Uuid,
    session: u64,
    revision: u64,
    base: Committed,
    file: ImportFile,
}

impl Scope {
    fn bind(editor: &CreatedVault, session: u64, bytes: &'static [u8]) -> Option<Self> {
        if !editor.workspace.is_test_library()
            || !matches!(editor.access, Access::Editing(handle) if handle == session)
        {
            return None;
        }
        let base = editor.workspace.load().ok()?;
        if editor.latest.as_ref() != Some(&base) {
            return None;
        }
        let revision = with_session_result(session, |vault| {
            vault.write_key()?;
            vault.app_owned_revision
        })?;
        let file = editor.workspace.new_import_file(bytes).ok()?;
        Some(Self {
            workspace: editor.workspace.id(),
            session,
            revision,
            base,
            file,
        })
    }

    fn current(&self, editor: &CreatedVault) -> bool {
        editor.workspace.is_test_library()
            && editor.workspace.id() == self.workspace
            && matches!(editor.access, Access::Editing(handle) if handle == self.session)
            && editor.latest.as_ref() == Some(&self.base)
            && with_session_result(self.session, |live| live.app_owned_revision)
                == Some(self.revision)
            && editor.workspace.load().ok().as_ref() == Some(&self.base)
            && self.file.read().is_ok()
    }
}

struct WorkbookSource {
    scope: Arc<Scope>,
    book: Workbook,
    closed: AtomicBool,
}

struct WorksheetReview {
    source: Arc<WorkbookSource>,
    rows: Vec<Projection>,
}

struct Review {
    scope: Arc<Scope>,
    input: BoundBrowserCsv,
    worksheet: Option<WorksheetReview>,
}

fn mapped_column(code: u8) -> Option<Column<'static>> {
    Some(match code {
        0 => Column::Ignore,
        1 => Column::Title,
        2 => Column::BrowserAddress {
            firefox: false,
            chrome: false,
        },
        3 => Column::Username,
        4 => Column::Password,
        5 => Column::Notes,
        6 => Column::Custom {
            name: "Recovery Code",
            protected: true,
        },
        7 => Column::Custom {
            name: "Other Info",
            protected: false,
        },
        _ => return None,
    })
}

#[deny(clippy::cast_possible_truncation)]
impl Review {
    fn open(
        editor: &CreatedVault,
        session: u64,
        group: GroupId,
        fixture: u32,
        preset: u32,
        mapping: &[u8],
    ) -> Option<Self> {
        let source: &'static [u8] = match fixture {
            1 => include_bytes!("../../../fixtures/native-import-review/mapped.csv"),
            2 => include_bytes!("../../../fixtures/native-import-review/mapped.tsv"),
            3 => include_bytes!("../../../fixtures/browser-csv-import/chrome.csv"),
            4 => include_bytes!("../../../fixtures/browser-csv-import/firefox.csv"),
            5 => include_bytes!("../../../fixtures/browser-csv-import/apple.csv"),
            6 => include_bytes!("../../../fixtures/native-import-review/malformed.csv"),
            _ => return None,
        };
        let scope = Arc::new(Scope::bind(editor, session, source)?);
        let bytes = scope.file.read().ok()?;
        let input = if matches!(fixture, 1 | 2 | 6) {
            if preset != 0 || mapping.len() != 5 || mapping.iter().any(|&code| code > 5) {
                return None;
            }
            let columns = mapping
                .iter()
                .copied()
                .map(mapped_column)
                .collect::<Option<Vec<_>>>()?;
            BrowserCsv::mapped(
                &bytes,
                if fixture == 2 {
                    Format::Tsv
                } else {
                    Format::Csv
                },
                columns,
            )
            .ok()?
        } else {
            let source = match preset {
                0 => None,
                1 => Some(Source::Chrome),
                2 => Some(Source::Firefox),
                3 => Some(Source::Apple),
                _ => return None,
            };
            if !mapping.is_empty() {
                return None;
            }
            BrowserCsv::parse(&bytes, source).ok()?
        }
        .bind(editor, group)
        .ok()?;
        let result = Self {
            scope,
            input,
            worksheet: None,
        };
        result.current(editor).then_some(result)
    }

    fn open_sheet(
        editor: &CreatedVault,
        source: Arc<WorkbookSource>,
        group: GroupId,
        index: usize,
        name: &str,
        codes: &[u8],
    ) -> Result<Self, XlsxError> {
        if source.closed.load(Ordering::Acquire) || !source.scope.current(editor) {
            return Err(XlsxError::Selection);
        }
        let columns = codes
            .iter()
            .copied()
            .map(mapped_column)
            .collect::<Option<Vec<_>>>()
            .ok_or(XlsxError::Mapping)?;
        let (input, rows) =
            BrowserCsv::bind_workbook(editor, group, &source.book, index, name, columns)?;
        let review = Self {
            scope: source.scope.clone(),
            input,
            worksheet: Some(WorksheetReview { source, rows }),
        };
        review
            .current(editor)
            .then_some(review)
            .ok_or(XlsxError::Selection)
    }

    fn current(&self, editor: &CreatedVault) -> bool {
        !self.closed() && self.scope.current(editor)
    }

    fn closed(&self) -> bool {
        self.worksheet
            .as_ref()
            .is_some_and(|sheet| sheet.source.closed.load(Ordering::Acquire))
    }

    fn rows(&self, editor: &CreatedVault) -> Option<Vec<(u32, u32)>> {
        let preview = self.input.preview(editor).ok()?;
        if let Some(sheet) = &self.worksheet {
            return sheet
                .rows
                .iter()
                .map(|row| {
                    let flags = match row.mapped {
                        Some(index) => preview.get(index)?.flags(),
                        None => 1,
                    };
                    Some((row.number, row.flags | flags))
                })
                .collect();
        }
        preview
            .iter()
            .enumerate()
            .map(|(index, row)| Some((u32::try_from(index).ok()?, row.flags())))
            .collect()
    }

    fn stage(&self, editor: &CreatedVault, choices: &[u8]) -> Option<(u32, u32)> {
        if !self.current(editor) {
            return None;
        }
        let visible = self.rows(editor)?;
        if choices.len() != visible.len()
            || choices
                .iter()
                .zip(&visible)
                .any(|(&choice, &(_, flags))| choice != 0 && flags & 1 != 0)
        {
            return None;
        }
        let total = choices.len();
        let selected = if let Some(sheet) = &self.worksheet {
            choices
                .iter()
                .copied()
                .zip(&sheet.rows)
                .filter_map(|(choice, row)| row.mapped.map(|_| choice))
                .collect::<Vec<_>>()
        } else {
            choices.to_vec()
        };
        let choices = selected
            .iter()
            .map(|&choice| match choice {
                0 => Some(RowDecision::Skip),
                1 | 3 | 5 | 7 => Some(RowDecision::Add {
                    literal: choice & 2 != 0,
                    separate: choice & 4 != 0,
                }),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        let staged = self.input.stage(editor, &choices, || self.closed()).ok()?;
        if staged.candidate.vault != self.scope.workspace || !self.current(editor) {
            return None;
        }
        let skipped = if self.worksheet.is_some() {
            total.checked_sub(staged.added)?
        } else {
            staged.skipped
        };
        let counts = (
            u32::try_from(staged.added).ok()?,
            u32::try_from(skipped).ok()?,
        );
        with_session_state(self.scope.session, |live, closing| {
            let cancelled = || closing.load(Ordering::Acquire);
            if live.app_owned_revision != Some(self.scope.revision) {
                return None;
            }
            editor
                .workspace
                .write_recovery(
                    &self.scope.base,
                    &staged.candidate.bytes,
                    || cancelled() || self.closed() || self.scope.file.read().is_err(),
                    || {},
                )
                .ok()?;
            Some(counts)
        })
    }
}

type Visit = extern "C" fn(*mut c_void, u32, u32);

#[repr(C)]
pub struct ImportResult {
    added: u32,
    skipped: u32,
}

/// # Safety
/// The editor must remain a valid shared borrow. Non-null group points to an
/// initialized UUID array. A nonempty mapping must contain count initialized
/// bytes. Both inputs remain readable and immutable until return.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_import_begin(
    editor: &CreatedVault,
    session: u64,
    group: *const [u8; 16],
    fixture: u32,
    preset: u32,
    mapping: *const u8,
    count: usize,
) -> *mut c_void {
    if group.is_null() || count > 5 || (count != 0 && mapping.is_null()) {
        return std::ptr::null_mut();
    }
    let columns = if count == 0 {
        &[]
    } else {
        // SAFETY: The non-null mapping is checked against the supported count and
        // the caller guarantees that many initialized bytes through this call.
        unsafe { std::slice::from_raw_parts(mapping, count) }
    };
    // SAFETY: The checked non-null group points to a readable, initialized UUID array.
    let group = GroupId::from_uuid(Uuid::from_bytes(unsafe { *group }));
    Review::open(editor, session, group, fixture, preset, columns)
        .map_or(std::ptr::null_mut(), |review| {
            Box::into_raw(Box::new(review)).cast()
        })
}

/// # Safety
/// A non-null review must be a uniquely owned handle returned by import_begin
/// or workbook_review. Close consumes it once and requires no active borrows.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_import_close(review: *mut c_void) {
    if !review.is_null() {
        // SAFETY: The caller transfers ownership of the original review box exactly once.
        drop(unsafe { Box::from_raw(review.cast::<Review>()) });
    }
}

/// # Safety
/// A non-null review must be a valid shared Review borrow for the call. The
/// editor and review may not be mutated or freed during that borrow.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_import_current(
    editor: &CreatedVault,
    review: *const c_void,
) -> i32 {
    i32::from(
        // SAFETY: A non-null review is shared and remains live until return.
        unsafe { review.cast::<Review>().as_ref() }.is_some_and(|review| review.current(editor)),
    )
}

/// # Safety
/// A non-null review and editor are shared borrows for the call. The callback
/// must accept context synchronously without reentrancy or releasing either
/// borrow. Discard visitor output when this function returns nonzero.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_import_visit(
    editor: &CreatedVault,
    review: *const c_void,
    context: *mut c_void,
    visit: Option<Visit>,
) -> i32 {
    // SAFETY: A non-null review is shared and remains live through the visitor.
    let (Some(review), Some(visit)) = (unsafe { review.cast::<Review>().as_ref() }, visit) else {
        return 1;
    };
    if !review.current(editor) {
        return 1;
    }
    let Some(rows) = review.rows(editor) else {
        return 1;
    };
    with_session_state(review.scope.session, |live, closing| {
        if live.app_owned_revision != Some(review.scope.revision) {
            return None;
        }
        for (number, flags) in rows {
            if closing.load(Ordering::Acquire) || review.closed() {
                return None;
            }
            visit(context, number, flags);
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// Non-null review and editor must be live shared borrows. Non-null choices
/// contains count initialized immutable bytes. Non-null output must point
/// to aligned writable ImportResult storage disjoint from all input borrows.
/// The caller must serialize handle access until the synchronous call ends.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_import_stage(
    editor: &CreatedVault,
    review: *const c_void,
    choices: *const u8,
    count: usize,
    confirmed: i32,
    output: *mut ImportResult,
) -> i32 {
    // SAFETY: A non-null review is shared and remains live for the complete staging call.
    let Some(review) = (unsafe { review.cast::<Review>().as_ref() }) else {
        return 1;
    };
    if confirmed != 1 || choices.is_null() || output.is_null() || !(1..=4096).contains(&count) {
        return 1;
    }
    // SAFETY: The non-null choices span is bounded here and readable for count bytes
    // under the caller contract.
    let input = unsafe { std::slice::from_raw_parts(choices, count) };
    let Some((added, skipped)) = review.stage(editor, input) else {
        return 1;
    };
    // SAFETY: The checked non-null output is aligned writable storage, disjoint
    // from the caller’s immutable inputs, and written only after success.
    unsafe { output.write(ImportResult { added, skipped }) };
    0
}

type NameVisitor = extern "C" fn(*mut c_void, u32, *const u8, usize);

#[no_mangle]
pub extern "C" fn commonsafe_synthetic_workbook_open(
    editor: &CreatedVault,
    session: u64,
    fixture: u32,
) -> *mut c_void {
    let bytes: &'static [u8] = match fixture {
        7 => include_bytes!(
            "../../../fixtures/spreadsheet-import/xlsx-packages/selected-stored.xlsx"
        ),
        8 => include_bytes!(
            "../../../fixtures/spreadsheet-import/xlsx-packages/selected-deflated.xlsx"
        ),
        9 => include_bytes!("../../../fixtures/spreadsheet-import/xlsx-packages/external.xlsx"),
        _ => return std::ptr::null_mut(),
    };
    let source = || {
        let scope = Arc::new(Scope::bind(editor, session, bytes)?);
        let book = Workbook::read(&scope.file.read().ok()?).ok()?;
        if !scope.current(editor) {
            return None;
        }
        Some(Arc::new(WorkbookSource {
            scope,
            book,
            closed: AtomicBool::new(false),
        }))
    };
    source().map_or(std::ptr::null_mut(), |source| {
        Box::into_raw(Box::new(source)).cast()
    })
}

/// # Safety
/// A non-null source is the uniquely owned handle returned by workbook_open.
/// Close consumes it once after all direct handle borrows end. Retained
/// worksheet reviews hold independent Arc owners and observe revocation.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_workbook_close(source: *mut c_void) {
    if !source.is_null() {
        // SAFETY: This consumes the caller’s sole Box owner, not the review’s Arc clone.
        let source = unsafe { Box::from_raw(source.cast::<Arc<WorkbookSource>>()) };
        source.closed.store(true, Ordering::Release);
    }
}

fn sheet_name(bytes: &[u8]) -> Option<&str> {
    if !(1..=124).contains(&bytes.len()) {
        return None;
    }
    std::str::from_utf8(bytes).ok()
}

/// # Safety
/// A non-null source and the editor must remain valid shared borrows until
/// return. A non-null name has len immutable initialized bytes. The callback
/// may read its context and the supplied span only during each call, must not
/// reenter or release either handle, and must discard output on failure.
#[deny(clippy::cast_possible_truncation)]
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_workbook_visit(
    editor: &CreatedVault,
    source: *const c_void,
    index: u32,
    name: *const u8,
    len: usize,
    ctx: *mut c_void,
    visitor: Option<NameVisitor>,
) -> i32 {
    let (Some(source), Some(visit)) = (
        // SAFETY: Non-null source points to the live boxed Arc for this visitor.
        unsafe { source.cast::<Arc<WorkbookSource>>().as_ref() },
        visitor,
    ) else {
        return 1;
    };
    if source.closed.load(Ordering::Acquire) || !source.scope.current(editor) {
        return 1;
    }
    with_session_state(source.scope.session, |live, closing| {
        if live.app_owned_revision != Some(source.scope.revision) {
            return None;
        }
        let send = |index: usize, value: &str| {
            let number = u32::try_from(index).ok()?.checked_add(1)?;
            if !closing.load(Ordering::Acquire) {
                visit(ctx, number, value.as_ptr(), value.len());
            }
            Some(())
        };
        if index == 0 && len == 0 {
            for (position, name) in source.book.names().enumerate() {
                send(position, name)?;
            }
        } else {
            if name.is_null() || len > 124 {
                return None;
            }
            // SAFETY: The checked non-null name is bounded and the caller keeps len
            // initialized bytes live until return.
            let name = sheet_name(unsafe { std::slice::from_raw_parts(name, len) })?;
            for (position, header) in source
                .book
                .headers(index as usize, name)
                .ok()?
                .iter()
                .enumerate()
            {
                send(position, header)?;
            }
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// A non-null source and editor are shared borrows for the call. Non-null name
/// and mapping have len and count initialized immutable bytes respectively,
/// and non-null group points to an initialized UUID array. The caller retains
/// those borrows until return. Status must be an exclusive, aligned, writable
/// reference disjoint from all input borrows. It reports success (0), ordinary
/// refusal (1), or an exceeded worksheet preview budget (2).
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_workbook_review(
    editor: &CreatedVault,
    source: *const c_void,
    index: u32,
    name: *const u8,
    len: usize,
    group: *const [u8; 16],
    mapping: *const u8,
    count: usize,
    status: &mut i32,
) -> *mut c_void {
    *status = 1;
    // SAFETY: A non-null source is a shared borrow of the boxed Arc until return.
    let Some(source) = (unsafe { source.cast::<Arc<WorkbookSource>>().as_ref() }) else {
        return std::ptr::null_mut();
    };
    if group.is_null()
        || index == 0
        || name.is_null()
        || len > 124
        || mapping.is_null()
        || !(1..=32).contains(&count)
    {
        return std::ptr::null_mut();
    }
    // SAFETY: Name is checked non-null and bounded; the caller guarantees len readable bytes.
    let Some(name) = sheet_name(unsafe { std::slice::from_raw_parts(name, len) }) else {
        return std::ptr::null_mut();
    };
    // SAFETY: The checked non-null group points to a readable, initialized UUID array.
    let group = GroupId::from_uuid(Uuid::from_bytes(unsafe { *group }));
    match Review::open_sheet(
        editor,
        source.clone(),
        group,
        index as usize,
        name,
        // SAFETY: The non-null mapping is checked against the supported count and
        // the caller guarantees that many initialized bytes through this call.
        unsafe { std::slice::from_raw_parts(mapping, count) },
    ) {
        Ok(review) => {
            *status = 0;
            Box::into_raw(Box::new(review)).cast()
        }
        Err(error) => {
            if error == XlsxError::Limit {
                *status = 2;
            }
            std::ptr::null_mut()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::FixtureResult;
    use super::*;
    use crate::created_vault::{CreatedLibrary, CreatedStore};
    use std::{fs, path::PathBuf, sync::Arc};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
        }
    }

    #[test]
    fn native_import_requires_exact_scope_and_explicit_literal_and_duplicate_choices(
    ) -> std::io::Result<()> {
        let library =
            Arc::new(CreatedLibrary::new_test().fixture("Create native import fixture library")?);
        let _scratch = Scratch(PathBuf::from(format!(
            "/private/tmp/commonsafe-library-test.{}",
            library
                .test_id()
                .fixture("Read native fixture library ID")?
        )));
        let fixture = |label| -> std::io::Result<_> {
            let mut editor = CreatedVault::new_with(
                || CreatedStore::initialize_in_library(library.clone(), label),
                "Fictional native import ABI test",
            )
            .fixture("Create native import fixture vault")?;
            let group = with_session_result(editor.session(), |vault| Some(vault.db.root().id()))
                .fixture("Read native import fixture group")?;
            editor.save().fixture("Save native import fixture")?;
            Ok((editor, group))
        };
        let (editor, group) = fixture("Import ABI source")?;
        let (other, other_group) = fixture("Import ABI other")?;
        let base = editor
            .workspace
            .load()
            .fixture("Read native fixture base")?;
        let session = editor.session();
        assert!(Review::open(&editor, other.session(), group, 3, 0, &[]).is_none());
        assert!(Review::open(&editor, session, other_group, 3, 0, &[]).is_none());
        assert!(Review::open(&editor, session, group, 0, 0, &[]).is_none());
        let review = Review::open(&editor, session, group, 3, 0, &[])
            .fixture("Open native import fixture review")?;
        assert!(review.stage(&other, &[7, 0, 0, 0]).is_none());
        for choice in [1, 3, 5, 8] {
            assert!(review.stage(&editor, &[choice, 0, 0, 0]).is_none());
        }
        assert!(editor.workspace.read_recovery(&base).is_err());
        let mut result = ImportResult {
            added: 999,
            skipped: 999,
        };
        let choices = [7, 0, 0, 0];
        let raw = (&review as *const Review).cast();
        assert_eq!(
            // SAFETY: The stack review and choices are shared live inputs, and result
            // is separate writable storage through each synchronous call.
            unsafe {
                commonsafe_synthetic_import_stage(
                    &editor,
                    raw,
                    choices.as_ptr(),
                    choices.len(),
                    0,
                    &mut result,
                )
            },
            1
        );
        assert_eq!(result.added, 999);
        assert_eq!(
            // SAFETY: The stack review and choices are shared live inputs, and result
            // is separate writable storage through each synchronous call.
            unsafe {
                commonsafe_synthetic_import_stage(
                    &editor,
                    raw,
                    choices.as_ptr(),
                    choices.len(),
                    1,
                    &mut result,
                )
            },
            0
        );
        assert_eq!((result.added, result.skipped), (1, 3));
        assert!(
            editor
                .workspace
                .load()
                .fixture("Check native fixture source is unchanged")?
                == base
        );
        assert!(editor.workspace.read_recovery(&base).is_ok());
        Ok(())
    }
    #[test]
    fn native_xlsx_bound_catalog_refuses_wrong_sheet_session_and_closed_source(
    ) -> std::io::Result<()> {
        let library = Arc::new(
            CreatedLibrary::new_test().fixture("Create synthetic workbook fixture library")?,
        );
        let _scratch = Scratch(PathBuf::from(format!(
            "/private/tmp/commonsafe-library-test.{}",
            library
                .test_id()
                .fixture("Read synthetic workbook fixture library ID")?
        )));
        let mut editor = CreatedVault::new_with(
            || CreatedStore::initialize_in_library(library.clone(), "Fictional workbook ABI"),
            "Fictional workbook ABI password",
        )
        .fixture("Create synthetic workbook fixture editor")?;
        let group = with_session_result(editor.session(), |vault| Some(vault.db.root().id()))
            .fixture("Read synthetic workbook fixture group")?;
        editor.save().fixture("Save synthetic workbook fixture")?;
        let base = editor
            .workspace
            .load()
            .fixture("Read synthetic workbook fixture head")?;
        assert!(commonsafe_synthetic_workbook_open(&editor, editor.session(), 9).is_null());
        assert!(commonsafe_synthetic_workbook_open(&editor, editor.session() + 1, 7).is_null());
        let source = commonsafe_synthetic_workbook_open(&editor, editor.session(), 7);
        assert!(!source.is_null());
        // SAFETY: workbook_open returned a non-null boxed Arc and it remains owned
        // by this test. The catalog borrow ends before the close below.
        let catalog = unsafe { &*source.cast::<Arc<WorkbookSource>>() };
        let mapping = &[1, 2, 3, 4, 5, 0, 0, 6, 7];
        assert!(Review::open_sheet(
            &editor,
            catalog.clone(),
            group,
            1,
            "Synthetic Other",
            mapping
        )
        .is_err());
        assert!(Review::open_sheet(
            &editor,
            catalog.clone(),
            group,
            3,
            "Synthetic Family",
            mapping
        )
        .is_err());
        let readback = (|| -> std::io::Result<_> {
            let bound = Review::open_sheet(
                &editor,
                catalog.clone(),
                group,
                1,
                "Synthetic Family",
                mapping,
            )
            .fixture("Open synthetic workbook fixture review")?;
            let rows = bound
                .rows(&editor)
                .fixture("Read synthetic workbook fixture rows")?;
            assert!(rows
                .iter()
                .any(|&(row, flags)| row == 7 && flags & (1 | 64 | 128) == (1 | 64 | 128)));
            assert!(bound.stage(&editor, &[5, 0, 0, 0, 0, 0, 7]).is_none());
            Ok(bound)
        })();
        // SAFETY: This consumes the exact live handle from workbook_open, with
        // no further direct borrows. The bound review retains a separate Arc.
        unsafe { commonsafe_synthetic_workbook_close(source) };
        let bound = readback?;
        assert!(!bound.current(&editor));
        assert!(bound.stage(&editor, &[5, 0, 0, 0, 0, 0, 0]).is_none());
        assert!(
            editor
                .workspace
                .load()
                .fixture("Read synthetic workbook fixture head after checks")?
                == base
        );
        assert!(editor.workspace.read_recovery(&base).is_err());
        Ok(())
    }
}
