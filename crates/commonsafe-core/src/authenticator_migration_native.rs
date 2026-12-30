//! The native fixture accepts part selectors, never caller-supplied QR text.
#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::*;
use crate::CancelCheck;

/// # Safety
/// `editor` must reference a live CreatedVault throughout the call. A non-null
/// `group` must point to an initialized readable UUID array. A non-null returned
/// token is owned by the caller and must be closed exactly once.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_auth_open(
    editor: &CreatedVault,
    session: u64,
    group: *const [u8; 16],
) -> *mut c_void {
    // SAFETY: The caller must supply a readable initialized UUID array for each non-null group
    // pointer. as_ref accepts null, and the group is copied before returning.
    let Some(group) = (unsafe { group.as_ref() }) else {
        return ptr::null_mut();
    };
    let group = GroupId::from_uuid(Uuid::from_bytes(*group));
    Intake::bind(editor, session, group).map_or(ptr::null_mut(), |intake| {
        Box::into_raw(Box::new(Some(intake))).cast()
    })
}

/// # Safety
/// `handle` must be null or a still-owned token returned by auth_open. No
/// other operation may use it during or after the close.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_auth_close(handle: *mut c_void) {
    if !handle.is_null() {
        // SAFETY: The caller transfers ownership of the still-live token returned by auth_open. Its
        // allocation is Box<Option<Intake>> and is recovered only once.
        drop(unsafe { Box::from_raw(handle.cast::<Option<Intake>>()) });
    }
}

/// # Safety
/// `editor` must be a live shared reference. A non-null `handle` must be
/// a live auth_open token that is not mutated or closed during this call.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_auth_current(
    editor: &CreatedVault,
    handle: *const c_void,
) -> i32 {
    i32::from(
        // SAFETY: The caller keeps the Option<Intake> allocation alive and excludes mutation/close
        // for this shared borrow. Null is handled by as_ref.
        unsafe { handle.cast::<Option<Intake>>().as_ref() }
            .and_then(Option::as_ref)
            .is_some_and(|intake| intake.pending.is_some() && intake.current(editor)),
    )
}

#[repr(C)]
pub struct Progress {
    count: u32,
    received: u32,
    duplicate: u32,
}

/// # Safety
/// `editor` must be a live shared reference. A non-null `handle` must be
/// a live auth_open token with exclusive access throughout the call.
/// A non-null `output` must point to distinct aligned writable Progress
/// storage that does not overlap the editor or token.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_auth_part(
    editor: &CreatedVault,
    handle: *mut c_void,
    part: u32,
    output: *mut Progress,
) -> i32 {
    let Some(intake) =
        // SAFETY: The caller exclusively owns the live Option<Intake> for this call; as_mut rejects
        // null and Option::as_mut rejects a consumed token.
        (unsafe { handle.cast::<Option<Intake>>().as_mut() }).and_then(Option::as_mut)
    else {
        return 1;
    };
    if output.is_null() {
        return 1;
    }
    let uri = match part {
        1 => include_str!("../../../fixtures/authenticator-migration/batch-0.txt"),
        2 => include_str!("../../../fixtures/authenticator-migration/batch-1.txt"),
        3 => include_str!("../../../fixtures/authenticator-migration/foreign.txt"),
        4 => include_str!("../../../fixtures/authenticator-migration/conflicting-part.txt"),
        5 => "otpauth-migration://offline?data=%GG",
        _ => return 1,
    };
    let previous = intake.pending.as_ref().map(Batch::progress);
    // Negative controls must never seed an otherwise stageable batch.
    if matches!(part, 3 | 4) && !previous.is_some_and(|(_, mask)| mask & 2 != 0) {
        intake.cancel();
        return 2;
    }
    match intake.receive(editor, uri.trim_end()) {
        Ok(()) => {}
        Err(Error::ConflictingBatch) => return 2,
        Err(Error::Wire | Error::WireCause(_)) => return 3,
        Err(_) => return 1,
    }
    let Some((count, received)) = intake.pending.as_ref().map(Batch::progress) else {
        return 1;
    };
    // SAFETY: The caller provides a distinct aligned writable Progress object for this call; null
    // was rejected before processing the part.
    unsafe {
        output.write(Progress {
            count,
            received,
            duplicate: u32::from(previous == Some((count, received))),
        });
    }
    0
}

type Row = extern "C" fn(*mut c_void, u32, u32);

/// # Safety
/// `editor` must be a live shared reference. A non-null `handle` must be
/// a live auth_open token with exclusive access for this call. The synchronous
/// visitor may use its valid caller context only during invocation, must return
/// normally, and must not reenter, mutate, or close the editor or token.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_auth_visit(
    editor: &CreatedVault,
    handle: *mut c_void,
    context: *mut c_void,
    visit: Option<Row>,
) -> i32 {
    let (Some(intake), Some(visit)) = (
        // SAFETY: The caller exclusively borrows the live token and keeps it alive throughout
        // callbacks; as_mut checks null and the Option handles consumption.
        unsafe { handle.cast::<Option<Intake>>().as_mut() }.and_then(Option::as_mut),
        visit,
    ) else {
        return 1;
    };
    let Ok(rows) = intake.preview(editor) else {
        return 1;
    };
    with_session_state(intake.session, |vault, closing| {
        if vault.app_owned_revision != Some(intake.revision) {
            return None;
        }
        for row in rows {
            if closing.load(Ordering::Acquire) {
                return None;
            }
            let advisory = if row.requires_separate_review() { 4 } else { 0 };
            let position = u32::try_from(row.position).ok()?;
            visit(context, position, 32 | advisory);
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// `editor` must be a live shared reference. A non-null `handle` must be
/// a live auth_open token with exclusive access for this call; staging may
/// consume the intake but the token allocation remains owned until auth_close.
/// A non-null choices pointer must address count readable initialized bytes,
/// disjoint from the token; the optional synchronous cancellation callback
/// must return normally without mutation, close, or reentry, using only its
/// valid caller context.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_auth_stage(
    editor: &CreatedVault,
    handle: *mut c_void,
    choices: *const u8,
    count: usize,
    confirmed: i32,
    context: *mut c_void,
    cancel: Option<CancelCheck>,
) -> i32 {
    if confirmed != 1 || choices.is_null() || !(1..=wire::MAX_RECORDS).contains(&count) {
        return -1;
    }
    // SAFETY: The caller provides a live uniquely borrowed Option<Intake> token, not one
    // concurrently used or closed; null is handled by as_mut.
    let Some(slot) = (unsafe { handle.cast::<Option<Intake>>().as_mut() }) else {
        return -1;
    };
    let Some(intake) = slot.take() else {
        return -1;
    };
    // SAFETY: The non-null choice pointer has a bounded nonzero count. The caller guarantees that
    // many initialized bytes are readable throughout the call; it is borrowed only synchronously.
    let Some(decisions) = (unsafe { std::slice::from_raw_parts(choices, count) })
        .iter()
        .map(|choice| match choice {
            0 => Some(Decision::Skip),
            1 | 5 => Some(Decision::Import {
                reviewed_separate: *choice == 5,
            }),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
    else {
        return -1;
    };
    let cancelled = || cancel.is_some_and(|probe| probe(context) != 0);
    intake
        .stage(editor, &decisions, true, cancelled, || {})
        .map_or(-1, |count| i32::try_from(count).unwrap_or(-1))
}
