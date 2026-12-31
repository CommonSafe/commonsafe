//! Typed favorite, email and icon edits for app-owned KDBX entries.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::icons::IconChoice;
use crate::{valid_edit_value, with_session_result, EntryField};
use keepass::db::{EntryId, Value};
use zeroize::Zeroize;

const FAVORITE: &str = "Favorite";
const EMAIL: &str = "Email";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EntryFields {
    pub(crate) revision: u64,
    pub(crate) favorite: bool,
    pub(crate) icon: IconChoice,
    /// Presence and protection only. Use the selected custom-field reveal for the value.
    pub(crate) email_protected: Option<bool>,
}

pub(crate) enum EmailEdit<'a> {
    Keep,
    Set(&'a str),
    Remove,
}

pub(crate) fn inspect(handle: u64, id: EntryId) -> Option<EntryFields> {
    with_session_result(handle, |vault| {
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        Some(EntryFields {
            revision: vault.app_owned_revision?,
            favorite: entry.tags.iter().any(|tag| tag == FAVORITE),
            icon: IconChoice::from_entry(entry.icon()),
            email_protected: entry.fields.get(EMAIL).map(Value::is_protected),
        })
    })
}

pub(crate) fn apply(
    handle: u64,
    id: EntryId,
    revision: u64,
    favorite: Option<bool>,
    email: EmailEdit<'_>,
    icon: Option<IconChoice>,
) -> Option<()> {
    with_session_result(handle, |vault| {
        vault.write_key()?;
        if vault.app_owned_revision? != revision {
            return None;
        }
        let entry = vault.live_entry(id)?;
        let icon = match icon {
            Some(choice) => Some(choice.resolve(&vault.db)?),
            None => None,
        }
        .filter(|next| next.as_ref() != entry.icon());
        let favorite =
            favorite.filter(|&value| value != entry.tags.iter().any(|tag| tag == FAVORITE));
        if favorite == Some(true) && entry.tags.len() >= super::classification::MAX_TAGS {
            return None;
        }

        let existing = entry.fields.get(EMAIL);
        let email_changed = match email {
            EmailEdit::Keep => false,
            EmailEdit::Remove => existing.is_some(),
            EmailEdit::Set(value) => {
                if value.is_empty()
                    || value.trim() != value
                    || value.chars().any(char::is_control)
                    || !valid_edit_value(EntryField::Notes, value)
                {
                    return None;
                }
                if existing.is_none()
                    && (entry
                        .fields
                        .keys()
                        .any(|name| name.eq_ignore_ascii_case(EMAIL))
                        || entry
                            .fields
                            .keys()
                            .filter(|name| !super::custom::reserved(name))
                            .count()
                            >= super::custom::MAX_FIELDS)
                {
                    return None;
                }
                existing.is_none_or(|old| old.as_str() != value)
            }
        };
        if favorite.is_none() && !email_changed && icon.is_none() {
            return Some(());
        }
        let protected = existing.is_some_and(Value::is_protected);
        let mut entry = super::history::checkpoint_for_edit(vault, id)?;
        if let Some(icon) = icon {
            match icon {
                None => entry.set_icon_none(),
                Some(keepass::db::Icon::BuiltIn(index)) => entry.set_icon_builtin(index),
                // The pool was validated under this same lock. The history
                // checkpoint updates reverse links without removing pool items.
                Some(keepass::db::Icon::Custom(id)) => entry.set_icon_custom(id).ok()?,
            }
        }
        match favorite {
            Some(true) => entry.tags.push(FAVORITE.to_owned()),
            Some(false) => entry.tags.retain(|tag| tag != FAVORITE),
            None => {}
        }
        if email_changed {
            let displaced = match email {
                EmailEdit::Keep => None,
                EmailEdit::Remove => entry.fields.remove(EMAIL),
                EmailEdit::Set(value) => {
                    let value = if protected {
                        Value::protected(value.to_owned())
                    } else {
                        Value::unprotected(value.to_owned())
                    };
                    entry.fields.insert(EMAIL.to_owned(), value)
                }
            };
            if let Some(Value::Unprotected(mut value)) = displaced {
                value.zeroize();
            }
        }
        Some(())
    })
}

#[repr(C)]
pub struct FieldState {
    pub revision: u64,
    pub favorite: u32,
    pub email_state: u32,
}

#[repr(C)]
pub struct FieldEdit {
    pub revision: u64,
    pub favorite: u32,
    pub email_operation: u32,
    pub email: *const u8,
    pub email_len: usize,
}

/// # Safety
/// A non-null ID points to 16 initialized, readable bytes for the call.
pub(super) unsafe fn selected_id(id: *const u8) -> Option<EntryId> {
    // SAFETY: UUID bytes require alignment one; as_ref rejects null, and the ID is copied.
    let bytes = unsafe { id.cast::<[u8; 16]>().as_ref() }?;
    let uuid = uuid::Uuid::from_bytes(*bytes);
    (!uuid.is_nil()).then_some(EntryId::from_uuid(uuid))
}

/// # Safety
/// The ID follows [selected_id]. A non-null output is uniquely writable, aligned FieldState
/// storage separate from the ID and session state.
#[deny(clippy::arithmetic_side_effects)]
pub(crate) unsafe fn state_abi(handle: u64, id: *const u8, output: *mut FieldState) -> i32 {
    if output.is_null() {
        return 1;
    }
    // SAFETY: The state caller supplies the UUID bytes for this copy.
    let Some(state) = (unsafe { selected_id(id) }).and_then(|id| inspect(handle, id)) else {
        return 1;
    };
    // SAFETY: Null was rejected, and the caller guarantees exclusive aligned output storage.
    unsafe {
        output.write(FieldState {
            revision: state.revision,
            favorite: u32::from(state.favorite),
            email_state: match state.email_protected {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            },
        })
    };
    0
}

/// # Safety
/// The ID follows [selected_id]. The callback context must be valid for the synchronous call.
/// Email bytes are borrowed only during the callback and provisional until a zero return.
/// The callback must return normally without reentering the ABI or waiting on this session.
pub(crate) unsafe fn reveal_abi(
    handle: u64,
    id: *const u8,
    revision: u64,
    context: *mut std::ffi::c_void,
    receive: Option<crate::BytesVisitor>,
) -> i32 {
    // SAFETY: The reveal caller supplies readable UUID bytes for this copy.
    let (Some(id), Some(receive)) = (unsafe { selected_id(id) }, receive) else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        if vault.app_owned_revision? != revision {
            return None;
        }
        let entry = vault.live_entry(id)?;
        let email = super::custom::selected_value(&entry, EMAIL)?;
        receive(context, email.as_ptr(), email.len());
        Some(())
    })
    .map_or(1, |()| 0)
}

/// # Safety
/// The ID follows [selected_id]. A non-null edit points to an aligned, initialized FieldEdit.
/// Its email span, when set, must stay readable and immutable through the complete call.
/// Neither input may alias session state that can be mutated during the edit.
#[deny(clippy::multiple_unsafe_ops_per_block)]
pub(crate) unsafe fn apply_abi(handle: u64, id: *const u8, edit: *const FieldEdit) -> i32 {
    // SAFETY: The caller guarantees the UUID span for the complete call.
    let id = unsafe { selected_id(id) };
    // SAFETY: The caller guarantees the non-null edit's alignment and read lifetime.
    let edit = unsafe { edit.as_ref() };
    let (Some(id), Some(edit)) = (id, edit) else {
        return 1;
    };
    let favorite = match edit.favorite {
        0 => None,
        1 => Some(false),
        2 => Some(true),
        _ => return 1,
    };
    let no_input = edit.email.is_null() && edit.email_len == 0;
    let email = match edit.email_operation {
        0 if no_input => EmailEdit::Keep,
        1 => {
            // SAFETY: The caller retains the email span through apply; input validates its length and UTF-8.
            let Some(value) = (unsafe { super::input(edit.email, edit.email_len) }) else {
                return 1;
            };
            EmailEdit::Set(value)
        }
        2 if no_input => EmailEdit::Remove,
        _ => return 1,
    };
    apply(handle, id, edit.revision, favorite, email, None).map_or(1, |()| 0)
}

#[cfg(test)]
pub(crate) fn exercise_native_fields<T>(
    editor: &T,
    id: &uuid::Uuid,
    state: unsafe extern "C" fn(*const T, *const u8, *mut FieldState) -> i32,
    reveal: unsafe extern "C" fn(
        *const T,
        *const u8,
        u64,
        *mut std::ffi::c_void,
        Option<crate::BytesVisitor>,
    ) -> i32,
    apply: unsafe extern "C" fn(*const T, *const u8, *const FieldEdit) -> i32,
) -> std::io::Result<()> {
    use std::{ffi::c_void, ptr};

    extern "C" fn capture(context: *mut c_void, bytes: *const u8, size: usize) {
        // SAFETY: The test provides exclusive live Option storage and the ABI borrows the value
        // span only for this synchronous callback.
        let output = unsafe { &mut *context.cast::<Option<Vec<u8>>>() };
        // SAFETY: The callback's span is initialized for size bytes even for an empty value.
        *output = Some(unsafe { std::slice::from_raw_parts(bytes, size) }.to_vec());
    }

    let id = id.as_bytes().as_ptr();
    let mut data = FieldState {
        revision: 99,
        favorite: 99,
        email_state: 99,
    };
    let mut received: Option<Vec<u8>> = None;
    let target = ptr::from_mut(&mut received).cast();
    let value = b"synthetic@example.invalid";
    let mut edit = FieldEdit {
        revision: 0,
        favorite: 2,
        email_operation: 1,
        email: value.as_ptr(),
        email_len: value.len(),
    };
    // SAFETY: The fixture adapter accepts a null editor; UUID and exclusive output are live.
    assert_eq!(unsafe { state(ptr::null(), id, &mut data) }, 1);
    // SAFETY: The fixture adapter accepts a null UUID; editor and exclusive output are live.
    assert_eq!(unsafe { state(editor, ptr::null(), &mut data) }, 1);
    assert_eq!(
        (data.revision, data.favorite, data.email_state),
        (99, 99, 99)
    );
    // SAFETY: The editor and UUID are live borrows; data is exclusive aligned output.
    assert_eq!(unsafe { state(editor, id, &mut data) }, 0);
    let start = data.revision;
    assert_eq!((data.favorite, data.email_state), (0, 0));
    edit.revision = start;
    edit.favorite = 3;
    // SAFETY: The editor, UUID and edit are live borrows; the payload points to live
    // read-only bytes or the accepted absent input.
    assert_eq!(unsafe { apply(editor, id, &edit) }, 1);
    edit.favorite = 2;
    let oversized = [b'x'; crate::MAX_EDIT_BYTES + 1];
    edit.email = oversized.as_ptr();
    edit.email_len = oversized.len();
    // SAFETY: The editor, UUID and edit are live borrows; the payload points to live
    // read-only bytes or the accepted absent input.
    assert_eq!(unsafe { apply(editor, id, &edit) }, 1);
    edit.email = value.as_ptr();
    edit.email_len = value.len();
    // SAFETY: The editor, UUID and edit are live borrows; the payload points to live
    // read-only bytes or the accepted absent input.
    assert_eq!(unsafe { apply(editor, id, &edit) }, 0);
    // SAFETY: The editor, UUID and edit are live borrows; the payload points to live
    // read-only bytes or the accepted absent input.
    assert_eq!(unsafe { apply(editor, id, &edit) }, 1);
    assert_eq!(
        // SAFETY: The editor and UUID are live borrows; capture uses exclusive stack storage synchronously.
        unsafe { reveal(editor, id, start, target, Some(capture)) },
        1
    );
    assert!(received.is_none());
    // SAFETY: The editor and UUID are live borrows; data is exclusive aligned output.
    assert_eq!(unsafe { state(editor, id, &mut data) }, 0);
    assert_eq!(
        (data.revision, data.favorite, data.email_state),
        (
            start.checked_add(1).ok_or_else(|| std::io::Error::other(
                "Synthetic field fixture revision overflow"
            ))?,
            1,
            1
        )
    );
    assert_eq!(
        // SAFETY: The editor and UUID are live borrows; the fixture adapter accepts a missing visitor.
        unsafe { reveal(editor, id, data.revision, target, None) },
        1
    );
    assert_eq!(
        // SAFETY: The editor and UUID are live borrows; capture uses exclusive stack storage synchronously.
        unsafe { reveal(editor, id, data.revision, target, Some(capture)) },
        0
    );
    assert_eq!(received.as_deref(), Some(value.as_slice()));
    edit.revision = data.revision;
    // SAFETY: The editor, UUID and edit are live borrows; the payload points to live
    // read-only bytes or the accepted absent input.
    assert_eq!(unsafe { apply(editor, id, &edit) }, 0);
    // SAFETY: The editor and UUID are live borrows; data is exclusive aligned output.
    assert_eq!(unsafe { state(editor, id, &mut data) }, 0);
    assert_eq!(data.revision, edit.revision);
    edit.favorite = 1;
    edit.email_operation = 2;
    // SAFETY: The editor, UUID and edit are live borrows; the payload points to live
    // read-only bytes or the accepted absent input.
    assert_eq!(unsafe { apply(editor, id, &edit) }, 1);
    edit.email = ptr::null();
    edit.email_len = 0;
    // SAFETY: The editor, UUID and edit are live borrows; the payload points to live
    // read-only bytes or the accepted absent input.
    assert_eq!(unsafe { apply(editor, id, &edit) }, 0);
    // SAFETY: The editor and UUID are live borrows; data is exclusive aligned output.
    assert_eq!(unsafe { state(editor, id, &mut data) }, 0);
    assert_eq!(
        (data.revision, data.favorite, data.email_state),
        (
            start.checked_add(2).ok_or_else(|| std::io::Error::other(
                "Synthetic field fixture revision overflow"
            ))?,
            0,
            0
        )
    );
    assert_eq!(
        // SAFETY: The editor and UUID are live borrows; capture uses exclusive stack storage synchronously.
        unsafe { reveal(editor, id, data.revision, target, Some(capture)) },
        1
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    #![deny(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use std::io;

    struct FixtureSession(u64);

    impl Drop for FixtureSession {
        fn drop(&mut self) {
            crate::commonsafe_lock(self.0);
        }
    }

    #[test]
    fn entry_fields_distinguish_absence_and_empty_and_refuse_ambiguous_insertions() -> io::Result<()>
    {
        let mut vault = super::super::create(&uuid::Uuid::new_v4().to_string())?;
        let mut root = vault.db.root_mut();
        let mut available = root.add_entry();
        available.tags = (0..super::super::classification::MAX_TAGS)
            .map(|index| format!("tag-{index}"))
            .collect();
        let available = available.id();
        let mut collision = root.add_entry();
        collision.set_unprotected("email", "preserve@example.invalid");
        let collision = collision.id();
        let mut empty = root.add_entry();
        empty.set_unprotected(EMAIL, "");
        let empty = empty.id();
        let session = FixtureSession(
            crate::register_session(vault)
                .ok_or_else(|| io::Error::other("Synthetic metadata session unavailable"))?,
        );
        let handle = session.0;
        let inspect_metadata = |id| {
            inspect(handle, id).ok_or_else(|| io::Error::other("Synthetic entry metadata missing"))
        };

        assert_eq!(inspect_metadata(available)?.email_protected, None);
        assert_eq!(inspect_metadata(empty)?.email_protected, Some(false));
        let value = EmailEdit::Set("new@example.invalid");
        assert_eq!(apply(handle, available, 0, Some(true), value, None), None);
        assert_eq!(inspect_metadata(available)?.email_protected, None);
        assert_eq!(
            apply(
                handle,
                collision,
                0,
                Some(true),
                EmailEdit::Set("new@example.invalid"),
                None
            ),
            None
        );
        assert!(!inspect_metadata(collision)?.favorite);

        assert_eq!(
            apply(handle, empty, 0, None, EmailEdit::Remove, None),
            Some(())
        );
        assert_eq!(inspect_metadata(empty)?.email_protected, None);
        assert_eq!(
            apply(
                handle,
                available,
                1,
                None,
                EmailEdit::Set("new@example.invalid"),
                None
            ),
            Some(())
        );
        assert_eq!(inspect_metadata(available)?.email_protected, Some(false));
        assert_eq!(
            apply(handle, available, 2, Some(false), EmailEdit::Keep, None),
            Some(())
        );
        assert_eq!(inspect_metadata(available)?.revision, 2);

        extern "C" fn collect(context: *mut std::ffi::c_void, bytes: *const u8, len: usize) {
            // SAFETY: The caller lends its unique Vec for the duration of this callback.
            let output = unsafe { &mut *context.cast::<Vec<u8>>() };
            // SAFETY: Reveal lends the initialized email bytes until this callback returns.
            output.extend_from_slice(unsafe { std::slice::from_raw_parts(bytes, len) });
        }
        let mut read = Vec::<u8>::new();
        assert_eq!(
            // SAFETY: Exact UUID and selector spans are live, and collect receives separate output.
            unsafe {
                super::super::custom::reveal(
                    handle,
                    available.uuid().as_bytes().as_ptr(),
                    EMAIL.as_ptr(),
                    EMAIL.len(),
                    (&mut read as *mut Vec<u8>).cast(),
                    Some(collect),
                )
            },
            0
        );
        assert_eq!(read, b"new@example.invalid");
        assert_eq!(
            apply(handle, empty, 2, Some(true), EmailEdit::Keep, None),
            Some(())
        );
        assert!(inspect_metadata(empty)?.favorite);
        assert_eq!(
            apply(handle, empty, 3, Some(false), EmailEdit::Keep, None),
            Some(())
        );
        assert!(!inspect_metadata(empty)?.favorite);
        drop(session);
        Ok(())
    }
}
