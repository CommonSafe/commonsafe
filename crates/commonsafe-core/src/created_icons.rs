//! Bounded choices from the existing authenticated custom icon pool.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]
use crate::{with_session_result, with_session_state, Vault};
use keepass::{
    db::{CustomIconRef, Icon},
    Database,
};
use std::{ffi::c_void, panic::UnwindSafe};
use uuid::Uuid;

// KeePass PwIcon enumerates 0 through 68, with 69 as the count sentinel.
const BUILT_IN_COUNT: usize = 69;
const MAX_CHOICES: usize = 128;
const MAX_PREVIEW_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IconChoice {
    Clear,
    BuiltIn(usize),
    Custom(Uuid),
}

impl IconChoice {
    pub(super) fn from_entry(icon: Option<&Icon>) -> Self {
        match icon {
            Some(Icon::BuiltIn(id)) => Self::BuiltIn(*id),
            Some(Icon::Custom(id)) => Self::Custom(id.uuid()),
            None => Self::Clear,
        }
    }

    pub(super) fn resolve(self, db: &Database) -> Option<Option<Icon>> {
        match self {
            Self::Clear => Some(None),
            Self::BuiltIn(id) if id < BUILT_IN_COUNT => Some(Some(Icon::BuiltIn(id))),
            Self::BuiltIn(_) => None,
            Self::Custom(uuid) => Some(Some(Icon::Custom(select(db, uuid)?.id()))),
        }
    }
}

fn select(db: &Database, id: Uuid) -> Option<CustomIconRef<'_>> {
    if id.is_nil() || db.num_custom_icons() > MAX_CHOICES {
        return None;
    }
    db.iter_all_custom_icons()
        .find(|icon| icon.id().uuid() == id)
}

/// Collect stable selection IDs without copying icon data or user-defined names.
fn choices(vault: &Vault) -> Option<Vec<Uuid>> {
    vault.app_owned_revision?;
    vault.write_key()?;
    if vault.db.num_custom_icons() > MAX_CHOICES {
        return None;
    }
    let mut ids: Vec<_> = vault
        .db
        .iter_all_custom_icons()
        .map(|icon| icon.id().uuid())
        .collect();
    ids.sort_unstable();
    Some(ids)
}

#[cfg(test)]
pub(crate) fn list(handle: u64) -> Option<Vec<Uuid>> {
    with_session_result(handle, |vault| choices(vault))
}

/// Borrow the exact bytes of one selected icon under the active session lock.
pub(crate) fn read<T>(
    handle: u64,
    id: Uuid,
    receive: impl FnOnce(&[u8]) -> T + UnwindSafe,
) -> Option<T> {
    with_session_result(handle, |vault| {
        vault.app_owned_revision?;
        vault.write_key()?;
        let icon = select(&vault.db, id)?;
        if !(1..=MAX_PREVIEW_BYTES).contains(&icon.data.len()) {
            return None;
        }
        Some(receive(&icon.data))
    })
}

pub(crate) type IconVisitor = extern "C" fn(*mut c_void, *const u8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct IconState {
    pub session: u64,
    pub revision: u64,
    pub kind: u32,
    pub built_in: u32,
    pub custom: [u8; 16],
}

/// # Safety
/// A non-null ID points to 16 readable bytes. A non-null output points to aligned
/// IconState storage, exclusively writable and separate from the UUID and session.
pub(crate) unsafe fn state_abi(handle: u64, id: *const u8, output: *mut IconState) -> i32 {
    if output.is_null() {
        return 1;
    }
    // SAFETY: The caller supplies the readable UUID span; selected_id copies it.
    let Some(state) = (unsafe { super::entry_fields::selected_id(id) })
        .and_then(|id| super::entry_fields::inspect(handle, id))
    else {
        return 1;
    };
    let mut icon = IconState {
        session: handle,
        revision: state.revision,
        ..IconState::default()
    };
    match state.icon {
        IconChoice::Clear => {}
        IconChoice::BuiltIn(id) => {
            let Ok(id) = u32::try_from(id) else { return 1 };
            icon.kind = 1;
            icon.built_in = id;
        }
        IconChoice::Custom(id) => {
            icon.kind = 2;
            icon.custom = id.into_bytes();
        }
    }
    // SAFETY: Null was rejected and the caller supplied exclusive aligned output.
    unsafe { output.write(icon) };
    0
}

/// # Safety
/// A non-null ID points to 16 readable bytes. A non-null edit points to an aligned,
/// initialized IconState which remains immutably borrowed throughout the call.
#[deny(clippy::multiple_unsafe_ops_per_block)]
pub(crate) unsafe fn apply_abi(handle: u64, id: *const u8, edit: *const IconState) -> i32 {
    // SAFETY: The caller guarantees the UUID span for the complete call.
    let id = unsafe { super::entry_fields::selected_id(id) };
    // SAFETY: The caller guarantees the non-null edit's alignment and read lifetime.
    let edit = unsafe { edit.as_ref() };
    let (Some(id), Some(edit)) = (id, edit) else {
        return 1;
    };
    if edit.session != handle {
        return 1;
    }
    let custom = Uuid::from_bytes(edit.custom);
    let choice = match edit.kind {
        0 if edit.built_in == 0 && custom.is_nil() => IconChoice::Clear,
        1 if custom.is_nil() => IconChoice::BuiltIn(edit.built_in as usize),
        2 if edit.built_in == 0 && !custom.is_nil() => IconChoice::Custom(custom),
        _ => return 1,
    };
    super::entry_fields::apply(
        handle,
        id,
        edit.revision,
        None,
        super::entry_fields::EmailEdit::Keep,
        Some(choice),
    )
    .map_or(1, |()| 0)
}

pub(crate) fn visit_abi(handle: u64, context: *mut c_void, receive: Option<IconVisitor>) -> i32 {
    let Some(receive) = receive else {
        return 1;
    };
    with_session_state(handle, |vault, closing| {
        for id in choices(vault)? {
            if closing.load(std::sync::atomic::Ordering::Acquire) {
                return None;
            }
            receive(context, id.as_bytes().as_ptr());
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

#[cfg(test)]
pub(crate) fn exercise_native_icons<E>(
    editor: &E,
    handle: u64,
    id: Uuid,
    inspect: unsafe extern "C" fn(*const E, *const u8, *mut IconState) -> i32,
    apply: unsafe extern "C" fn(*const E, *const u8, *const IconState) -> i32,
    visit: unsafe extern "C" fn(*const E, *mut c_void, Option<IconVisitor>) -> i32,
) -> std::io::Result<()> {
    let uuid = id.as_bytes().as_ptr();
    let custom = with_session_result(handle, |vault| {
        Some(
            vault
                .db
                .root_mut()
                .set_icon_custom_new(vec![1, 3, 7])
                .id()
                .uuid(),
        )
    })
    .ok_or_else(|| std::io::Error::other("Set up custom icon fixture"))?;
    let mut choices = Vec::<Uuid>::new();
    extern "C" fn receive(context: *mut c_void, id: *const u8) {
        // SAFETY: Context identifies the unique live Vec out-parameter for this synchronous visitor.
        let choices = unsafe { &mut *context.cast::<Vec<Uuid>>() };
        // SAFETY: The fixture visitor supplies 16 initialized borrowed UUID bytes.
        let bytes = unsafe { *id.cast::<[u8; 16]>() };
        choices.push(Uuid::from_bytes(bytes));
    }
    let context = std::ptr::from_mut(&mut choices).cast();
    // SAFETY: Both fixture bridge functions borrow the live editor and the callback's unique Vec.
    assert_eq!(unsafe { visit(editor, context, Some(receive)) }, 0);
    let inspect = |state: &mut IconState| {
        // SAFETY: The editor and UUID outlive the call; state is aligned and exclusively borrowed.
        unsafe { inspect(editor, uuid, state) }
    };
    let apply = |state: &IconState| {
        // SAFETY: All three inputs are independent live, immutable borrows for the bridge.
        unsafe { apply(editor, uuid, state) }
    };
    assert_eq!(choices, [custom]);

    let mut initial = IconState::default();
    assert_eq!(inspect(&mut initial), 0);
    assert_eq!((initial.session, initial.kind), (handle, 0));
    for invalid in [
        IconState {
            kind: 99,
            ..initial
        },
        IconState {
            kind: 1,
            built_in: 69,
            ..initial
        },
        IconState {
            kind: 2,
            custom: Uuid::from_u128(1).into_bytes(),
            ..initial
        },
        IconState {
            session: 0,
            ..initial
        },
    ] {
        assert_eq!(apply(&invalid), 1);
    }
    let mut actual = IconState::default();
    assert_eq!(inspect(&mut actual), 0);
    assert_eq!(actual, initial);
    let revision_after = |increments| {
        initial
            .revision
            .checked_add(increments)
            .ok_or_else(|| std::io::Error::other("Synthetic icon fixture revision overflow"))
    };
    let selected = IconState {
        kind: 2,
        custom: custom.into_bytes(),
        ..initial
    };
    assert_eq!(apply(&selected), 0);
    assert_eq!(apply(&selected), 1);
    assert_eq!(inspect(&mut actual), 0);
    assert_eq!(
        actual,
        IconState {
            revision: revision_after(1)?,
            ..selected
        }
    );
    assert_eq!(apply(&actual), 0);
    assert_eq!(inspect(&mut actual), 0);
    assert_eq!(actual.revision, revision_after(1)?);
    let built_in = IconState {
        kind: 1,
        built_in: 68,
        custom: [0; 16],
        ..actual
    };
    assert_eq!(apply(&built_in), 0);
    assert_eq!(inspect(&mut actual), 0);
    assert_eq!(
        actual,
        IconState {
            revision: revision_after(2)?,
            ..built_in
        }
    );
    let clear = IconState {
        kind: 0,
        built_in: 0,
        ..actual
    };
    assert_eq!(apply(&clear), 0);
    assert_eq!(inspect(&mut actual), 0);
    assert_eq!(
        actual,
        IconState {
            revision: revision_after(3)?,
            ..clear
        }
    );
    with_session_result(handle, |vault| {
        let entry = vault.db.entry(keepass::db::EntryId::from_uuid(id))?;
        assert_eq!(
            IconChoice::from_entry(entry.historical(0)?.icon()),
            IconChoice::BuiltIn(68)
        );
        assert_eq!(
            IconChoice::from_entry(entry.historical(1)?.icon()),
            IconChoice::Custom(custom)
        );
        assert_eq!(vault.db.iter_all_custom_icons().next()?.data, [1, 3, 7]);
        vault.db.validate_kdbx4_attachment_graph()?;
        Some(())
    })
    .ok_or_else(|| {
        std::io::Error::other("Read icon fixture history and validate the attachment graph")
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_visitor_is_bound_to_the_session_until_callback_returns() -> std::io::Result<()> {
        extern "C" fn receive(context: *mut c_void, _: *const u8) {
            // SAFETY: This call uses a live, uniquely borrowed bool context.
            unsafe { *context.cast::<bool>() = crate::VISITING.get() };
        }
        let mut vault = super::super::create("Fictional icon callback fixture")?;
        vault.db.root_mut().set_icon_custom_new(vec![1]);
        let handle = crate::register_session(vault)
            .ok_or_else(|| std::io::Error::other("Register synthetic icon fixture session"))?;
        let mut guarded = false;
        let status = visit_abi(
            handle,
            std::ptr::from_mut(&mut guarded).cast(),
            Some(receive),
        );
        crate::commonsafe_lock(handle);
        assert_eq!((status, guarded), (0, true));
        Ok(())
    }

    #[test]
    fn icon_visitor_output_is_provisional_when_lock_begins() -> std::io::Result<()> {
        use std::{
            sync::{atomic::Ordering, mpsc},
            thread,
            time::{Duration, Instant},
        };

        struct Pending {
            ready: mpsc::Sender<()>,
            resume: mpsc::Receiver<()>,
            channel_failed: std::cell::Cell<bool>,
        }
        extern "C" fn pause(context: *mut c_void, _: *const u8) {
            // SAFETY: The reader's live stack context is borrowed only during this callback.
            let pending = unsafe { &*context.cast::<Pending>() };
            if pending.ready.send(()).is_err()
                || pending.resume.recv_timeout(Duration::from_secs(3)).is_err()
            {
                pending.channel_failed.set(true);
            }
        }

        let mut vault = super::super::create("Fictional icon lock fixture")?;
        vault.db.root_mut().set_icon_custom_new(vec![7]);
        let handle = crate::register_session(vault)
            .ok_or_else(|| std::io::Error::other("Register synthetic icon fixture"))?;
        let outcome = (|| -> std::io::Result<()> {
            let session =
                {
                    let sessions = match crate::SESSIONS.lock() {
                        Ok(sessions) => sessions,
                        Err(_) => {
                            return Err(std::io::Error::other(
                                "Synthetic icon session registry lock poisoned",
                            ))
                        }
                    };
                    sessions.open.get(&handle).cloned().ok_or_else(|| {
                        std::io::Error::other("Find synthetic icon fixture session")
                    })?
                };
            let (ready, entered) = mpsc::channel();
            let (continue_reading, resume) = mpsc::channel();
            thread::scope(|scope| -> std::io::Result<()> {
                let continue_reading = continue_reading;
                let reader = scope.spawn(move || {
                    let mut pending = Pending {
                        ready,
                        resume,
                        channel_failed: std::cell::Cell::new(false),
                    };
                    let status =
                        visit_abi(handle, std::ptr::from_mut(&mut pending).cast(), Some(pause));
                    if pending.channel_failed.get() {
                        return Err(std::io::Error::other(
                            "Synthetic icon callback channel failed",
                        ));
                    }
                    Ok(status)
                });
                let timeout = Duration::from_secs(3);
                entered
                    .recv_timeout(timeout)
                    .map_err(std::io::Error::other)?;
                let closer = scope.spawn(move || crate::commonsafe_lock(handle));
                let deadline = Instant::now() + timeout;
                while !session.closing.load(Ordering::Acquire) {
                    assert!(Instant::now() < deadline, "icon lock never began");
                    thread::yield_now();
                }
                assert!(!closer.is_finished());
                continue_reading.send(()).map_err(std::io::Error::other)?;
                let reader_status = match reader.join() {
                    Ok(status) => status?,
                    Err(_) => {
                        return Err(std::io::Error::other(
                            "Synthetic icon reader worker panicked",
                        ))
                    }
                };
                assert_eq!(reader_status, 1);
                if closer.join().is_err() {
                    return Err(std::io::Error::other("Synthetic icon lock worker panicked"));
                }
                assert!(with_session_result(handle, |_| Some(())).is_none());
                Ok(())
            })
        })();
        if outcome.is_err() {
            crate::commonsafe_lock(handle);
        }
        outcome
    }

    #[test]
    #[deny(clippy::indexing_slicing, clippy::unwrap_used)]
    fn icon_listing_and_selected_preview_enforce_separate_bounds() -> std::io::Result<()> {
        use super::super::TestSession;
        use std::io;

        let mut vault = super::super::create("Synthetic icon limits")?;
        let mut root = vault.db.root_mut();
        let oversized = root
            .set_icon_custom_new(vec![0; MAX_PREVIEW_BYTES + 1])
            .id()
            .uuid();
        let available = root
            .set_icon_custom_new(vec![7; MAX_PREVIEW_BYTES])
            .id()
            .uuid();
        let session = TestSession::new(vault)?;
        let handle = session.0;
        assert_eq!(list(handle).map(|icons| icons.len()), Some(2));
        assert_eq!(
            read(handle, available, |bytes| bytes.len()),
            Some(MAX_PREVIEW_BYTES)
        );
        assert_eq!(
            read(handle, oversized, |_| panic!("oversized icon read")),
            None::<()>
        );
        with_session_result(handle, |vault| {
            let total = vault.db.num_custom_icons();
            for _ in total..=MAX_CHOICES {
                vault.db.root_mut().set_icon_custom_new(vec![1]);
            }
            Some(())
        })
        .ok_or_else(|| io::Error::other("Could not seed icon inventory bound"))?;
        assert!(list(handle).is_none());
        assert!(read(handle, available, |_| true).is_none());
        Ok(())
    }
}
