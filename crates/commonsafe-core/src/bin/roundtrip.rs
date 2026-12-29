//! Edit a synthetic fixture through the native ABI and exclusively create an output.
use commonsafe_core::{
    commonsafe_edit_entry, commonsafe_lock, commonsafe_open, commonsafe_save,
    commonsafe_visit_entries, EntryField, DUPLICATES_FIXTURE, FIXTURE,
};
use std::{error::Error, ffi::c_void, fs::File, io::Write, ptr, slice};

extern "C" fn collect_id(
    context: *mut c_void,
    id: *const u8,
    _: *const u8,
    _: usize,
    _: *const u8,
    _: usize,
) {
    // SAFETY: The synchronous entry visitor supplies an initialized 16-byte UUID, and snapshot
    // passes its exclusive live Vec context. Only copied ID bytes are retained.
    unsafe { &mut *context.cast::<Vec<[u8; 16]>>() }.push(unsafe { id.cast::<[u8; 16]>().read() });
}

extern "C" fn collect_snapshot(context: *mut c_void, bytes: *const u8, len: usize) {
    // SAFETY: The synchronous save visitor context is a live exclusive Vec<u8> stack borrow from
    // snapshot.
    unsafe { &mut *context.cast::<Vec<u8>>() }
        // SAFETY: The visitor supplies a live initialized byte span for exactly len, which is
        // copied during this callback.
        .extend_from_slice(unsafe { slice::from_raw_parts(bytes, len) });
}

fn snapshot(session: u64, edits: &[(EntryField, &str)]) -> Result<Vec<u8>, &'static str> {
    let mut ids: Vec<[u8; 16]> = Vec::new();
    // SAFETY: The null query is paired with zero length; ids is an exclusive live Vec context for
    // the synchronous copying visitor.
    let status = unsafe {
        commonsafe_visit_entries(
            session,
            ptr::null(),
            0,
            ptr::from_mut(&mut ids).cast(),
            Some(collect_id),
        )
    };
    if status != 0 {
        return Err("entry lookup failed");
    }
    let id = ids.first().ok_or("fixture has no entries")?;
    for &(field, value) in edits {
        // SAFETY: The selected UUID and edit value are live initialized immutable byte spans
        // through this synchronous call.
        if unsafe {
            commonsafe_edit_entry(
                session,
                id.as_ptr(),
                field as u32,
                value.as_ptr(),
                value.len(),
            )
        } != 0
        {
            return Err("edit failed");
        }
    }
    let mut bytes: Vec<u8> = Vec::new();
    if commonsafe_save(
        session,
        ptr::from_mut(&mut bytes).cast(),
        Some(collect_snapshot),
    ) != 0
    {
        return Err("save failed");
    }
    Ok(bytes)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = args
        .next()
        .ok_or("usage: roundtrip NEW_OUTPUT.kdbx [duplicates]")?;
    let (fixture, edits): (&[u8], &[(EntryField, &str)]) = match args.next().as_deref() {
        None => (FIXTURE, &[(EntryField::Password, "synthetic-after")]),
        Some(mode) if mode == "duplicates" && args.next().is_none() => (
            DUPLICATES_FIXTURE,
            &[
                (EntryField::Title, "Café & <login>"),
                (EntryField::Username, "édité & <user>"),
                (EntryField::Url, "https://edited.example/?a=1&b=2"),
            ],
        ),
        _ => return Err("usage: roundtrip NEW_OUTPUT.kdbx [duplicates]".into()),
    };
    let master = b"commonsafe-test";
    let mut session = 0;
    // SAFETY: Embedded fixture and master literal remain live for their exact byte lengths;
    // session is separate aligned exclusive output.
    if unsafe {
        commonsafe_open(
            fixture.as_ptr(),
            fixture.len(),
            master.as_ptr(),
            master.len(),
            &mut session,
        )
    } != 0
    {
        return Err("fixture open failed".into());
    }
    let bytes = snapshot(session, edits);
    commonsafe_lock(session);
    let bytes = bytes?;
    let mut file = File::create_new(output)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
}
