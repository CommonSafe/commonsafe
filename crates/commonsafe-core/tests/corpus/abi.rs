use super::{details, edit, generate, reveal, save, visit_entries};
use commonsafe_core::{commonsafe_can_edit, commonsafe_lock, commonsafe_open, EntryField};

#[path = "fixtures.rs"]
mod fixtures;
use fixtures::*;

const GROUP_PATH: &str = "Compatibility / Équipe / 深い";

fn open(bytes: &[u8], master: &str) -> (i32, u64) {
    let mut handle = 99;
    // SAFETY: The corpus ciphertext and master are live initialized slices through open; handle
    // is separate aligned exclusive stack storage.
    let status = unsafe {
        commonsafe_open(
            bytes.as_ptr(),
            bytes.len(),
            master.as_ptr(),
            master.len(),
            &mut handle,
        )
    };
    (status, handle)
}

#[test]
fn arbitrary_kdbx4_inputs_browse_and_stay_read_only() {
    for &(name, bytes) in MATRIX.iter().chain(&[
        ("4.0-aes-aes", V4_0),
        ("4.1-unknown-xml", UNKNOWN),
        ("4.1-namespaced-xml", NAMESPACED),
    ]) {
        let (status, handle) = open(bytes, MASTER);
        assert_eq!(status, 0, "{name}");
        assert_ne!(handle, 0, "{name}");
        assert_eq!(commonsafe_can_edit(handle), 0, "{name}");

        let first = TARGET.to_be_bytes();
        let second = 12_u128.to_be_bytes();
        let mut expected = vec![
            (first, GROUP_PATH.into(), TITLE.into()),
            (second, GROUP_PATH.into(), TITLE.into()),
        ];
        expected.sort();
        let (status, mut rows) = visit_entries(handle, "cAFÉ & 雪".as_bytes());
        rows.sort();
        assert_eq!((status, rows), (0, expected), "{name}");
        assert_eq!(
            details(handle, &first),
            (
                0,
                vec![(
                    " first <user> ".into(),
                    "https://fixture.example/?a=1&b=2".into()
                )]
            ),
            "{name}"
        );
        assert_eq!(
            details(handle, &second),
            (0, vec![(String::new(), String::new())]),
            "{name}"
        );
        assert_eq!(
            reveal(handle, &first),
            (0, vec![" original 🔑 ".into()]),
            "{name}"
        );
        assert_eq!(
            reveal(handle, &second),
            (0, vec!["界".repeat(2048)]),
            "{name}"
        );
        assert_eq!(
            reveal(handle, &13_u128.to_be_bytes()),
            (0, vec![String::new()]),
            "{name}"
        );
        assert_eq!(
            edit(handle, &first, EntryField::Password, EDITED.as_bytes()),
            1,
            "{name}"
        );
        assert_eq!(save(handle), (1, vec![]), "{name}");
        assert_eq!(generate(handle, 24), (1, vec![]), "{name}");
        assert_eq!(
            reveal(handle, &first),
            (0, vec![" original 🔑 ".into()]),
            "{name}"
        );
        commonsafe_lock(handle);
        assert_eq!(visit_entries(handle, b""), (1, vec![]), "{name}");
    }
}

#[test]
fn unsupported_and_damaged_inputs_create_no_session() -> std::io::Result<()> {
    assert_eq!(open(LEGACY, MASTER), (1, 0), "authentic KDBX 3.1");
    assert_eq!(
        open(DUPLICATE_UUID, MASTER),
        (1, 0),
        "duplicate current UUID"
    );
    assert_eq!(
        open(UNKNOWN_GROUP_CHILD, MASTER),
        (1, 0),
        "unknown group child"
    );

    for &(name, bytes) in MATRIX {
        assert_eq!(open(bytes, "different synthetic key"), (1, 0), "{name}");
        let last = bytes
            .len()
            .checked_sub(1)
            .ok_or_else(|| std::io::Error::other("Synthetic corpus fixture is empty"))?;
        for length in [0, 11, 12, bytes.len() / 2, last] {
            let prefix = bytes
                .get(..length)
                .ok_or_else(|| std::io::Error::other("Synthetic corpus fixture is too short"))?;
            assert_eq!(open(prefix, MASTER), (1, 0), "{name} truncated to {length}");
        }
        let mut damaged = bytes.to_vec();
        let midpoint = damaged.get_mut(bytes.len() / 2).ok_or_else(|| {
            std::io::Error::other("Synthetic corpus fixture midpoint unavailable")
        })?;
        *midpoint ^= 1;
        assert_eq!(open(&damaged, MASTER), (1, 0), "{name} damaged payload");
        let first = damaged.first_mut().ok_or_else(|| {
            std::io::Error::other("Synthetic corpus fixture first byte unavailable")
        })?;
        *first ^= 1;
        assert_eq!(open(&damaged, MASTER), (1, 0), "{name} incorrect signature");
    }
    Ok(())
}
