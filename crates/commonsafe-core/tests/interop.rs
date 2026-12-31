use commonsafe_core::{
    commonsafe_can_edit, commonsafe_details, commonsafe_edit_entry, commonsafe_generate_password,
    commonsafe_lock, commonsafe_open, commonsafe_reveal, commonsafe_save, commonsafe_visit_entries,
    EntryField, Error, Vault, DUPLICATES_FIXTURE, FIXTURE,
};
use keepass::{db::fields, Database, DatabaseKey};
use std::{ffi::c_void, ptr, slice, str};
const MASTER: &str = "commonsafe-test";
fn read(bytes: &[u8]) -> std::io::Result<Database> {
    Database::parse(bytes, DatabaseKey::new().with_password(MASTER))
        .map_err(|error| std::io::Error::other(format!("read fictional fixture: {error:?}")))
}

#[test]
fn one_edit_preserves_database() -> std::io::Result<()> {
    let mut expected = read(FIXTURE)?;
    let mut vault = Vault::open(FIXTURE, MASTER)
        .map_err(|error| std::io::Error::other(format!("open fixture: {error:?}")))?;
    let (id, title) = vault
        .entries()
        .next()
        .ok_or_else(|| std::io::Error::other("fictional fixture has no entries"))?;
    assert_eq!(title, "Interop");
    expected
        .entry_mut(id)
        .ok_or_else(|| std::io::Error::other("expected fixture entry is absent"))?
        .set_protected(fields::PASSWORD, "synthetic-after");
    vault
        .change_password(id, "synthetic-after")
        .map_err(|error| std::io::Error::other(format!("edit fixture: {error:?}")))?;
    let output = vault
        .serialize(MASTER)
        .map_err(|error| std::io::Error::other(format!("serialize fixture: {error:?}")))?;
    assert!(read(&output)? == expected, "database contents changed");
    let mut reopened = Vault::open(&output, MASTER)
        .map_err(|error| std::io::Error::other(format!("reopen fixture: {error:?}")))?;
    assert_eq!(reopened.change_password(id, "again"), Err(Error::ReadOnly));
    assert_eq!(reopened.serialize(MASTER), Err(Error::ReadOnly));
    Ok(())
}

#[test]
fn abi_rejects_wrong_keys_and_damage() -> std::io::Result<()> {
    let open = |bytes: &[u8], key: &str| {
        let mut handle = 99;
        // SAFETY: Both safe input slices remain live for their exact lengths, and handle is
        // separate aligned exclusive stack output.
        let status = unsafe {
            commonsafe_open(
                bytes.as_ptr(),
                bytes.len(),
                key.as_ptr(),
                key.len(),
                &mut handle,
            )
        };
        (status, handle)
    };
    let last = FIXTURE
        .len()
        .checked_sub(1)
        .ok_or_else(|| std::io::Error::other("Synthetic interop fixture is empty"))?;
    for len in [0, 11, 12, FIXTURE.len() / 2, last] {
        let prefix = FIXTURE
            .get(..len)
            .ok_or_else(|| std::io::Error::other("Synthetic interop fixture is too short"))?;
        assert_eq!(open(prefix, MASTER), (1, 0), "length {len}");
    }
    let mut damaged = FIXTURE.to_vec();
    let midpoint = damaged.len() / 2;
    let byte = damaged
        .get_mut(midpoint)
        .ok_or_else(|| std::io::Error::other("Synthetic interop fixture midpoint unavailable"))?;
    *byte ^= 1;
    assert_eq!(open(&damaged, MASTER), (1, 0));
    assert_eq!(open(FIXTURE, "wrong"), (1, 0));
    let (status, first) = open(FIXTURE, MASTER);
    assert_eq!(status, 0);
    assert_ne!(first, 0);
    commonsafe_lock(first);
    let (status, second) = open(FIXTURE, MASTER);
    assert_eq!(status, 0);
    assert_ne!(first, second);
    commonsafe_lock(second);
    Ok(())
}

#[test]
fn abi_rejects_invalid_open_arguments() {
    let key = MASTER.as_bytes();
    let open = |database, database_len, password, password_len| {
        let mut session = 99;
        // SAFETY: Every call either supplies initialized readable fixture buffers or an
        // intentionally rejected length/null combination; the ABI validates before dereference.
        // Session is separate aligned writable storage.
        let status = unsafe {
            commonsafe_open(database, database_len, password, password_len, &mut session)
        };
        assert_eq!((status, session), (1, 0));
    };

    open(ptr::null(), FIXTURE.len(), key.as_ptr(), key.len());
    open(FIXTURE.as_ptr(), usize::MAX, key.as_ptr(), key.len());
    open(FIXTURE.as_ptr(), FIXTURE.len(), ptr::null(), key.len());
    open(FIXTURE.as_ptr(), FIXTURE.len(), key.as_ptr(), usize::MAX);
    open(FIXTURE.as_ptr(), FIXTURE.len(), [0xff].as_ptr(), 1);

    let mut output = [99_u64; 2];
    let misaligned = output.as_mut_ptr().cast::<u8>().wrapping_add(1).cast();
    for session in [ptr::null_mut(), misaligned] {
        // SAFETY: Fixture/key spans are initialized. The deliberate null or misaligned output is
        // rejected before any write; this test never dereferences it.
        let status = unsafe {
            commonsafe_open(
                FIXTURE.as_ptr(),
                FIXTURE.len(),
                key.as_ptr(),
                key.len(),
                session,
            )
        };
        assert_eq!(status, 1);
        assert_eq!(output, [99; 2]);
    }
}

type Rows = Vec<(String, String)>;

extern "C" fn collect_row(
    context: *mut std::ffi::c_void,
    path: *const u8,
    path_len: usize,
    title: *const u8,
    title_len: usize,
) {
    // SAFETY: Each test helper supplies its live exclusive Rows stack context and the synchronous
    // callback retains no reference.
    let rows = unsafe { &mut *context.cast::<Rows>() };
    // SAFETY: The visitor supplies exactly path_len initialized bytes for this callback,
    // including a valid pointer for an empty path.
    let path = unsafe { std::slice::from_raw_parts(path, path_len) };
    // SAFETY: The visitor supplies exactly title_len initialized bytes, borrowed only during the
    // callback; the test copies them.
    let title = unsafe { std::slice::from_raw_parts(title, title_len) };
    rows.push((
        String::from_utf8_lossy(path).into_owned(),
        String::from_utf8_lossy(title).into_owned(),
    ));
}

fn open_for_visit(bytes: &[u8]) -> u64 {
    let mut session = 0;
    assert_eq!(
        // SAFETY: The input ciphertext slice and static test master are initialized for their
        // lengths and handle is a separate aligned exclusive output.
        unsafe {
            commonsafe_open(
                bytes.as_ptr(),
                bytes.len(),
                MASTER.as_ptr(),
                MASTER.len(),
                &mut session,
            )
        },
        0
    );
    session
}

fn visit(session: u64, query: &[u8]) -> (i32, Rows) {
    let mut rows = Rows::new();
    // SAFETY: The query is a readable live string or null with zero length, and rows is a live
    // exclusive context for the synchronous callback.
    let status = unsafe {
        commonsafe_core::commonsafe_visit(
            session,
            if query.is_empty() {
                std::ptr::null()
            } else {
                query.as_ptr()
            },
            query.len(),
            (&mut rows as *mut Rows).cast(),
            Some(collect_row),
        )
    };
    (status, rows)
}

type EntryRows = Vec<([u8; 16], String, String)>;

struct EntryCapture {
    rows: EntryRows,
    valid_utf8: bool,
}

extern "C" fn collect_entry(
    context: *mut c_void,
    id16: *const u8,
    path: *const u8,
    path_len: usize,
    title: *const u8,
    title_len: usize,
) {
    // SAFETY: The caller supplies an exclusive live EntryCapture context for this synchronous visitor.
    let capture = unsafe { &mut *context.cast::<EntryCapture>() };
    // SAFETY: The fixture visitor supplies the initialized 16-byte UUID for this call.
    let id = unsafe { id16.cast::<[u8; 16]>().read() };
    // SAFETY: The borrowed path span is initialized and remains live until the visitor returns.
    let path = unsafe { slice::from_raw_parts(path, path_len) };
    // SAFETY: The borrowed title span is initialized and remains live until the visitor returns.
    let title = unsafe { slice::from_raw_parts(title, title_len) };
    let (Ok(path), Ok(title)) = (str::from_utf8(path), str::from_utf8(title)) else {
        capture.valid_utf8 = false;
        return;
    };
    capture.rows.push((id, path.into(), title.into()));
}

fn visit_entries(session: u64, query: &[u8]) -> (i32, EntryRows) {
    let mut capture = EntryCapture {
        rows: EntryRows::new(),
        valid_utf8: true,
    };
    // SAFETY: The query spans a live immutable string, or is null at zero length; capture is a
    // separate exclusive live callback context.
    let status = unsafe {
        commonsafe_visit_entries(
            session,
            if query.is_empty() {
                ptr::null()
            } else {
                query.as_ptr()
            },
            query.len(),
            (&mut capture as *mut EntryCapture).cast(),
            Some(collect_entry),
        )
    };
    assert!(
        capture.valid_utf8,
        "Synthetic entry visitor returned invalid UTF-8"
    );
    (status, capture.rows)
}

fn details(session: u64, id: &[u8; 16]) -> (i32, Rows) {
    let mut rows = Rows::new();
    // SAFETY: The ID is a live 16-byte array and rows is a separate exclusive live context;
    // collect_row only copies synchronous metadata.
    let status = unsafe {
        commonsafe_details(
            session,
            id.as_ptr(),
            (&mut rows as *mut Rows).cast(),
            Some(collect_row),
        )
    };
    (status, rows)
}

struct PasswordCapture {
    results: Vec<String>,
    valid_utf8: bool,
}

extern "C" fn collect_password(context: *mut c_void, password: *const u8, len: usize) {
    // SAFETY: The caller passes an exclusive live PasswordCapture context.
    let capture = unsafe { &mut *context.cast::<PasswordCapture>() };
    // SAFETY: The callback borrows exactly len initialized bytes and copies the synthetic value.
    let bytes = unsafe { slice::from_raw_parts(password, len) };
    if let Ok(value) = str::from_utf8(bytes) {
        capture.results.push(value.into());
    } else {
        capture.valid_utf8 = false;
    }
}

fn reveal(session: u64, id: &[u8; 16]) -> (i32, Vec<String>) {
    let mut capture = PasswordCapture {
        results: Vec::new(),
        valid_utf8: true,
    };
    // SAFETY: The UUID and exclusive capture context stay live through reveal; the visitor copies
    // the borrowed data synchronously.
    let status = unsafe {
        commonsafe_reveal(
            session,
            id.as_ptr(),
            (&mut capture as *mut PasswordCapture).cast(),
            Some(collect_password),
        )
    };
    assert!(
        capture.valid_utf8,
        "Synthetic reveal visitor returned invalid UTF-8"
    );
    (status, capture.results)
}

#[test]
fn abi_visits_group_paths_and_matches_only_current_titles() -> std::io::Result<()> {
    let mut db = Database::new();
    let mut root = db.root_mut();
    root.name = "Vault".into();
    root.add_entry()
        .set_unprotected(fields::TITLE, "Root entry");
    let mut outer = root.add_group();
    outer.name = "Private".into();
    let mut inner = outer.add_group();
    inner.name = "Café".into();
    let mut entry = inner.add_entry();
    entry.set_unprotected(fields::TITLE, "history-only");
    let prior = (*entry).clone();
    entry
        .history
        .get_or_insert_with(Default::default)
        .add_entry(prior);
    entry.set_unprotected(fields::TITLE, "Équipe account");
    entry.set_unprotected(fields::USERNAME, "username-only");
    entry.set_protected(fields::PASSWORD, "password-only");
    entry.set_unprotected(fields::URL, "https://url-only.example");
    entry.set_unprotected(fields::NOTES, "notes-only");
    entry.set_protected("custom-key-only", "custom-value-only");
    entry.add_attachment("attachment-only", keepass::db::Value::unprotected(vec![42]));
    let mut bytes = Vec::new();
    db.save(&mut bytes, DatabaseKey::new().with_password(MASTER))
        .map_err(|error| std::io::Error::other(format!("save fictional hierarchy: {error:?}")))?;

    let session = open_for_visit(&bytes);
    let nested = ("Vault / Private / Café".into(), "Équipe account".into());
    assert_eq!(
        visit(session, "éQUIPE".as_bytes()),
        (0, vec![nested.clone()])
    );
    let (status, mut all) = visit(session, b"");
    all.sort();
    assert_eq!(status, 0);
    assert_eq!(all, vec![("Vault".into(), "Root entry".into()), nested]);
    for excluded in [
        "private",
        "username-only",
        "password-only",
        "url-only",
        "notes-only",
        "custom-key-only",
        "custom-value-only",
        "attachment-only",
        "history-only",
    ] {
        assert_eq!(
            visit(session, excluded.as_bytes()),
            (0, vec![]),
            "{excluded}"
        );
        assert_eq!(
            visit_entries(session, excluded.as_bytes()),
            (0, vec![]),
            "{excluded}"
        );
    }
    assert_eq!(visit(session, &[0xff]), (1, vec![]));
    assert_eq!(visit_entries(session, &[0xff]), (1, vec![]));
    commonsafe_lock(session);
    Ok(())
}

#[test]
fn duplicate_titles_resolve_current_fields_by_stored_uuid() -> std::io::Result<()> {
    let session = open_for_visit(DUPLICATES_FIXTURE);
    let (status, rows) = visit_entries(session, b"sHaReD");
    assert_eq!(status, 0);
    assert_eq!(rows.len(), 2);
    let [first, second] = rows.as_slice() else {
        return Err(std::io::Error::other("expected exactly two fixture rows"));
    };
    assert_ne!(first.0, second.0);

    let db = read(DUPLICATES_FIXTURE)?;
    for (username, url, password) in [
        ("first-user", "https://first.example", "synthetic-first"),
        ("second-user", "https://second.example", "synthetic-second"),
    ] {
        let stored = db
            .iter_all_entries()
            .find(|e| e.get_username() == Some(username))
            .ok_or_else(|| std::io::Error::other("fixture entry not found"))?;
        let (id, path, title) = rows
            .iter()
            .find(|row| row.0 == *stored.id().uuid().as_bytes())
            .ok_or_else(|| std::io::Error::other("fixture row not found"))?;
        assert_eq!(path, "Synthetic / Duplicates");
        assert_eq!(title, "Shared login");
        assert_eq!(
            details(session, id),
            (0, vec![(username.into(), url.into())])
        );
        assert_eq!(reveal(session, id), (0, vec![password.into()]));
    }
    assert_eq!(details(session, &[0; 16]), (1, vec![]));
    assert_eq!(reveal(session, &[0; 16]), (1, vec![]));
    commonsafe_lock(session);
    let reopened = open_for_visit(DUPLICATES_FIXTURE);
    assert_ne!(session, reopened);
    assert_eq!(visit_entries(session, b""), (1, vec![]));
    assert_eq!(details(session, &first.0), (1, vec![]));
    assert_eq!(reveal(session, &first.0), (1, vec![]));
    commonsafe_lock(reopened);
    Ok(())
}

#[test]
fn interop_lookups_exclude_history_and_handle_absent_fields() -> std::io::Result<()> {
    let session = open_for_visit(FIXTURE);
    let (status, rows) = visit_entries(session, b"");
    assert_eq!(status, 0);
    assert_eq!(rows.len(), 1);
    let id = &rows
        .first()
        .ok_or_else(|| std::io::Error::other("fixture row is missing"))?
        .0;
    assert_eq!(
        details(session, id),
        (0, vec![(String::new(), String::new())])
    );
    assert_eq!(reveal(session, id), (0, vec!["synthetic-before".into()]));
    commonsafe_lock(session);
    Ok(())
}

#[test]
fn abi_never_visits_stale_handles() {
    let first = open_for_visit(FIXTURE);
    commonsafe_lock(first);
    assert_eq!(visit(first, b""), (1, vec![]));

    let second = open_for_visit(FIXTURE);
    assert_ne!(first, second);
    assert_eq!(visit(first, b"interop"), (1, vec![]));
    assert_eq!(visit(second, b"INTEROP").1.len(), 1);
    commonsafe_lock(second);
}

struct PausedReveal {
    entered: std::sync::mpsc::Sender<()>,
    resume: std::sync::mpsc::Receiver<()>,
    channel_failed: std::cell::Cell<bool>,
}

extern "C" fn pause_reveal(context: *mut c_void, _: *const u8, _: usize) {
    // SAFETY: The worker creates a live PausedReveal context whose lifetime encloses the
    // synchronous callback; only its channels and thread-local failure flag are accessed.
    let paused = unsafe { &*context.cast::<PausedReveal>() };
    if paused.entered.send(()).is_err() || paused.resume.recv().is_err() {
        paused.channel_failed.set(true);
    }
}

#[test]
fn abi_lock_of_another_session_does_not_wait_for_reveal() -> std::io::Result<()> {
    use std::{sync::mpsc, thread, time::Duration};

    let first = open_for_visit(FIXTURE);
    let second = open_for_visit(FIXTURE);
    let outcome = (|| -> std::io::Result<()> {
        let id = visit_entries(first, b"")
            .1
            .first()
            .map(|entry| entry.0)
            .ok_or_else(|| std::io::Error::other("Find synthetic reveal fixture entry"))?;
        let (entered, ready) = mpsc::channel();
        let (resume, paused) = mpsc::channel();
        thread::scope(|scope| -> std::io::Result<()> {
            let resume = resume;
            let active_reveal = scope.spawn(move || {
                let mut context = PausedReveal {
                    entered,
                    resume: paused,
                    channel_failed: std::cell::Cell::new(false),
                };
                // SAFETY: The worker owns the initialized UUID and live stack context through the
                // synchronous reveal; a separate test coordinator only uses the channels.
                let status = unsafe {
                    commonsafe_reveal(
                        first,
                        id.as_ptr(),
                        (&mut context as *mut PausedReveal).cast(),
                        Some(pause_reveal),
                    )
                };
                if context.channel_failed.get() {
                    return Err(std::io::Error::other(
                        "Synthetic reveal callback channel failed",
                    ));
                }
                Ok(status)
            });
            let timeout = Duration::from_secs(3);
            ready.recv_timeout(timeout).map_err(std::io::Error::other)?;

            let (locked, finished) = mpsc::channel();
            let lock = scope.spawn(move || {
                commonsafe_lock(second);
                locked.send(())
            });
            let lock_finished = finished.recv_timeout(timeout);
            resume.send(()).map_err(std::io::Error::other)?;
            let reveal_status = match active_reveal.join() {
                Ok(status) => status?,
                Err(_) => return Err(std::io::Error::other("Synthetic reveal worker panicked")),
            };
            assert_eq!(reveal_status, 0);
            match lock.join() {
                Ok(result) => result.map_err(std::io::Error::other)?,
                Err(_) => return Err(std::io::Error::other("Synthetic lock worker panicked")),
            }
            commonsafe_lock(first);

            assert!(
                lock_finished.is_ok(),
                "another session's reveal delayed lock"
            );
            assert_eq!(reveal(second, &id), (1, vec![]));
            Ok(())
        })
    })();
    if outcome.is_err() {
        commonsafe_lock(first);
        commonsafe_lock(second);
    }
    outcome
}

fn edit(session: u64, id: &[u8; 16], field: EntryField, value: &[u8]) -> i32 {
    // SAFETY: Both the ID array and value slice are live immutable initialized spans until the
    // synchronous edit returns.
    unsafe {
        commonsafe_edit_entry(
            session,
            id.as_ptr(),
            field as u32,
            value.as_ptr(),
            value.len(),
        )
    }
}

extern "C" fn collect_bytes(context: *mut c_void, bytes: *const u8, len: usize) {
    // SAFETY: save supplies a live exclusive Vec<Vec<u8>> context to this synchronous callback
    // and retains ownership.
    let results = unsafe { &mut *context.cast::<Vec<Vec<u8>>>() };
    // SAFETY: The callback supplies exactly len initialized bytes for the call; the test copies
    // them into its exclusive context.
    results.push(unsafe { slice::from_raw_parts(bytes, len) }.to_vec());
}

fn save(session: u64) -> (i32, Vec<Vec<u8>>) {
    let mut results = Vec::new();
    let status = commonsafe_save(
        session,
        ptr::from_mut(&mut results).cast(),
        Some(collect_bytes),
    );
    (status, results)
}

fn generate(session: u64, length: usize) -> (i32, Vec<Vec<u8>>) {
    let mut results = Vec::new();
    let status = commonsafe_generate_password(
        session,
        length,
        ptr::from_mut(&mut results).cast(),
        Some(collect_bytes),
    );
    (status, results)
}

#[test]
fn abi_edits_only_selected_uuid_and_saves_an_encrypted_snapshot() -> std::io::Result<()> {
    let session = open_for_visit(DUPLICATES_FIXTURE);
    let original_db = read(DUPLICATES_FIXTURE)?;
    let original = original_db
        .iter_all_entries()
        .find(|entry| entry.get_username() == Some("second-user"))
        .ok_or_else(|| std::io::Error::other("selected fictional fixture entry missing"))?;
    let id = original.id();
    let uuid = id.uuid();
    assert_eq!(commonsafe_can_edit(session), 1);
    let edits = [
        (EntryField::Title, "Café & <login>"),
        (EntryField::Username, " édité\t "),
        (EntryField::Url, ""),
        (EntryField::Password, " synthetic\npassword "),
    ];
    for (field, value) in edits {
        assert_eq!(edit(session, uuid.as_bytes(), field, value.as_bytes()), 0);
    }
    assert_eq!(
        details(session, uuid.as_bytes()),
        (0, vec![(" édité\t ".into(), "".into())])
    );
    assert_eq!(
        reveal(session, uuid.as_bytes()),
        (0, vec![" synthetic\npassword ".into()])
    );
    let (status, output) = save(session);
    assert_eq!((status, output.len()), (0, 1));
    let bytes = output
        .first()
        .ok_or_else(|| std::io::Error::other("fixture save returned no snapshot"))?;

    let saved_db = read(bytes)?;
    let entry = saved_db
        .entry(id)
        .ok_or_else(|| std::io::Error::other("saved fixture entry missing"))?;
    assert_eq!(entry.get_title(), Some(edits[0].1));
    assert_eq!(entry.get_username(), Some(edits[1].1));
    assert_eq!(entry.get_url().unwrap_or_default(), "");
    assert_eq!(entry.get_password(), Some(edits[3].1));
    assert!(entry
        .fields
        .get(fields::PASSWORD)
        .ok_or_else(|| std::io::Error::other("saved fixture field missing"))?
        .is_protected());
    let untouched = original_db
        .iter_all_entries()
        .find(|entry| entry.id() != id)
        .ok_or_else(|| std::io::Error::other("unselected fictional fixture entry missing"))?;
    assert!(
        *saved_db
            .entry(untouched.id())
            .ok_or_else(|| std::io::Error::other("unselected saved fixture entry missing"))?
            == *untouched
    );
    let mut invalid = 99;
    assert_eq!(
        // SAFETY: The ciphertext Vec and wrong synthetic password literal are live readable
        // spans, and output handle is separate aligned exclusive storage.
        unsafe {
            commonsafe_open(
                bytes.as_ptr(),
                bytes.len(),
                b"wrong".as_ptr(),
                5,
                &mut invalid,
            )
        },
        1
    );
    assert_eq!(invalid, 0);

    commonsafe_lock(session);
    let reopened = open_for_visit(bytes);
    assert_eq!(commonsafe_can_edit(reopened), 0);
    assert_eq!(
        edit(reopened, uuid.as_bytes(), EntryField::Password, b"again"),
        1
    );
    assert_eq!(save(reopened), (1, vec![]));
    assert_eq!(commonsafe_can_edit(session), 0);
    assert_eq!(save(session), (1, vec![]));
    assert_eq!(
        edit(session, uuid.as_bytes(), EntryField::Password, b"stale"),
        1
    );
    commonsafe_lock(reopened);
    let fresh = open_for_visit(DUPLICATES_FIXTURE);
    assert_eq!(
        reveal(fresh, uuid.as_bytes()),
        (0, vec!["synthetic-second".into()])
    );
    commonsafe_lock(fresh);
    Ok(())
}

#[test]
fn abi_rejects_invalid_edits_without_mutating_the_entry() -> std::io::Result<()> {
    let session = open_for_visit(FIXTURE);
    let id = visit_entries(session, b"")
        .1
        .first()
        .ok_or_else(|| std::io::Error::other("fictional fixture row missing"))?
        .0;
    for (field, value) in [
        (EntryField::Title, &b" \t"[..]),
        (EntryField::Username, b"bad\0value"),
        (EntryField::Password, b"bad\rvalue"),
        (EntryField::Url, &[0xff]),
        (EntryField::Password, &[b'a'; 4097]),
    ] {
        assert_eq!(edit(session, &id, field, value), 1);
    }
    assert_eq!(edit(session, &[0; 16], EntryField::Title, b"other"), 1);
    for (uuid, field, value, len) in [
        (id.as_ptr(), u32::MAX, b"x".as_ptr(), 1),
        (ptr::null(), EntryField::Title as u32, b"x".as_ptr(), 1),
        (id.as_ptr(), EntryField::Title as u32, ptr::null(), 1),
        (
            id.as_ptr(),
            EntryField::Title as u32,
            b"x".as_ptr(),
            usize::MAX,
        ),
    ] {
        assert_eq!(
            // SAFETY: Each malformed tuple tests a rejection check that executes before pointer
            // dereference (invalid field, null UUID/value, or oversized length); other supplied
            // spans are initialized.
            unsafe { commonsafe_edit_entry(session, uuid, field, value, len) },
            1
        );
    }
    assert_eq!(commonsafe_save(session, ptr::null_mut(), None), 1);
    let (status, bytes) = save(session);
    assert_eq!((status, bytes.len()), (0, 1));
    let snapshot = bytes
        .first()
        .ok_or_else(|| std::io::Error::other("fictional fixture snapshot missing"))?;
    assert!(read(snapshot)? == read(FIXTURE)?);
    commonsafe_lock(session);
    Ok(())
}

#[test]
fn abi_does_not_authorize_reencoded_fixtures_or_modified_metadata() -> std::io::Result<()> {
    let mut db = read(FIXTURE)?;
    for modified in [false, true] {
        if modified {
            db.meta
                .custom_data
                .get_mut("org.example.unknown")
                .ok_or_else(|| std::io::Error::other("fictional fixture metadata missing"))?
                .value = Some(keepass::db::CustomDataValue::String(
                "different opaque metadata".into(),
            ));
        }
        let mut bytes = Vec::new();
        db.save(&mut bytes, DatabaseKey::new().with_password(MASTER))
            .map_err(|error| std::io::Error::other(format!("save fictional fixture: {error:?}")))?;
        assert_ne!(bytes, FIXTURE);
        let session = open_for_visit(&bytes);
        assert_eq!(commonsafe_can_edit(session), 0);
        let id = visit_entries(session, b"")
            .1
            .first()
            .ok_or_else(|| std::io::Error::other("fictional fixture row missing"))?
            .0;
        assert_eq!(edit(session, &id, EntryField::Password, b"new"), 1);
        assert_eq!(save(session), (1, vec![]));
        assert_eq!(generate(session, 24), (1, vec![]));
        commonsafe_lock(session);
    }
    Ok(())
}

#[test]
fn abi_generates_without_editing_and_checks_lengths_and_session() -> std::io::Result<()> {
    let session = open_for_visit(FIXTURE);
    let result = (|| -> std::io::Result<()> {
        let id = visit_entries(session, b"")
            .1
            .first()
            .ok_or_else(|| std::io::Error::other("Read synthetic fixture entry"))?
            .0;
        for length in [0, 15, 129, usize::MAX] {
            assert_eq!(generate(session, length), (1, vec![]));
        }
        assert_eq!(
            commonsafe_generate_password(session, 24, ptr::null_mut(), None),
            1
        );
        for length in [16, 24, 128] {
            let (status, passwords) = generate(session, length);
            assert_eq!((status, passwords.len()), (0, 1));
            assert_eq!(passwords.first().map(Vec::len), Some(length));
            assert!(passwords.first().is_some_and(|password| password
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(byte))));
        }
        let generated = generate(session, 24)
            .1
            .pop()
            .ok_or_else(|| std::io::Error::other("Read synthetic generated fixture"))?;
        let comparison = generate(session, 24).1;
        assert_ne!(
            &generated,
            comparison
                .first()
                .ok_or_else(|| std::io::Error::other("Read synthetic comparison fixture"))?
        );
        assert_eq!(reveal(session, &id), (0, vec!["synthetic-before".into()]));
        assert_eq!(edit(session, &id, EntryField::Password, &generated), 0);
        let bytes = save(session)
            .1
            .pop()
            .ok_or_else(|| std::io::Error::other("Read synthetic saved fixture"))?;
        let reopened = open_for_visit(&bytes);
        let readback = (|| -> std::io::Result<()> {
            assert_eq!(
                reveal(reopened, &id),
                (
                    0,
                    vec![String::from_utf8(generated)
                        .map_err(|error| std::io::Error::other(error.utf8_error()))?]
                )
            );
            Ok(())
        })();
        commonsafe_lock(reopened);
        readback
    })();
    commonsafe_lock(session);
    result?;
    assert_eq!(generate(session, 24), (1, vec![]));
    Ok(())
}

#[path = "corpus/abi.rs"]
mod corpus;
