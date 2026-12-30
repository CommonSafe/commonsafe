//! Exercise the public C entry points with disposable, ordinary synthetic vaults.
use commonsafe_core::{
    commonsafe_lock, commonsafe_open_cancellable, commonsafe_visit_entries_cancellable,
};
use keepass::{
    config::KdfConfig,
    db::{fields, DatabaseSaveError},
    Database, DatabaseKey,
};
use std::{ffi::c_void, ptr, sync::Mutex, time::Instant};

const MASTER: &str = "synthetic-browse-test";
static TEST_OPEN: Mutex<()> = Mutex::new(());

fn fixture(entries: usize, title_padding: usize) -> Result<Vec<u8>, DatabaseSaveError> {
    let mut db = Database::new();
    db.config.kdf_config = KdfConfig::Aes { rounds: 1000 };
    let padding = "x".repeat(title_padding);
    let mut root = db.root_mut();
    root.name = "Synthetic group".into();
    for index in 0..entries {
        let mut entry = root.add_entry();
        let family = if index == 2048 { "Overflow" } else { "Entry" };
        entry.set_unprotected(fields::TITLE, format!("{family} {index:04} {padding}"));
    }
    let mut encrypted = Vec::new();
    db.save(&mut encrypted, DatabaseKey::new().with_password(MASTER))?;
    Ok(encrypted)
}

struct Session(u64);

impl Drop for Session {
    fn drop(&mut self) {
        commonsafe_lock(self.0);
    }
}

#[derive(Default)]
struct Probe {
    calls: usize,
    cancel_at: Option<usize>,
    visits: usize,
    bytes: usize,
    counter_overflow: bool,
}

extern "C" fn check(context: *mut c_void) -> i32 {
    // SAFETY: The caller passes a live exclusive Probe for the synchronous serial cancellation
    // callback; no other alias is accessed.
    let probe = unsafe { &mut *context.cast::<Probe>() };
    let Some(calls) = probe.calls.checked_add(1) else {
        probe.counter_overflow = true;
        return 1;
    };
    probe.calls = calls;
    i32::from(probe.cancel_at == Some(probe.calls))
}

extern "C" fn visit(
    context: *mut c_void,
    _: *const u8,
    _: *const u8,
    path: usize,
    _: *const u8,
    title: usize,
) {
    // SAFETY: The same Probe context remains live and exclusively used by serial callbacks; this
    // visitor only updates counters.
    let probe = unsafe { &mut *context.cast::<Probe>() };
    let Some(visits) = probe.visits.checked_add(1) else {
        probe.counter_overflow = true;
        return;
    };
    let Some(bytes) = probe
        .bytes
        .checked_add(path)
        .and_then(|sum| sum.checked_add(title))
    else {
        probe.counter_overflow = true;
        return;
    };
    probe.visits = visits;
    probe.bytes = bytes;
}

fn open(encrypted: &[u8], probe: &mut Probe) -> std::io::Result<(i32, Session)> {
    // Keep checkpoint counts independent of other test opens waiting for the core slot.
    let _serial = TEST_OPEN.lock().map_err(|error| {
        std::io::Error::other(format!("Synthetic fixture serial-open guard: {error}"))
    })?;
    let mut handle = u64::MAX;
    // SAFETY: Encrypted bytes and static MASTER span their exact lengths; probe and separate
    // handle outputs remain exclusively live throughout open.
    let status = unsafe {
        commonsafe_open_cancellable(
            encrypted.as_ptr(),
            encrypted.len(),
            MASTER.as_ptr(),
            MASTER.len(),
            ptr::from_mut(probe).cast(),
            Some(check),
            &mut handle,
        )
    };
    let session = Session(handle);
    check_counters(probe)?;
    Ok((status, session))
}

fn check_counters(probe: &Probe) -> std::io::Result<()> {
    if probe.counter_overflow {
        return Err(std::io::Error::other(
            "Synthetic callback counters overflowed",
        ));
    }
    Ok(())
}

fn browse(session: &Session, query: &str, probe: &mut Probe) -> std::io::Result<i32> {
    let context = ptr::from_mut(probe).cast();
    // SAFETY: The live query span and exclusive Probe context remain valid through these serial
    // synchronous browse callbacks; none retains the pointer.
    let status = unsafe {
        commonsafe_visit_entries_cancellable(
            session.0,
            query.as_ptr(),
            query.len(),
            context,
            Some(visit),
            context,
            Some(check),
        )
    };
    check_counters(probe)?;
    Ok(status)
}

#[test]
fn cancelled_open_leaves_no_handle_at_each_observed_checkpoint(
) -> Result<(), Box<dyn std::error::Error>> {
    let encrypted = fixture(4, 20)?;
    let mut baseline = Probe::default();
    let (status, original) = open(&encrypted, &mut baseline)?;
    assert_eq!(status, 0);
    assert!(baseline.calls >= 8);
    for checkpoint in 1..=baseline.calls {
        let mut probe = Probe {
            cancel_at: Some(checkpoint),
            ..Probe::default()
        };
        let (status, cancelled) = open(&encrypted, &mut probe)?;
        assert_ne!(status, 0, "checkpoint {checkpoint}");
        assert_eq!(cancelled.0, 0, "checkpoint {checkpoint}");
    }
    assert_eq!(browse(&original, "", &mut Probe::default())?, 0);
    let (status, reopened) = open(&encrypted, &mut Probe::default())?;
    assert_eq!(status, 0);
    assert_ne!(original.0, reopened.0);
    Ok(())
}

#[test]
fn caps_browse_output_and_allows_narrow_search_near_the_budget(
) -> Result<(), Box<dyn std::error::Error>> {
    let encrypted = fixture(2049, 480)?;
    let started = Instant::now();
    let (status, session) = open(&encrypted, &mut Probe::default())?;
    let open_time = started.elapsed();
    assert_eq!(status, 0);
    let mut exact = Probe::default();
    let started = Instant::now();
    assert_eq!(browse(&session, "eNtRy ", &mut exact)?, 0);
    let browse_time = started.elapsed();
    assert_eq!(exact.visits, 2048);
    assert!((1024 * 1024 - 20_000..1024 * 1024).contains(&exact.bytes));

    let mut exceeded = Probe::default();
    assert_ne!(browse(&session, "", &mut exceeded)?, 0);
    assert_eq!(exceeded.visits, 2048, "no callback beyond the row budget");
    let mut narrowed = Probe::default();
    assert_eq!(browse(&session, "Entry 2047", &mut narrowed)?, 0);
    assert_eq!(narrowed.visits, 1);
    let mut oversized = Probe::default();
    assert_ne!(browse(&session, &"é".repeat(129), &mut oversized)?, 0);
    assert_eq!(oversized.visits, 0);
    eprintln!(
        "synthetic encrypted_bytes={} rows={} callback_text_bytes={} open_ms={:.2} browse_ms={:.2}",
        encrypted.len(),
        exact.visits,
        exact.bytes,
        open_time.as_secs_f64() * 1000.0,
        browse_time.as_secs_f64() * 1000.0
    );
    Ok(())
}

#[test]
fn cancelled_visit_does_not_continue_and_next_query_has_fresh_results(
) -> Result<(), Box<dyn std::error::Error>> {
    let encrypted = fixture(4, 20)?;
    let (status, session) = open(&encrypted, &mut Probe::default())?;
    assert_eq!(status, 0);
    let mut interrupted = Probe {
        cancel_at: Some(3),
        ..Probe::default()
    };
    assert_ne!(browse(&session, "", &mut interrupted)?, 0);
    assert_eq!(interrupted.visits, 1);
    let mut latest = Probe::default();
    assert_eq!(browse(&session, "Entry 0003", &mut latest)?, 0);
    assert_eq!(latest.visits, 1);
    commonsafe_lock(session.0);
    assert_ne!(browse(&session, "", &mut Probe::default())?, 0);
    Ok(())
}

#[test]
fn rejects_projected_text_over_budget_before_the_row_limit(
) -> Result<(), Box<dyn std::error::Error>> {
    let encrypted = fixture(1800, 600)?;
    let (status, session) = open(&encrypted, &mut Probe::default())?;
    assert_eq!(status, 0);
    let mut probe = Probe::default();
    assert_ne!(browse(&session, "", &mut probe)?, 0);
    assert!(probe.visits < 1800);
    assert!(probe.bytes <= 1024 * 1024);
    let mut narrowed = Probe::default();
    assert_eq!(browse(&session, "Entry 1799", &mut narrowed)?, 0);
    assert_eq!(narrowed.visits, 1);
    Ok(())
}
