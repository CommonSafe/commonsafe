use commonsafe_core::{
    commonsafe_can_edit, commonsafe_lock, commonsafe_open, commonsafe_totp,
    commonsafe_visit_entries,
};
use std::{ffi::c_void, ptr, slice};

const FIXTURE: &[u8] = include_bytes!("../../../fixtures/totp.kdbx");

#[derive(Default)]
struct Entries {
    configured: [u8; 16],
    absent: [u8; 16],
}

extern "C" fn entry(
    context: *mut c_void,
    id: *const u8,
    _path: *const u8,
    _path_len: usize,
    title: *const u8,
    title_len: usize,
) {
    // SAFETY: The test passes its live exclusive Entries stack context through the synchronous
    // entry visitor.
    let entries = unsafe { &mut *context.cast::<Entries>() };
    // SAFETY: The entry visitor supplies title_len initialized readable bytes during this
    // callback; the test only inspects the span synchronously.
    let title = unsafe { slice::from_raw_parts(title, title_len) };
    match title {
        // SAFETY: The visitor supplies one initialized 16-byte entry UUID, copied while its
        // borrow is valid.
        b"Authenticator" => entries.configured = unsafe { id.cast::<[u8; 16]>().read() },
        // SAFETY: The visitor supplies one initialized 16-byte entry UUID, copied while its
        // borrow is valid.
        b"Without authenticator" => entries.absent = unsafe { id.cast::<[u8; 16]>().read() },
        _ => {}
    }
}

#[derive(Default, Debug, PartialEq)]
struct Code {
    digits: Vec<u8>,
    expires: u64,
}

extern "C" fn receive(context: *mut c_void, digits: *const u8, len: usize, expires: u64) {
    // SAFETY: The caller passes a live exclusive Code stack context for the synchronous callback.
    let code = unsafe { &mut *context.cast::<Code>() };
    // SAFETY: The TOTP visitor supplies len initialized digit bytes through the callback; they
    // are copied before return.
    code.digits = unsafe { slice::from_raw_parts(digits, len) }.to_vec();
    code.expires = expires;
}

#[test]
fn read_only_abi_selects_current_entry_at_window_boundary_and_rejects_stale_session() {
    fn open() -> u64 {
        let password = b"commonsafe-test";
        let mut handle = 0;
        assert_eq!(
            // SAFETY: The static fixture/password bytes are readable for their exact lengths and
            // handle is separate aligned exclusive stack output.
            unsafe {
                commonsafe_open(
                    FIXTURE.as_ptr(),
                    FIXTURE.len(),
                    password.as_ptr(),
                    password.len(),
                    &mut handle,
                )
            },
            0
        );
        handle
    }

    let session = open();
    assert_eq!(commonsafe_can_edit(session), 0);
    let mut entries = Entries::default();
    assert_eq!(
        // SAFETY: The null query has zero length, and entries is a separate exclusive live
        // context for the synchronous visitor.
        unsafe {
            commonsafe_visit_entries(
                session,
                ptr::null(),
                0,
                ptr::from_mut(&mut entries).cast(),
                Some(entry),
            )
        },
        0
    );
    assert_ne!(entries.configured, entries.absent);

    let read = |session, id: *const u8, time| {
        let mut output = Code::default();
        // SAFETY: Every ID passed by the test is either a live 16-byte UUID (including absent
        // entry) or null for the checked refusal, and output is a live exclusive synchronous
        // callback context.
        let status = unsafe {
            commonsafe_totp(
                session,
                id,
                time,
                ptr::from_mut(&mut output).cast(),
                Some(receive),
            )
        };
        (status, output)
    };
    let selected = entries.configured.as_ptr();
    assert_eq!(
        read(session, selected, 59),
        (
            0,
            Code {
                digits: b"94287082".to_vec(),
                expires: 60
            }
        )
    );
    assert_eq!(
        read(session, selected, 60),
        (
            0,
            Code {
                digits: b"37359152".to_vec(),
                expires: 90
            }
        )
    );
    assert_eq!(
        read(session, entries.absent.as_ptr(), 59),
        (2, Code::default())
    );
    assert_eq!(read(session, [0; 16].as_ptr(), 59), (1, Code::default()));
    assert_eq!(read(session, ptr::null(), 59), (1, Code::default()));
    assert_eq!(read(session, selected, u64::MAX), (3, Code::default()));
    assert_eq!(
        // SAFETY: The selected UUID remains live; a missing visitor is rejected before callback
        // use, with no context dereference.
        unsafe { commonsafe_totp(session, selected, 59, ptr::null_mut(), None) },
        1
    );
    commonsafe_lock(session);
    let reopened = open();
    assert_ne!(session, reopened);
    assert_eq!(read(session, selected, 59), (1, Code::default()));
    assert_eq!(read(reopened, selected, 59).0, 0);
    commonsafe_lock(reopened);
}
