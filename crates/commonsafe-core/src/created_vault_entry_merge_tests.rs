use super::super::spreadsheet_import::tests::FixtureResult;
use super::*;
use crate::created_model::entry_merge::tests::{choices, seed};
use keepass::db::fields;
use std::{fs, path::PathBuf};

const PASSWORD: &str = "Synthetic merge foundation test only";

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
    }
}

fn workspace(count: usize) -> std::io::Result<(CreatedVault, Scratch, Vec<EntryId>)> {
    let mut editor = CreatedVault::new(PASSWORD).fixture("Create synthetic merge workspace")?;
    let scratch = Scratch(editor.workspace.path().to_owned());
    let ids = with_session_result(editor.session(), |vault| Some(seed(vault, count)))
        .fixture("Create synthetic merge entries")?;
    editor.save().fixture("Save synthetic merge workspace")?;
    Ok((editor, scratch, ids))
}

#[test]
fn merge_candidate_reopens_with_survivor_and_original_entries_recoverable() -> std::io::Result<()> {
    let (editor, _scratch, ids) = workspace(3)?;
    let first_two = ids
        .first_chunk::<2>()
        .fixture("Expected two merge fixture entries")?;
    let [survivor_id, donor_id] = *first_two;
    let base = editor.workspace.load().fixture("Read merge source head")?;
    let source =
        Vault::open(&base.snapshot.bytes, PASSWORD).fixture("Open original merge fixture")?;
    let planned =
        MergeReview::bind(&editor, &ids, survivor_id).fixture("Bind selected merge fixtures")?;
    assert!(planned
        .stage(&editor, choices(first_two), || false)
        .is_some());
    let (record, offset) = editor
        .workspace
        .read_recovery(&base)
        .fixture("Read staged merge recovery")?;
    let saved = record
        .bytes
        .get(offset..)
        .fixture("Locate merged payload")?;
    assert!(Vault::open(saved, "Fictional wrong merge password").is_err());
    let candidate = Vault::open(saved, PASSWORD).fixture("Open merged candidate")?;
    assert!(candidate.write_key().is_none() && candidate.db.config == source.db.config);
    let survivor = candidate
        .db
        .entry(survivor_id)
        .fixture("Find survivor entry")?;
    assert_eq!(survivor.get_username(), Some("fictional username B"));
    assert_eq!(survivor.get_password(), Some("fictional password B"));
    assert_eq!(
        survivor.get_raw_otp_value(),
        source
            .db
            .entry(donor_id)
            .fixture("Find original selected donor")?
            .get_raw_otp_value()
    );
    assert!(survivor
        .fields
        .get("Reference")
        .fixture("Find protected survivor field")?
        .is_protected());
    assert!(survivor
        .fields
        .get(fields::NOTES)
        .fixture("Find protected survivor field")?
        .is_protected());
    assert_eq!(survivor.get(fields::NOTES), choices(first_two).notes);
    assert_eq!(survivor.get("Other field"), Some("plain metadata"));
    assert!(survivor.tags.contains(&"Favorite".to_owned()));
    assert_eq!(survivor.tags.len(), 4);
    for (name, bytes, protected) in [
        ("receipt.txt", &[5, 0, 1][..], true),
        ("receipt.txt (2)", &[4, 4][..], false),
        ("receipt.txt (3)", &[5, 0, 2][..], false),
    ] {
        let data = &survivor
            .attachment_by_name(name)
            .fixture("Find retained attachment")?
            .data;
        assert!(data.get().as_slice() == bytes && data.is_protected() == protected);
    }
    assert_eq!(
        survivor
            .historical(0)
            .fixture("Find survivor history")?
            .get_password(),
        Some("fictional password A")
    );
    for id in ids.iter().skip(1) {
        let old = source.db.entry(*id).fixture("Find original donor")?;
        let recycled = candidate.db.entry(*id).fixture("Find recycled donor")?;
        assert!(!crate::group_is_live(&candidate.db, recycled.parent_id()));
        assert_eq!(recycled.previous_parent_id(), Some(old.parent_id()));
        assert!(old.fields == recycled.fields);
    }
    assert!(candidate.db.validate_kdbx4_attachment_graph().is_some());
    assert!(
        editor
            .workspace
            .load()
            .fixture("Verify original merge head")?
            == base
    );
    assert!(
        fs::read(
            editor
                .workspace
                .path()
                .join(base.name.to_str().fixture("Read source generation name")?)
        )
        .fixture("Read source generation bytes")?
            == base.snapshot.bytes
    );

    if let Some(python) = std::env::var_os("COMMONSAFE_MERGE_FIXTURE_PYTHON") {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/compatibility-rich/check_entry_merge.py");
        let mut child = Command::new(python)
            .arg(script)
            .stdin(Stdio::piped())
            .spawn()
            .fixture("Start independent merge reader")?;
        let mut input = child.stdin.take().fixture("Open merge reader stdin")?;
        for bytes in [base.snapshot.bytes.as_slice(), saved] {
            input
                .write_all(
                    &u32::try_from(bytes.len())
                        .fixture("Measure merge frame length")?
                        .to_le_bytes(),
                )
                .fixture("Send merge frame length")?;
            input.write_all(bytes).fixture("Send merge frame bytes")?;
        }
        drop(input);
        assert!(child.wait().fixture("Wait for merge reader")?.success());
    }
    Ok(())
}

#[test]
fn merge_candidate_refuses_stale_locked_cross_workspace_and_cancelled_reviews(
) -> std::io::Result<()> {
    let (mut editor, _scratch, ids) = workspace(2)?;
    let (other, _other, _) = workspace(2)?;
    let first_two = ids
        .first_chunk::<2>()
        .fixture("Expected two merge fixture entries")?;
    let [survivor, _] = *first_two;
    let base = editor.workspace.load().fixture("Read merge fixture head")?;
    let review =
        MergeReview::bind(&editor, &ids, survivor).fixture("Bind original merge review")?;
    assert!(review.stage(&other, choices(first_two), || false).is_none());
    assert!(review.stage(&editor, choices(first_two), || true).is_none());
    assert!(review
        .stage(&editor, Choices::default(), || false)
        .is_none());
    assert_eq!(editor.add("Uncommitted fixture change"), 0);
    assert!(review
        .stage(&editor, choices(first_two), || false)
        .is_none());
    assert!(editor.workspace.read_recovery(&base).is_err());
    editor.lock();
    assert!(review
        .stage(&editor, choices(first_two), || false)
        .is_none());
    assert_ne!(editor.reopen_read_only(PASSWORD), 0);
    assert!(MergeReview::bind(&editor, &ids, survivor).is_none());
    editor.lock();
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    assert!(review
        .stage(&editor, choices(first_two), || false)
        .is_none());
    let stale =
        MergeReview::bind(&editor, &ids, survivor).fixture("Bind review before competing save")?;
    let mut competitor = CreatedVault::open_owned(editor.workspace.id(), PASSWORD)
        .fixture("Open competing fixture editor")?;
    assert_eq!(competitor.add("Competing committed entry"), 0);
    competitor.save().fixture("Save competing fixture edit")?;
    assert!(stale.stage(&editor, choices(first_two), || false).is_none());
    assert!(
        fs::read(
            editor.workspace.path().join(
                base.name
                    .to_str()
                    .fixture("Read original fixture generation name")?
            )
        )
        .fixture("Read original fixture bytes")?
            == base.snapshot.bytes
    );
    assert!(competitor
        .workspace
        .read_recovery(
            competitor
                .latest
                .as_ref()
                .fixture("Resolve competing fixture generation")?
        )
        .is_err());
    Ok(())
}

#[test]
fn merge_candidate_seals_two_and_eight_explicit_entries() -> std::io::Result<()> {
    for count in [2, 8] {
        let (editor, _scratch, ids) = workspace(count)?;
        let first_two = ids
            .first_chunk::<2>()
            .fixture("Expected two merge fixture entries")?;
        let [survivor, _] = *first_two;
        let base = editor.workspace.load().fixture("Read fixture head")?;
        let review = MergeReview::bind(&editor, &ids, survivor).fixture("Bind fixture review")?;
        assert!(review
            .stage(&editor, choices(first_two), || false)
            .is_some());
        let (record, offset) = editor
            .workspace
            .read_recovery(&base)
            .fixture("Read staged recovery")?;
        let reopened = Vault::open(
            record
                .bytes
                .get(offset..)
                .fixture("Locate merged fixture payload")?,
            PASSWORD,
        )
        .fixture("Open staged fixture")?;
        let live: Vec<_> = reopened.entries().map(|(id, _)| id).collect();
        assert_eq!(live, [survivor]);
        assert_eq!(reopened.db.iter_all_entries().count(), count);
        assert!(
            editor
                .workspace
                .load()
                .fixture("Verify source fixture head")?
                == base
        );
    }
    Ok(())
}

#[test]
fn merge_abi_requires_a_clean_named_fixture_and_explicit_exact_choices() -> std::io::Result<()> {
    let library = std::sync::Arc::new(
        CreatedLibrary::new_test().fixture("Create merge ABI fixture library")?,
    );
    let _scratch = Scratch(PathBuf::from(format!(
        "/private/tmp/commonsafe-library-test.{}",
        library
            .test_id()
            .fixture("Read merge ABI fixture library ID")?
    )));
    let mut editor = CreatedVault::new_with(
        || CreatedStore::initialize_in_library(library.clone(), "Merge ABI fixture"),
        PASSWORD,
    )
    .fixture("Create merge ABI fixture editor")?;
    let ids = with_session_result(editor.session(), |vault| Some(seed(vault, 3)))
        .fixture("Create merge ABI fixture entries")?;
    editor.save().fixture("Save merge ABI fixture editor")?;
    let wire: Vec<_> = ids.iter().map(|id| *id.uuid().as_bytes()).collect();
    let first_wire = *wire.first().fixture("Read first synthetic merge entry")?;
    let second_wire = *wire.get(1).fixture("Read second synthetic merge entry")?;
    let session = editor.session();
    // SAFETY: selection and survivor borrow live initialized UUID arrays and the editor is a live
    // shared reference throughout this synchronous fixture call.
    let begin = |editor: &CreatedVault, session, selection: &[[u8; 16]]| unsafe {
        commonsafe_synthetic_merge_begin(
            editor,
            session,
            selection.as_ptr(),
            selection.len(),
            &first_wire,
        )
    };
    let (outside, _outside_scratch, _) = workspace(3)?;
    assert!(begin(&outside, outside.session(), &wire).is_null());
    assert!(begin(&editor, session + 1, &wire).is_null());
    assert!(begin(&editor, session, &[first_wire, first_wire]).is_null());

    let mut foreign = CreatedVault::new_with(
        || CreatedStore::initialize_in_library(library.clone(), "Other merge ABI fixture"),
        PASSWORD,
    )
    .fixture("Create second merge ABI fixture editor")?;
    let foreign_id =
        with_session_result(foreign.session(), |vault| seed(vault, 1).into_iter().next())
            .fixture("Create second merge ABI fixture entry")?;
    foreign
        .save()
        .fixture("Save second merge ABI fixture editor")?;
    assert!(begin(
        &editor,
        session,
        &[first_wire, *foreign_id.uuid().as_bytes()]
    )
    .is_null());
    let review = begin(&editor, session, &wire);
    assert!(!review.is_null());
    use super::compare::{
        commonsafe_synthetic_merge_compare_reveal, commonsafe_synthetic_merge_compare_visit,
    };
    use std::ffi::c_void;
    extern "C" fn check_masking(
        context: *mut c_void,
        kind: u32,
        key: *const u8,
        key_len: usize,
        _: *const u8,
        flags: u32,
        _: u32,
        _: usize,
        _: *const u8,
        shown: usize,
    ) {
        // SAFETY: The merge comparison visitor receives a valid key pointer and length during this
        // invocation; name is not retained.
        let name = unsafe { std::slice::from_raw_parts(key, key_len) };
        if kind == 0 && name == b"Password" && flags & 1 != 0 {
            // SAFETY: The only invocation passes a unique mutable (usize, bool) on the test stack;
            // this callback is synchronous and sequential.
            let seen = unsafe { &mut *context.cast::<(usize, bool)>() };
            seen.0 += 1;
            seen.1 &= shown == 0 && flags & 6 == 6;
        }
    }
    let mut seen = (0usize, true);
    assert_eq!(
        // SAFETY: review is the live token returned above; seen is a live exclusive stack tuple,
        // and this visitor does not reenter or retain borrowed pointers.
        unsafe {
            commonsafe_synthetic_merge_compare_visit(
                &editor,
                review,
                (&mut seen as *mut (usize, bool)).cast(),
                Some(check_masking),
            )
        },
        0
    );
    assert_eq!(seen, (2, true));
    extern "C" fn record(context: *mut c_void, bytes: *const u8, length: usize) {
        // SAFETY: Each call passes an exclusive live bool reference as context; this callback only
        // uses it synchronously.
        let ok = unsafe { &mut *context.cast::<bool>() };
        // SAFETY: The reveal visitor receives a readable span valid for the call, which is compared
        // in place and not retained.
        *ok = unsafe { std::slice::from_raw_parts(bytes, length) } == b"fictional password A";
    }
    // SAFETY: The editor and review remain live and shared, id and key are borrowed slices of valid
    // length, and matched is an exclusive live bool context.
    let reveal = |editor: &CreatedVault, id: &[u8; 16], kind, key: &[u8], matched: &mut bool| unsafe {
        commonsafe_synthetic_merge_compare_reveal(
            editor,
            review,
            id,
            kind,
            key.as_ptr(),
            key.len(),
            (matched as *mut bool).cast(),
            Some(record),
        )
    };
    let mut matched = false;
    assert_eq!(
        reveal(&editor, &first_wire, 0, b"Password", &mut matched),
        0
    );
    assert!(matched);
    matched = false;
    assert_eq!(reveal(&editor, &second_wire, 0, b"otp", &mut matched), 1);
    assert_eq!(
        reveal(&editor, &first_wire, 1, b"receipt.txt", &mut matched),
        1
    );
    assert_eq!(
        reveal(
            &editor,
            foreign_id.uuid().as_bytes(),
            0,
            b"Password",
            &mut matched
        ),
        1
    );
    assert_eq!(
        reveal(&foreign, &first_wire, 0, b"Password", &mut matched),
        1
    );
    assert!(!matched);
    let notes = b"Reviewed synthetic notes";
    // SAFETY: The editor and review token are live and shared; picks and notes are initialized live
    // slices borrowed only for the synchronous stage.
    let stage = |editor: &CreatedVault, picks: &[MergeChoice], confirmed| unsafe {
        commonsafe_synthetic_merge_stage(
            editor,
            review,
            picks.as_ptr(),
            picks.len(),
            notes.as_ptr(),
            notes.len(),
            confirmed,
        )
    };
    // This fixture has credential and protected custom value conflicts.
    let mut picks = Vec::<MergeChoice>::new();
    extern "C" fn capture(
        ctx: *mut std::ffi::c_void,
        row: u32,
        kind: u32,
        _: *const u8,
        _: usize,
        id: *const u8,
    ) {
        if kind != 2 && !id.is_null() {
            // SAFETY: The caller passes its unique live Vec<MergeChoice> as context; no concurrent
            // access or retention occurs.
            let choices = unsafe { &mut *ctx.cast::<Vec<MergeChoice>>() };
            if choices.last().is_none_or(|choice| choice.row != row) {
                choices.push(MergeChoice {
                    row,
                    // SAFETY: A non-null id supplied by merge_visit points to a 16-byte UUID for
                    // the duration of this invocation; the array is copied.
                    id: unsafe { *id.cast::<[u8; 16]>() },
                });
            }
        }
    }
    assert_eq!(
        // SAFETY: review is a live token, picks is exclusive live Vec storage, and capture is
        // synchronous with valid context and no reentry.
        unsafe {
            commonsafe_synthetic_merge_visit(
                &editor,
                review,
                (&mut picks as *mut Vec<MergeChoice>).cast(),
                Some(capture),
            )
        },
        0
    );
    assert_eq!(picks.len(), 2);
    let outcome = (|| -> std::io::Result<()> {
        let base = editor
            .workspace
            .load()
            .fixture("Read merge ABI fixture head")?;
        assert_eq!(stage(&editor, &picks, 0), 1);
        assert_eq!(stage(&foreign, &picks, 1), 1);
        assert_eq!(
            stage(
                &editor,
                picks
                    .get(..1)
                    .fixture("Read partial synthetic merge selection")?,
                1
            ),
            1
        );
        assert_eq!(
            stage(
                &editor,
                &[MergeChoice {
                    row: 0,
                    id: *foreign_id.uuid().as_bytes()
                }],
                1
            ),
            1
        );
        assert!(editor.workspace.read_recovery(&base).is_err());
        assert_eq!(stage(&editor, &picks, 1), 0);
        let (first, _) = editor
            .workspace
            .read_recovery(&base)
            .fixture("Read first merge ABI fixture recovery")?;
        assert_eq!(stage(&editor, &picks, 1), 1);
        assert_eq!(
            editor
                .workspace
                .read_recovery(&base)
                .fixture("Read repeated merge ABI fixture recovery")?
                .0
                .bytes,
            first.bytes
        );
        assert_eq!(editor.add("Fictional unsaved comparison edit"), 0);
        assert_eq!(
            reveal(&editor, &first_wire, 0, b"Password", &mut matched),
            1
        );
        assert!(!matched);
        editor.lock();
        assert_eq!(
            // SAFETY: The editor remains a live reference after lock and the still-live review token
            // has not yet been closed.
            unsafe { commonsafe_synthetic_merge_current(&editor, review) },
            0
        );
        assert_eq!(stage(&editor, &picks, 1), 1);
        Ok(())
    })();
    // SAFETY: The test owns the single MergeReview token returned by begin. All previous calls have
    // returned and no further use follows this close.
    unsafe { commonsafe_synthetic_merge_close(review) };
    outcome
}
