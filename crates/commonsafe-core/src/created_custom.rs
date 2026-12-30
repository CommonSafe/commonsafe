//! Custom strings in an authenticated, app-owned editing session.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use crate::{valid_edit_value, with_session_result, BytesVisitor, EntryField};
use keepass::db::{fields, Entry, EntryId, Value};
use std::{cell::Cell, collections::HashMap, ffi::c_void};
use uuid::Uuid;
use zeroize::Zeroize;

pub(super) const MAX_FIELDS: usize = 64;
const MAX_NAME_BYTES: usize = 256;
const MAX_EDITS: usize = 32;

pub(crate) type NameVisitor = extern "C" fn(*mut c_void, *const u8, usize, u32);

#[repr(C)]
pub struct CustomEdit {
    pub operation: u32,
    pub protected_value: u32,
    pub name: *const u8,
    pub name_len: usize,
    pub argument: *const u8,
    pub argument_len: usize,
}

enum Edit<'a> {
    Insert(&'a str, &'a str, bool),
    Replace(&'a str, &'a str, bool),
    Rename(&'a str, &'a str),
    Delete(&'a str),
}

// Reserve the entire external passkey namespace, including future fields.
fn is_passkey_field(name: &str) -> bool {
    let name = name.trim();
    let prefix = "KPEX_PASSKEY";
    name.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        && matches!(name.as_bytes().get(prefix.len()), None | Some(b'_'))
}

pub(super) fn reserved(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        fields::TITLE,
        fields::USERNAME,
        fields::PASSWORD,
        fields::URL,
        fields::NOTES,
        fields::OTP,
    ]
    .iter()
    .any(|key| name.eq_ignore_ascii_case(key))
        || is_passkey_field(name)
        || lower.starts_with("timeotp-")
        || lower.starts_with("hmacotp-")
}

pub(crate) fn valid_name(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES
        && !name.trim().is_empty()
        && !name.chars().any(char::is_control)
        && valid_edit_value(EntryField::Notes, name)
        && !reserved(name)
}

/// # Safety
/// Non-null input must be initialized and readable for the stated byte length.
/// Its allocation must remain immutable for the returned string's lifetime.
unsafe fn name<'a>(bytes: *const u8, len: usize) -> Option<&'a str> {
    if len > MAX_NAME_BYTES {
        return None;
    }
    // SAFETY: The caller supplies the bounded name span and its borrow lifetime.
    unsafe { super::input(bytes, len) }.filter(|name| valid_name(name))
}

impl CustomEdit {
    /// # Safety
    /// Each CustomEdit input span must be readable when used by its operation and immutable
    /// throughout the returned edit's borrow of this descriptor.
    unsafe fn parse(&self) -> Option<Edit<'_>> {
        // SAFETY: The descriptor caller supplies the name bytes for this edit borrow.
        let field = unsafe { name(self.name, self.name_len) }?;
        match self.operation {
            1 | 2 if self.protected_value <= 1 => {
                let value = if self.argument_len == 0 {
                    ""
                } else {
                    // SAFETY: Set/replace borrows the caller-owned value for this descriptor lifetime.
                    unsafe { super::input(self.argument, self.argument_len) }?
                };
                if !valid_edit_value(EntryField::Notes, value) {
                    return None;
                }
                let protect = self.protected_value == 1;
                Some(if self.operation == 1 {
                    Edit::Insert(field, value, protect)
                } else {
                    Edit::Replace(field, value, protect)
                })
            }
            3 if self.protected_value == 0 => {
                // SAFETY: Rename uses the caller-owned argument as the destination name span.
                let destination = unsafe { name(self.argument, self.argument_len) }?;
                Some(Edit::Rename(field, destination))
            }
            4 if self.protected_value == 0 && self.argument_len == 0 => Some(Edit::Delete(field)),
            _ => None,
        }
    }
}

/// # Safety
/// A non-null UUID pointer must address 16 initialized bytes for this call.
unsafe fn entry_id(id: *const u8) -> Option<EntryId> {
    if id.is_null() {
        return None;
    }
    // SAFETY: Null was rejected; the 16-byte copy has byte alignment and does not escape.
    Some(EntryId::from_uuid(Uuid::from_bytes(unsafe {
        id.cast::<[u8; 16]>().read()
    })))
}

/// # Safety
/// A non-null ID must address 16 readable bytes. The callback context must be valid for the
/// callback; metadata spans are borrowed during the synchronous call only. The callback must
/// return normally without reentering this ABI or waiting on this session.
pub(crate) unsafe fn visit(
    handle: u64,
    id: *const u8,
    context: *mut c_void,
    receive: Option<NameVisitor>,
) -> i32 {
    // SAFETY: The visit caller guarantees the UUID bytes; the helper rejects null.
    let (Some(id), Some(receive)) = (unsafe { entry_id(id) }, receive) else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        let mut names = Vec::new();
        for (name, value) in &entry.fields {
            if !reserved(name) {
                if names.len() == MAX_FIELDS || !valid_name(name) {
                    return None;
                }
                names.push((name, value.is_protected()));
            }
        }
        names.sort_unstable_by_key(|(name, _)| *name);
        for (name, protected) in names {
            receive(context, name.as_ptr(), name.len(), u32::from(protected));
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

pub(super) fn selected_value<'a>(entry: &'a Entry, key: &str) -> Option<&'a str> {
    if is_passkey_field(key) {
        return None;
    }
    let value = entry.fields.get(key)?.as_str();
    (value.len() <= crate::MAX_EDIT_BYTES).then_some(value)
}

/// # Safety
/// The UUID and callback follow [visit]'s contract. Non-null key input must
/// address an immutable, initialized byte span of the supplied length during the call.
/// Callback bytes are provisional until a successful return.
pub(crate) unsafe fn reveal(
    handle: u64,
    id: *const u8,
    key: *const u8,
    length: usize,
    context: *mut c_void,
    receive: Option<BytesVisitor>,
) -> i32 {
    let (Some(id), Some(key), Some(receive)) = (
        // SAFETY: The caller supplies the readable UUID span.
        unsafe { entry_id(id) },
        // SAFETY: The caller retains the selector bytes for the entire lookup.
        unsafe { name(key, length) },
        receive,
    ) else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        let value = selected_value(&entry, key)?;
        receive(context, value.as_ptr(), value.len());
        Some(())
    })
    .map_or(1, |()| 0)
}

type FieldPlan<'a> = HashMap<&'a str, (&'a str, bool)>;

fn insert_field<'a>(
    fields: &mut FieldPlan<'a>,
    name: &'a str,
    value: (&'a str, bool),
) -> Option<()> {
    let folded = name.to_lowercase();
    if fields.len() >= MAX_FIELDS || fields.keys().any(|old| old.to_lowercase() == folded) {
        return None;
    }
    fields.insert(name, value);
    Some(())
}

fn edit_needed<'a>(entry: &'a Entry, edits: &[Edit<'a>]) -> Option<bool> {
    let mut original = FieldPlan::new();
    for (name, value) in entry.fields.iter().filter(|(name, _)| !reserved(name)) {
        if original.len() >= MAX_FIELDS || !valid_name(name) {
            return None;
        }
        original.insert(name.as_str(), (value.as_str(), value.is_protected()));
    }
    // Simulate the whole batch with borrowed names and values. Compare final
    // state so a valid batch that cancels itself creates no history.
    let mut plan = original.clone();
    for edit in edits {
        match *edit {
            Edit::Insert(name, value, protect) => insert_field(&mut plan, name, (value, protect))?,
            Edit::Replace(name, value, protect) => *plan.get_mut(name)? = (value, protect),
            Edit::Rename(old, new) => {
                let value = plan.remove(old)?;
                insert_field(&mut plan, new, value)?;
            }
            Edit::Delete(name) => {
                plan.remove(name)?;
            }
        }
    }
    Some(plan != original)
}

type FieldSlot = Cell<Option<Value<String>>>;

// Each exact name touched by the batch has one slot. An empty slot represents
// an absent field before, between, or after the edits.
fn edit_slots<'a>(edits: &[Edit<'a>]) -> HashMap<&'a str, FieldSlot> {
    let mut slots = HashMap::new();
    for edit in edits {
        match *edit {
            Edit::Insert(name, ..) | Edit::Replace(name, ..) | Edit::Delete(name) => {
                slots.entry(name).or_default();
            }
            Edit::Rename(old, new) => {
                slots.entry(old).or_default();
                slots.entry(new).or_default();
            }
        }
    }
    slots
}

enum SlotEdit<'a> {
    Set(&'a FieldSlot, &'a str, bool),
    Rename(&'a FieldSlot, &'a FieldSlot),
    Delete(&'a FieldSlot),
}

impl<'a> SlotEdit<'a> {
    fn bind(edit: &Edit<'a>, slots: &'a HashMap<&str, FieldSlot>) -> Option<Self> {
        Some(match *edit {
            Edit::Insert(name, value, protect) | Edit::Replace(name, value, protect) => {
                Self::Set(slots.get(name)?, value, protect)
            }
            Edit::Rename(old, new) => Self::Rename(slots.get(old)?, slots.get(new)?),
            Edit::Delete(name) => Self::Delete(slots.get(name)?),
        })
    }

    fn commit(self) {
        let displaced = match self {
            Self::Set(slot, value, protect) => {
                let value = if protect {
                    Value::protected(value.to_owned())
                } else {
                    Value::unprotected(value.to_owned())
                };
                slot.replace(Some(value))
            }
            Self::Rename(source, destination) => {
                let value = source.take();
                destination.replace(value)
            }
            Self::Delete(slot) => slot.take(),
        };
        if let Some(Value::Unprotected(mut value)) = displaced {
            value.zeroize();
        }
    }
}

/// # Safety
/// The non-null ID spans 16 initialized bytes. Non-null changes must be a properly
/// aligned array of initialized CustomEdit records in one allocation. Those
/// records and their operation-specific payload spans remain readable and immutable
/// throughout the call, including while waiting for the session mutex.
pub(crate) unsafe fn apply(
    handle: u64,
    id: *const u8,
    changes: *const CustomEdit,
    count: usize,
) -> i32 {
    // SAFETY: Apply requires a readable UUID; the helper rejects null.
    let Some(id) = (unsafe { entry_id(id) }) else {
        return 1;
    };
    if changes.is_null() || !(1..=MAX_EDITS).contains(&count) {
        return 1;
    }
    // SAFETY: Alignment and the single initialized allocation are caller obligations; count is bounded.
    let changes = unsafe { std::slice::from_raw_parts(changes, count) };
    let Some(edits) = changes
        .iter()
        .map(|edit| {
            // SAFETY: The caller retains each operation-specific span along with its descriptor.
            unsafe { edit.parse() }
        })
        .collect::<Option<Vec<_>>>()
    else {
        return 1;
    };
    with_session_result(handle, |vault| {
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        if !edit_needed(&entry, &edits)? {
            return Some(());
        }
        let slots = edit_slots(&edits);
        let plan = edits
            .iter()
            .map(|edit| SlotEdit::bind(edit, &slots))
            .collect::<Option<Vec<_>>>()?;
        let mut entry = super::history::checkpoint_for_edit(vault, id)?;

        // The checkpoint snapshots the original fields. Under the same session
        // lock, move touched values into the slots the plan already references.
        // The validated edit order determines each move and displacement.
        for (name, slot) in &slots {
            slot.set(entry.fields.remove(*name));
        }
        for edit in plan {
            edit.commit();
        }
        for (name, slot) in slots {
            if let Some(value) = slot.into_inner() {
                entry.fields.insert(name.to_owned(), value);
            }
        }
        Some(())
    })
    .map_or(1, |()| 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operation(kind: u32, protect: u32, name: &str, argument: &str) -> CustomEdit {
        CustomEdit {
            operation: kind,
            protected_value: protect,
            name: name.as_ptr(),
            name_len: name.len(),
            argument: argument.as_ptr(),
            argument_len: argument.len(),
        }
    }

    extern "C" fn collect_name(context: *mut c_void, key: *const u8, len: usize, protected: u32) {
        // SAFETY: These tests pass a unique live Vec of name/protection pairs as context.
        let output = unsafe { &mut *context.cast::<Vec<(String, u32)>>() };
        // SAFETY: The ABI lends the initialized name span for this callback only.
        let key = unsafe { std::slice::from_raw_parts(key, len) };
        output.push((String::from_utf8_lossy(key).into_owned(), protected));
    }

    extern "C" fn collect_value(context: *mut c_void, value: *const u8, len: usize) {
        // SAFETY: Reveal tests lend their exclusive, live Option<String> for this callback.
        let output = unsafe { &mut *context.cast::<Option<String>>() };
        // SAFETY: The selected value is a borrowed, initialized span, even when empty.
        let value = unsafe { std::slice::from_raw_parts(value, len) };
        *output = Some(String::from_utf8_lossy(value).into_owned());
    }

    #[test]
    fn custom_batches_checkpoint_only_complete_changes() -> std::io::Result<()> {
        struct FixtureSession(u64);
        impl Drop for FixtureSession {
            fn drop(&mut self) {
                crate::commonsafe_lock(self.0);
            }
        }

        let mut vault = super::super::create("Synthetic custom batch")?;
        let id = {
            let mut root = vault.db.root_mut();
            let mut entry = root.add_entry();
            entry.set_unprotected(fields::TITLE, "Fixture title");
            entry.set_protected("Reference", "fixture original");
            entry.id()
        };
        let key = id.uuid().into_bytes();
        let session = FixtureSession(
            crate::register_session(vault)
                .ok_or_else(|| std::io::Error::other("Register synthetic custom batch fixture"))?,
        );
        let commit = |edits: &[CustomEdit]| {
            // SAFETY: The UUID and initialized descriptors remain readable for the call.
            // The descriptors point to static fictional strings.
            unsafe { apply(session.0, key.as_ptr(), edits.as_ptr(), edits.len()) }
        };
        let current_revision =
            || crate::with_session_result(session.0, |vault| vault.app_owned_revision);
        let before = current_revision()
            .ok_or_else(|| std::io::Error::other("Read original custom batch revision"))?;

        assert_eq!(
            commit(&[
                operation(3, 0, "Reference", "Working"),
                operation(3, 0, "Working", "Reference"),
            ]),
            0
        );
        assert_eq!(current_revision(), Some(before));
        assert_eq!(
            commit(&[
                operation(3, 0, "Reference", "Working"),
                operation(1, 0, "working", "fixture duplicate"),
            ]),
            1
        );
        assert_eq!(current_revision(), Some(before));
        assert!(crate::with_session_result(session.0, |vault| {
            let entry = vault.live_entry(id)?;
            assert_eq!(entry.get("Reference"), Some("fixture original"));
            assert_eq!(entry.get("Working"), None);
            assert!(entry.historical(0).is_none());
            Some(())
        })
        .is_some());

        assert_eq!(
            commit(&[
                operation(3, 0, "Reference", "Working"),
                operation(2, 0, "Working", "fixture intermediate"),
                operation(3, 0, "Working", "Final"),
                operation(2, 1, "Final", "fixture replacement"),
                operation(1, 0, "Reference", "fixture fresh"),
                operation(3, 0, "Final", "final"),
                operation(3, 0, "final", "final"),
            ]),
            0
        );
        assert_eq!(current_revision(), before.checked_add(1));
        assert!(crate::with_session_result(session.0, |vault| {
            let entry = vault.live_entry(id)?;
            assert_eq!(entry.get_title(), Some("Fixture title"));
            assert_eq!(entry.get("Reference"), Some("fixture fresh"));
            assert!(!entry.fields.get("Reference")?.is_protected());
            assert_eq!(entry.get("Working"), None);
            assert_eq!(entry.get("Final"), None);
            assert_eq!(entry.get("final"), Some("fixture replacement"));
            assert!(entry.fields.get("final")?.is_protected());
            let previous = entry.historical(0)?;
            assert_eq!(previous.get("Reference"), Some("fixture original"));
            assert!(previous.fields.get("Reference")?.is_protected());
            assert_eq!(previous.get("final"), None);
            assert!(entry.historical(1).is_none());
            Some(())
        })
        .is_some());
        Ok(())
    }

    #[cfg(feature = "windows-created-draft")]
    #[test]
    fn draft_passkey_fields_never_visit_generic_callbacks() -> std::io::Result<()> {
        use crate::created_draft::*;
        let password = b"Fictional passkey draft test";
        // SAFETY: The test password is a static slice borrowed only for creation.
        let editor = unsafe { commonsafe_draft_create(password.as_ptr(), password.len()) };
        assert!(!editor.is_null());
        // SAFETY: The non-null result is the unique Box from draft_create; Drop locks the draft.
        let editor = unsafe { Box::from_raw(editor) };
        let handle = commonsafe_draft_session(&editor);
        let key = "KPEX_PASSKEY_FUTURE_OPTION";
        let id = with_session_result(handle, |vault| {
            let mut root = vault.db.root_mut();
            let mut entry = root.add_entry();
            entry.set_protected(key, "fictional opaque marker");
            entry.set_unprotected("Ordinary field", "test control");
            Some(entry.id().uuid().into_bytes())
        })
        .ok_or_else(|| std::io::Error::other("Read synthetic draft fixture entry"))?;
        let mut seen: Vec<(String, u32)> = Vec::new();
        assert_eq!(
            // SAFETY: The editor and UUID are live; collect_name receives exclusive vector storage.
            unsafe {
                commonsafe_draft_custom_visit(
                    &editor,
                    id.as_ptr(),
                    std::ptr::from_mut(&mut seen).cast(),
                    Some(collect_name),
                )
            },
            0
        );
        assert_eq!(seen, [("Ordinary field".into(), 0)]);
        let mut value: Option<String> = None;
        assert_eq!(
            // SAFETY: The editor, UUID and key are live; the callback context is a distinct Option.
            unsafe {
                commonsafe_draft_custom_reveal(
                    &editor,
                    id.as_ptr(),
                    key.as_ptr(),
                    key.len(),
                    std::ptr::from_mut(&mut value).cast(),
                    Some(collect_value),
                )
            },
            1
        );
        assert!(value.is_none());
        let edit = operation(4, 0, key, "");
        assert_eq!(
            // SAFETY: The aligned edit points to the static selector; editor and UUID are live.
            unsafe { commonsafe_draft_custom_apply(&editor, id.as_ptr(), &edit, 1) },
            1
        );
        Ok(())
    }

    #[test]
    fn custom_batches_validate_limits_before_emitting_or_mutating() -> std::io::Result<()> {
        let vault = super::super::create("Synthetic custom limits")?;
        let handle = crate::register_session(vault)
            .ok_or_else(|| std::io::Error::other("Register synthetic custom-field fixture"))?;
        assert_eq!(super::super::add(handle, "Synthetic selected entry"), 0);
        let Some(id) = crate::with_session_result(handle, |vault| {
            Some(vault.db.iter_all_entries().next()?.id())
        }) else {
            crate::commonsafe_lock(handle);
            return Err(std::io::Error::other(
                "Read synthetic custom-field fixture entry",
            ));
        };
        let key = id.uuid().into_bytes();
        let commit = |edits: &[CustomEdit]| {
            // SAFETY: Test edits point into their still-live fixture strings. The copied UUID
            // and the initialized edit slice are immutable for the synchronous call.
            unsafe { apply(handle, key.as_ptr(), edits.as_ptr(), edits.len()) }
        };
        let names = (0..MAX_FIELDS)
            .map(|index| format!("Field {index:02}"))
            .collect::<Vec<_>>();
        let edits = names
            .iter()
            .map(|key| operation(1, 0, key, ""))
            .collect::<Vec<_>>();
        assert_eq!(commit(&edits), 1);
        for chunk in edits.chunks(MAX_EDITS) {
            assert_eq!(commit(chunk), 0);
        }
        assert_eq!(commit(&[operation(1, 0, "Too many", "")]), 1);
        assert_eq!(commit(&[operation(2, 0, "Field 00", &"a".repeat(4097))]), 1);
        assert_eq!(commit(&[operation(2, 2, "Field 00", "")]), 1);
        let invalid = CustomEdit {
            argument: b"\xFF".as_ptr(),
            argument_len: 1,
            ..operation(2, 1, "Field 00", "")
        };
        assert_eq!(commit(&[operation(4, 0, "Field 01", ""), invalid]), 1);
        let mut listed: Vec<(String, u32)> = Vec::new();
        let context = (&mut listed as *mut Vec<(String, u32)>).cast();
        assert_eq!(
            // SAFETY: The UUID is a live byte array and context lends the unique list to collect_name.
            unsafe { visit(handle, key.as_ptr(), context, Some(collect_name)) },
            0
        );
        assert_eq!(listed.len(), MAX_FIELDS);
        assert_eq!(
            listed.get(1).map(|(name, state)| (name.as_str(), *state)),
            Some(("Field 01", 0))
        );

        // Simulate an authored file that predates this metadata budget. The
        // visitor must reject the complete list rather than stream a partial one.
        assert_eq!(
            crate::with_session(handle, |vault| {
                vault
                    .db
                    .entry_mut(id)?
                    .set_unprotected("Overflow", "synthetic");
                Some(())
            }),
            0
        );
        listed.clear();
        let context = (&mut listed as *mut Vec<(String, u32)>).cast();
        assert_eq!(
            // SAFETY: The UUID is a live byte array and context lends the unique list to collect_name.
            unsafe { visit(handle, key.as_ptr(), context, Some(collect_name)) },
            1
        );
        assert!(listed.is_empty());
        crate::commonsafe_lock(handle);
        Ok(())
    }

    #[cfg(feature = "windows-created-draft")]
    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn draft_custom_crud_roundtrips_with_untouched_rich_data() -> std::io::Result<()> {
        use crate::created_draft::*;
        use keepass::db::{GroupId, Times};
        let password = b"Synthetic app-owned customs";
        // SAFETY: The test password is a static slice borrowed only for creation.
        let editor = unsafe { commonsafe_draft_create(password.as_ptr(), password.len()) };
        assert!(!editor.is_null());
        // SAFETY: The successful creation transfers this uniquely owned Box.
        let editor = unsafe { Box::from_raw(editor) };
        let handle = commonsafe_draft_session(&editor);
        let expected_group = GroupId::from_uuid(Uuid::from_u128(200));
        let id = crate::with_session_result(handle, |vault| {
            let mut root = vault.db.root_mut();
            let mut group = root.add_group_with_id(expected_group).ok()?;
            group.name = "Synthetic group".into();
            group.tags.push("keep-tag".into());
            let mut entry = group.add_entry();
            entry.set_unprotected(fields::TITLE, "Synthetic credential");
            entry.set_protected(fields::NOTES, "retain\nnotes");
            entry.times.expires = Some(true);
            entry.times.expiry = Times::epoch();
            let past = (*entry).clone();
            entry
                .history
                .get_or_insert_with(Default::default)
                .add_entry(past);
            Some(entry.id())
        })
        .ok_or_else(|| std::io::Error::other("Seed draft custom fixture entry"))?;
        let key = id.uuid().into_bytes();
        let commit = |editor: &DraftEditor, edits: &[CustomEdit]| {
            // SAFETY: This call borrows the editor, copied UUID and an aligned slice. Every span
            // in the slice points to a string retained by the calling fixture.
            unsafe {
                commonsafe_draft_custom_apply(editor, key.as_ptr(), edits.as_ptr(), edits.len())
            }
        };
        let list = |editor: &DraftEditor, id: &[u8; 16]| {
            let mut listed: Vec<(String, u32)> = Vec::new();
            // SAFETY: The UUID array and editor live through the visit, and collect_name
            // receives the sole borrow of the result vector.
            let status = unsafe {
                commonsafe_draft_custom_visit(
                    editor,
                    id.as_ptr(),
                    (&mut listed as *mut Vec<(String, u32)>).cast(),
                    Some(collect_name),
                )
            };
            (status, listed)
        };
        let fetch = |editor: &DraftEditor, id: &[u8; 16], field: &str| {
            let mut value: Option<String> = None;
            // SAFETY: The record and selector are borrowed for the reveal; collect_value
            // receives distinct, exclusively borrowed Option storage.
            let status = unsafe {
                commonsafe_draft_custom_reveal(
                    editor,
                    id.as_ptr(),
                    field.as_ptr(),
                    field.len(),
                    (&mut value as *mut Option<String>).cast(),
                    Some(collect_value),
                )
            };
            (status, value)
        };
        let unicode = " Référence 東京 ";
        assert_eq!(
            commit(
                &editor,
                &[
                    operation(1, 0, "Email", "synthetic@example.invalid"),
                    operation(1, 1, unicode, "synthetic protected"),
                    operation(1, 1, "Empty", ""),
                    operation(1, 0, "Remove", "before"),
                ]
            ),
            0
        );
        assert_eq!(
            list(&editor, &key).1,
            [
                (unicode.to_owned(), 1),
                ("Email".into(), 0),
                ("Empty".into(), 1),
                ("Remove".into(), 0),
            ]
        );
        assert_eq!(
            fetch(&editor, &key, unicode),
            (0, Some("synthetic protected".into()))
        );
        assert_eq!(fetch(&editor, &key, "Empty"), (0, Some(String::new())));
        assert_eq!(fetch(&editor, &key, "empty"), (1, None));
        assert_eq!(fetch(&editor, &[0; 16], unicode), (1, None));
        assert_eq!(fetch(&editor, &key, fields::NOTES), (1, None));
        for name in [
            "TITLE",
            "uSeRnAmE",
            "Password",
            "URL",
            "Notes",
            "oTp",
            "TimeOTP-Seed",
            "HmacOtp-Secret",
        ] {
            assert_eq!(commit(&editor, &[operation(1, 1, name, "no")]), 1);
        }
        assert_eq!(commit(&editor, &[operation(1, 0, "EMAIL", "")]), 1);
        assert_eq!(
            commit(
                &editor,
                &[
                    operation(4, 0, "Remove", ""),
                    operation(3, 0, unicode, "eMaIl"),
                ]
            ),
            1
        );
        assert_eq!(fetch(&editor, &key, "Remove"), (0, Some("before".into())));
        assert_eq!(
            fetch(&editor, &key, unicode),
            (0, Some("synthetic protected".into()))
        );
        let old = commonsafe_draft_save(&editor, std::ptr::null_mut(), None);
        assert!(!old.is_null());
        // SAFETY: save returns this distinct owned snapshot on success; no other owner exists.
        let old = unsafe { Box::from_raw(old) };
        assert_eq!(
            commit(
                &editor,
                &[
                    operation(3, 0, unicode, "référence 東京"),
                    operation(3, 0, "Email", "email"),
                    operation(2, 1, "email", "updated@example.invalid"),
                    operation(4, 0, "Remove", ""),
                ]
            ),
            0
        );
        let changed = commonsafe_draft_save(&editor, std::ptr::null_mut(), None);
        assert!(!changed.is_null());
        // SAFETY: save returns this distinct owned snapshot on success; no other owner exists.
        let changed = unsafe { Box::from_raw(changed) };
        crate::commonsafe_lock(handle);
        assert_eq!(list(&editor, &key), (1, vec![]));
        assert_eq!(fetch(&editor, &key, "email"), (1, None));
        assert_eq!(commit(&editor, &[operation(4, 0, "email", "")]), 1);
        drop(editor);
        let open = |snapshot: &DraftSnapshot| {
            // SAFETY: The owned snapshot and static password are borrowed only for open.
            let reopened = unsafe {
                commonsafe_draft_open(
                    snapshot,
                    password.as_ptr(),
                    password.len(),
                    std::ptr::null_mut(),
                    None,
                )
            };
            assert!(!reopened.is_null());
            // SAFETY: open transfers a new allocation. This Box is its only owner.
            unsafe { Box::from_raw(reopened) }
        };
        let older = open(&old);
        let reopened = open(&changed);
        assert_eq!(
            fetch(&older, &key, unicode),
            (0, Some("synthetic protected".into()))
        );
        assert_eq!(fetch(&older, &key, "Remove"), (0, Some("before".into())));
        assert_eq!(fetch(&reopened, &key, "Remove"), (1, None));
        assert_eq!(fetch(&reopened, &key, "Empty"), (0, Some(String::new())));
        assert_eq!(
            fetch(&reopened, &key, "référence 東京"),
            (0, Some("synthetic protected".into()))
        );
        assert_eq!(
            list(&reopened, &key).1,
            [
                ("Empty".into(), 1),
                ("email".into(), 1),
                ("référence 東京".into(), 1)
            ]
        );
        assert_eq!(
            fetch(&reopened, &key, "email"),
            (0, Some("updated@example.invalid".into()))
        );
        let reopened_handle = commonsafe_draft_session(&reopened);
        assert!(crate::with_session_result(reopened_handle, |vault| {
            let entry = vault.db.entry(id)?;
            assert_eq!(entry.parent().id(), expected_group);
            assert_eq!(entry.parent().tags, ["keep-tag"]);
            assert_eq!(entry.get(fields::NOTES), Some("retain\nnotes"));
            assert!(entry.fields.get(fields::NOTES)?.is_protected());
            assert_eq!(entry.times.expires, Some(true));
            assert_eq!(entry.times.expiry, Times::epoch());
            assert_eq!(entry.history.as_ref()?.get_entries().len(), 3);
            assert_eq!(
                entry.historical(0)?.get("Email"),
                Some("synthetic@example.invalid")
            );
            assert!(entry.historical(0)?.fields.get(unicode)?.is_protected());
            assert_eq!(entry.historical(1)?.get("Empty"), None);
            Some(())
        })
        .is_some());
        assert_eq!(
            crate::with_session(reopened_handle, |vault| {
                vault
                    .db
                    .entry_mut(id)?
                    .add_attachment("fixture.bin", Value::protected(vec![0, 1, 255]));
                Some(())
            }),
            0
        );
        let attached = commonsafe_draft_save(&reopened, std::ptr::null_mut(), None);
        assert!(!attached.is_null());
        // SAFETY: save returns this distinct owned snapshot on success; no other owner exists.
        let attached = unsafe { Box::from_raw(attached) };
        let with_attachment = open(&attached);
        let with_attachment_handle = commonsafe_draft_session(&with_attachment);
        assert!(crate::with_session_result(with_attachment_handle, |vault| {
            let entry = vault.db.entry(id)?;
            let file = entry.attachment_by_name("fixture.bin")?;
            assert_eq!(file.data.get().as_slice(), &[0, 1, 255]);
            assert!(file.data.is_protected());
            assert_eq!(file.entries(false).count(), 1);
            Some(())
        })
        .is_some());
        assert_eq!(fetch(&older, &key, "Remove"), (0, Some("before".into())));
        Ok(())
    }
}
