use super::super::spreadsheet_import::tests::FixtureResult;
use super::*;
use keepass::db::fields;
use std::{fs, path::PathBuf};

const KEY: &str = "Synthetic checkup only";
const MARKER: &str = "fictional reuse marker";

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!(
                    "Synthetic checkup fixture cleanup failed: {:?}",
                    error.kind()
                );
            }
        }
    }
}

#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn workspace() -> std::io::Result<(CreatedVault, Scratch)> {
    let editor = CreatedVault::new(KEY).fixture("Create checkup fixture workspace")?;
    let cleanup = Scratch(editor.workspace.path().to_owned());
    Ok((editor, cleanup))
}

#[test]
fn checkup_groups_exact_logins_and_reports_only_advisory_ids() -> std::io::Result<()> {
    let (mut editor, _cleanup) = workspace()?;
    let ids = with_session_result(editor.session(), |vault| {
        let mut root = vault.db.root_mut();
        [
            ("HTTPS://Sample.invalid:443", "Alice", MARKER),
            ("https://sample.invalid/", "Alice", MARKER),
            ("https://sample.invalid/", "alice", MARKER),
            ("https://sample.invalid/Example", "Alice", "different A"),
            ("https://sample.invalid/example", "Alice", "different B"),
            ("https://sample.invalid:8443/", "Alice", "different C"),
            ("https://name@sample.invalid/", "Alice", MARKER),
            ("https://other.invalid/", " Bob ", MARKER),
            ("", "Bob", ""),
            ("https://sample.invalid/", "Alice", MARKER),
            ("https://only-bookmark.invalid", "", ""),
            ("https://sample.invalid/", "Alice", "different duplicate"),
            (
                "https://second.invalid/path",
                "Alice",
                "duplicate-only secret",
            ),
            (
                "https://second.invalid/path",
                "Alice",
                "duplicate-only secret",
            ),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (url, username, password))| {
            let mut entry = root.add_entry();
            entry.set_unprotected(fields::TITLE, "Same fictional title for every entry");
            entry.set_unprotected(fields::URL, url);
            entry.set_unprotected(fields::USERNAME, username);
            entry.set_protected(fields::PASSWORD, password);
            if index == 1 || index == 9 || index == 10 {
                entry.times.set_expiry_unix_seconds(100)?;
                entry.times.expires = Some(true);
            }
            Some(entry.id())
        })
        .collect::<Option<Vec<_>>>()
    })
    .fixture("Build Checkup advisory fixture")?;
    let [alice, duplicate, lowercase, _, _, _, at_sign, spaced, no_url, recycled, _, differing, second_pair_a, second_pair_b] =
        ids.as_slice()
    else {
        return Err(std::io::Error::other(
            "Expected fourteen Checkup fixture entries",
        ));
    };
    assert_eq!(editor.delete(*recycled), 0);
    editor.save().fixture("Save advisory fixture")?;
    let bound = Scope::bind(&editor).fixture("Bind advisory fixture")?;
    let findings = bound
        .run(&editor, 100, MAX_EXPIRY_WINDOW, || false)
        .fixture("Scan committed advisory fixture")?;
    let mut expected = vec![
        group(vec![alice.uuid(), duplicate.uuid(), differing.uuid()]),
        group(vec![second_pair_a.uuid(), second_pair_b.uuid()]),
    ];
    expected.sort_unstable();
    assert_eq!(findings.duplicates, expected);
    assert_eq!(
        findings.reuse,
        [group(vec![
            alice.uuid(),
            duplicate.uuid(),
            lowercase.uuid()
        ])]
    );
    assert_eq!(findings.expired, [duplicate.uuid()]);
    assert!(bound
        .run(&editor, 99, MAX_EXPIRY_WINDOW, || false)
        .fixture("Scan at earlier clock time")?
        .expired
        .is_empty());
    assert_eq!(findings.missing.len(), 3);
    for id in [at_sign, spaced] {
        let item = findings
            .missing
            .iter()
            .find(|item| item.entry == id.uuid())
            .fixture("Find ambiguous identity report")?;
        assert!(item.ambiguous_identity && !item.url && !item.username);
    }
    let missing = findings
        .missing
        .iter()
        .find(|item| item.entry == no_url.uuid())
        .fixture("Find missing identity report")?;
    assert!(missing.url && missing.password && !missing.ambiguous_identity);

    let debug = format!("{findings:?}");
    for raw in [MARKER, "Alice", "sample.invalid", "Same fictional title"] {
        assert!(!debug.contains(raw));
    }
    assert!(
        bound
            .run(&editor, 100, MAX_EXPIRY_WINDOW, || false)
            .fixture("Repeat committed scan")?
            == findings
    );
    assert!(
        editor
            .workspace
            .load()
            .fixture("Verify advisory source head")?
            == bound.base
    );
    assert!(
        fs::read(
            editor.workspace.path().join(
                bound
                    .base
                    .name
                    .to_str()
                    .fixture("Decode advisory source name")?
            )
        )
        .fixture("Read advisory source bytes")?
            == bound.base.snapshot.bytes
    );
    Ok(())
}

#[test]
fn checkup_refuses_wrong_workspace_lock_read_only_uncommitted_and_stale_sessions(
) -> std::io::Result<()> {
    let (mut editor, _cleanup) = workspace()?;
    assert!(Scope::bind(&editor).is_none());
    editor.save().fixture("Save Checkup source fixture")?;
    let (mut other, _other) = workspace()?;
    other.save().fixture("Save other fixture")?;
    let scope = Scope::bind(&editor).fixture("Bind committed scope")?;
    assert!(scope.run(&other, 0, MAX_EXPIRY_WINDOW, || false).is_none());
    assert!(scope.run(&editor, 0, MAX_EXPIRY_WINDOW, || true).is_none());
    assert_eq!(editor.add("Synthetic draft"), 0);
    assert!(scope.run(&editor, 0, MAX_EXPIRY_WINDOW, || false).is_none());
    editor.lock();
    assert!(scope.run(&editor, 0, MAX_EXPIRY_WINDOW, || false).is_none());
    assert_ne!(editor.reopen_read_only(KEY), 0);
    assert!(Scope::bind(&editor).is_none());
    editor.lock();
    assert_ne!(editor.resume_editing(KEY), 0);
    assert!(scope.run(&editor, 0, MAX_EXPIRY_WINDOW, || false).is_none());
    let fresh = Scope::bind(&editor).fixture("Bind fresh scope")?;
    assert!(fresh.run(&editor, 0, MAX_EXPIRY_WINDOW, || false).is_some());
    let mut competing = CreatedVault::open_owned(editor.workspace.id(), KEY)
        .fixture("Open competing fixture editor")?;
    assert_eq!(competing.add("Synthetic committed change"), 0);
    competing.save().fixture("Save competing fixture change")?;
    assert!(fresh.run(&editor, 0, MAX_EXPIRY_WINDOW, || false).is_none());
    Ok(())
}

#[test]
fn checkup_refuses_over_budget_and_distinguishes_account_forms() -> std::io::Result<()> {
    let mut vault = crate::created_model::create(KEY).fixture("Create Checkup budget fixture")?;
    for _ in 0..MAX_ENTRIES {
        vault.db.root_mut().add_entry();
    }
    assert!(scan(&vault, 0, MAX_EXPIRY_WINDOW, || false).is_some());
    vault.db.root_mut().add_entry();
    assert!(scan(&vault, 0, MAX_EXPIRY_WINDOW, || false).is_none());
    let a = Account::qualify("https://example.invalid", "Owner")
        .fixture("Qualify first account fixture")?;
    let b = Account::qualify("https://EXAMPLE.invalid:443/", "Owner")
        .fixture("Qualify equivalent account fixture")?;
    assert!(a == b);
    for (url, login) in [
        ("http://example.invalid", "Owner"),
        ("https://example.invalid:9999", "Owner"),
        ("https://example.invalid/Path", "Owner"),
        ("https://example.invalid", "owner"),
    ] {
        assert!(a != Account::qualify(url, login).fixture("Qualify distinct account fixture")?);
    }
    for url in [
        "https://example.invalid:99999",
        "https://example.invalid\\path",
        "https://[::1]/",
        "https://example.invalid./",
    ] {
        assert!(Account::qualify(url, "Owner").is_none());
    }
    Ok(())
}

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn checkup_abi_refuses_a_workspace_outside_the_named_test_library() -> std::io::Result<()> {
    extern "C" fn count(context: *mut c_void, _: u32, _: u32, _: *const u8, _: u32) {
        // SAFETY: The test passes a live exclusive stack usize to this synchronous callback; no
        // pointer escapes.
        unsafe { *context.cast::<usize>() += 1 };
    }
    let (mut editor, _cleanup) = workspace()?;
    editor.save()?;
    let mut revision = u64::MAX;
    let mut callbacks = 0usize;
    assert_eq!(
        // SAFETY: The test initializes a separate revision output and live callback context,
        // which remain exclusively accessible through this call.
        unsafe {
            commonsafe_synthetic_checkup_visit(
                &editor,
                editor.session(),
                0,
                MAX_EXPIRY_WINDOW,
                &mut revision,
                (&mut callbacks as *mut usize).cast(),
                Some(count),
                None,
            )
        },
        1
    );
    assert_eq!(revision, u64::MAX);
    assert_eq!(callbacks, 0);
    Ok(())
}

#[test]
fn checkup_exact_url_and_password_boundaries() {
    for url in [
        "HTTP://example.invalid:80/a%20b?x=y#top",
        "http://192.0.2.1?x=y",
    ] {
        assert!(WebAddress::parse(url).is_some_and(|url| !url.secure));
    }
    for url in [
        "https://example.invalid",
        "https://example.invalid#page",
        "https://example.invalid/?q=%23",
        "https://0xnotice.example.invalid:65535?name=%C3%A9",
    ] {
        assert!(WebAddress::parse(url).is_some_and(|url| url.secure));
    }
    for url in [
        " http://example.invalid/",
        "http://user@example.invalid/a",
        "http://example.invalid/a b",
        "http://example.invalid/a%QF",
        "http://example.invalid/a#x#y",
        "http://exa_mple.invalid",
        "http://example.invalid/a\\b",
        "http://example.invalid:0",
        "http://[::1]/",
        "http://0x7f000001/",
        "http://example.0XFF/",
        "http://example.0x/",
        "http://127.1/",
        "app://example.invalid/a",
        "http://café.invalid/",
    ] {
        assert!(WebAddress::parse(url).is_none());
    }
    assert!(WebAddress::parse(&format!(
        "http://example.invalid/{}",
        "a".repeat(MAX_EDIT_BYTES)
    ))
    .is_none());
    for (password, expected) in [
        ("", (0, false)),
        ("abcdefg", (SHORT, false)),
        ("abcdefgh", (0, false)),
        ("aaaaaaaa", (SINGLE_REPEAT, false)),
        ("ababab", (SHORT | BLOCK_REPEAT, false)),
        ("abcabcabc", (BLOCK_REPEAT, false)),
        ("abcabcabcX", (0, false)),
        ("éééé", (SHORT, true)),
        ("αβγδεζηθ", (0, true)),
        (" abcdefg", (0, true)),
    ] {
        assert_eq!(password_observations(password), expected);
    }
    assert_eq!(
        password_observations(&"a".repeat(MAX_PATTERN_BYTES)),
        (SINGLE_REPEAT, false)
    );
    assert_eq!(
        password_observations(&"a".repeat(MAX_PATTERN_BYTES + 1)),
        (0, true)
    );
}

#[test]
#[deny(clippy::indexing_slicing, clippy::unwrap_used)]
fn checkup_expiry_window_partition_and_unknown_fields_are_exact() -> std::io::Result<()> {
    use std::io;

    let mut vault = crate::created_model::create(KEY)?;
    let mut ids = Vec::new();
    for (until, enabled, url, password) in [
        (100, true, "http://example.invalid/private", "abcabcabc"),
        (101, true, "https://x.invalid", "fictional marker"),
        (160, true, "http://example.invalid/%X0", "éééé"),
        (161, true, "https://x.invalid", "abcdefgh"),
        (101, false, "https://x.invalid", "abcdefgh"),
    ] {
        let mut root = vault.db.root_mut();
        let mut entry = root.add_entry();
        entry.set_unprotected(fields::USERNAME, "Fictional username");
        entry.set_unprotected(fields::URL, url);
        entry.set_protected(fields::PASSWORD, password);
        entry
            .times
            .set_expiry_unix_seconds(until)
            .ok_or_else(|| io::Error::other("Invalid expiry fixture time"))?;
        entry.times.expires = Some(enabled);
        ids.push(entry.id().uuid());
    }
    let [expired, next, boundary, _, _] = ids.as_slice() else {
        return Err(io::Error::other("Expected five expiry fixture entries"));
    };
    let results = scan(&vault, 100, 60, || false)
        .ok_or_else(|| io::Error::other("Could not scan expiry fixture"))?;
    assert_eq!(results.expired, [*expired]);
    let mut expected = vec![
        (5, *expired, 0),
        (6, *next, 0),
        (6, *boundary, 0),
        (7, *expired, BLOCK_REPEAT),
        (7, *boundary, SHORT),
        (8, *next, PATTERN_UNAVAILABLE),
        (8, *boundary, URL_UNAVAILABLE | PATTERN_UNAVAILABLE),
    ];
    expected.sort_unstable();
    assert_eq!(results.advisory, expected);
    assert!(scan(&vault, 100, 0, || false)
        .ok_or_else(|| io::Error::other("Could not scan zero-window expiry fixture"))?
        .advisory
        .iter()
        .all(|f| f.0 != 6));
    assert!(scan(&vault, 100, -1, || false).is_none());
    assert!(scan(&vault, i64::MAX, 1, || false).is_none());
    assert!(scan(&vault, 0, MAX_EXPIRY_WINDOW + 1, || false).is_none());
    assert!(scan(&vault, 100, 60, || true).is_none());
    let rendered = format!("{results:?}");
    for example in [
        "Fictional username",
        "private",
        "abcabcabc",
        "fictional marker",
        "éééé",
    ] {
        assert!(!rendered.contains(example));
    }
    Ok(())
}

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn checkup_abi_cancelled_callback_never_acknowledges_partial_results() -> std::io::Result<()> {
    extern "C" fn count(context: *mut c_void, _: u32, _: u32, _: *const u8, _: u32) {
        // SAFETY: The test passes a live exclusive stack usize to this synchronous callback; no
        // pointer escapes.
        unsafe { *context.cast::<usize>() += 1 };
    }
    extern "C" fn cancel(context: *mut c_void) -> i32 {
        // SAFETY: The synchronous cancellation callback reads the same initialized counter
        // between visitor calls; no concurrent access occurs.
        i32::from(unsafe { *context.cast::<usize>() } != 0)
    }
    let library = Arc::new(CreatedLibrary::new_test()?);
    let _scratch = Scratch(PathBuf::from(format!(
        "/private/tmp/commonsafe-library-test.{}",
        library
            .test_id()
            .fixture("Find checkup fixture library ID")?
    )));
    let mut editor = CreatedVault::new_with(
        || CreatedStore::initialize_in_library(library, "Fictional Checkup cancel"),
        KEY,
    )
    .fixture("Create named checkup fixture")?;
    with_session_result(editor.session(), |vault| {
        let mut group = vault.db.root_mut();
        let mut entry = group.add_entry();
        entry.set_unprotected(fields::URL, "http://fictional.invalid");
        entry.set_unprotected(fields::USERNAME, "fictional");
        entry.set_protected(fields::PASSWORD, "abababab");
        Some(())
    })
    .fixture("Seed checkup fixture entry")?;
    editor.save()?;
    let saved = editor.workspace.load()?;
    let mut revision = u64::MAX;
    let mut callbacks = 0usize;
    // SAFETY: The editor is live, revision is separate exclusive stack storage and both callbacks
    // access their shared counter serially.
    let code = unsafe {
        commonsafe_synthetic_checkup_visit(
            &editor,
            editor.session(),
            100,
            60,
            &mut revision,
            (&mut callbacks as *mut usize).cast(),
            Some(count),
            Some(cancel),
        )
    };
    assert_eq!((code, revision, callbacks), (1, u64::MAX, 1));
    assert_eq!(editor.workspace.load()?, saved);
    Ok(())
}
