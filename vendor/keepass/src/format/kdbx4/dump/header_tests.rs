use std::convert::TryInto;

use super::*;
use crate::format::kdbx4::{parse_kdbx4, parse_kdbx41_for_write, HEADER_COMMENT};

fn fixture() -> (Database, DatabaseKey) {
    let mut db = Database::new();
    db.config.kdf_config = crate::config::KdfConfig::Aes { rounds: 10 };
    let mut public = VariantDictionary::new();
    public.set("Synthetic public option", true);
    public.set("Public label", "Example".to_owned());
    db.config.public_custom_data = Some(public);
    db.root_mut().add_entry().edit(|entry| {
        entry.set_unprotected("Title", "Header profile fixture");
        entry.set_protected("Password", "synthetic-password");
        entry.add_attachment("protected.dat", Value::protected(vec![1, 2, 3]));
        entry.add_attachment("plain.dat", Value::unprotected(vec![4, 5]));
        entry.snapshot_history().unwrap();
        assert!(entry.rename_attachment("protected.dat", "current.dat"));
    });
    let key = DatabaseKey::new().with_password("synthetic-header-test");
    (db, key)
}

fn edit_field(header: &mut Vec<u8>, offset: usize, kind: u8, edit: impl FnOnce(&[u8]) -> Vec<u8>) {
    let mut offset = offset;
    loop {
        let length = u32::from_le_bytes(header[offset + 1..offset + 5].try_into().unwrap());
        let end = offset + 5 + length as usize;
        if header[offset] == kind {
            let replacement = edit(&header[offset + 5..end]);
            let mut field = vec![kind];
            field.write_with_len(&replacement).unwrap();
            header.splice(offset..end, field);
            return;
        }
        assert_ne!(header[offset], HEADER_END);
        offset = end;
    }
}

fn insert_before_end(header: &mut Vec<u8>, kind: u8, value: &[u8]) {
    let mut field = vec![kind];
    field.write_with_len(value).unwrap();
    let end = header.len() - 5;
    header.splice(end..end, field);
}

fn refused(name: &str, edits: (fn(&mut Vec<u8>), fn(&mut Vec<u8>))) {
    let (db, key) = fixture();
    let mut bytes = Vec::new();
    dump_with_headers(&db, &key, &mut bytes, Some((&edits.0, &edits.1))).unwrap();
    let original = bytes.clone();
    assert!(parse_kdbx4(&bytes, &key).is_ok(), "{}: read-only", name);
    assert!(
        matches!(
            parse_kdbx41_for_write(&bytes, &key, &mut || false),
            Err(crate::db::DatabaseOpenError::Io(error))
                if error.to_string() == "Authenticated KDBX header is outside the lossless write profile"
        ),
        "{}: writable",
        name
    );
    assert!(bytes == original, "{}: original bytes", name);
}

#[test]
fn header_profile_rejects_lossy_outer_entries() {
    refused(
        "discarded comment",
        (
            |header| insert_before_end(header, HEADER_COMMENT, b"example"),
            |_| {},
        ),
    );
    refused(
        "duplicate compression",
        (
            |header| {
                let compression = crate::config::CompressionConfig::GZip.dump();
                insert_before_end(header, HEADER_COMPRESSION_ID, &compression);
            },
            |_| {},
        ),
    );
    refused(
        "invalid outer terminator",
        (
            |header| {
                edit_field(
                    header,
                    DatabaseVersion::get_version_header_size(),
                    HEADER_END,
                    |_| vec![1],
                );
            },
            |_| {},
        ),
    );
}

#[test]
fn header_profile_rejects_lossy_inner_entries() {
    refused(
        "reserved attachment bit",
        (
            |_| {},
            |header| {
                edit_field(header, 0, INNER_HEADER_BINARY_ATTACHMENTS, |data| {
                    let mut data = data.to_vec();
                    data[0] |= 0x02;
                    data
                });
            },
        ),
    );
    refused(
        "duplicate inner cipher ID",
        (
            |_| {},
            |header| {
                let cipher = crate::config::InnerCipherConfig::ChaCha20
                    .dump()
                    .to_le_bytes();
                insert_before_end(header, INNER_HEADER_RANDOM_STREAM_ID, &cipher);
            },
        ),
    );
    refused(
        "invalid inner terminator",
        (
            |_| {},
            |header| {
                edit_field(header, 0, INNER_HEADER_END, |_| vec![1]);
            },
        ),
    );
}

#[test]
fn header_profile_rejects_lossy_dictionaries() {
    refused(
        "unmodeled KDF parameter",
        (
            |header| {
                edit_field(
                    header,
                    DatabaseVersion::get_version_header_size(),
                    HEADER_KDF_PARAMS,
                    |data| {
                        let mut params = VariantDictionary::parse(data).unwrap();
                        params.set("Extra synthetic parameter", true);
                        let mut bytes = Vec::new();
                        params.dump(&mut bytes).unwrap();
                        bytes
                    },
                );
            },
            |_| {},
        ),
    );
    refused(
        "dictionary trailing byte",
        (
            |header| {
                edit_field(
                    header,
                    DatabaseVersion::get_version_header_size(),
                    HEADER_PUBLIC_CUSTOM_DATA,
                    |data| {
                        let mut bytes = data.to_vec();
                        bytes.push(0);
                        bytes
                    },
                );
            },
            |_| {},
        ),
    );
    for (name, dictionary) in [
        (
            "lossy key UTF-8",
            &[0, 1, 8, 1, 0, 0, 0, 255, 1, 0, 0, 0, 1, 0][..],
        ),
        (
            "lossy string UTF-8",
            &[0, 1, 24, 1, 0, 0, 0, b'X', 1, 0, 0, 0, 255, 0][..],
        ),
        (
            "noncanonical boolean",
            &[0, 1, 8, 1, 0, 0, 0, b'X', 1, 0, 0, 0, 2, 0][..],
        ),
    ] {
        let (db, key) = fixture();
        let mut bytes = Vec::new();
        // The inputs here contain harmless fixed dictionary data.
        let edit_outer = |header: &mut Vec<u8>| {
            edit_field(
                header,
                DatabaseVersion::get_version_header_size(),
                HEADER_PUBLIC_CUSTOM_DATA,
                |_| dictionary.to_vec(),
            );
        };
        dump_with_headers(&db, &key, &mut bytes, Some((&edit_outer, &|_| {}))).unwrap();
        assert!(parse_kdbx4(&bytes, &key).is_ok(), "{}", name);
        assert!(
            parse_kdbx41_for_write(&bytes, &key, &mut || false).is_err(),
            "{}",
            name
        );
    }
}

#[test]
fn header_profile_roundtrips_known_fields_and_attachment_protection() {
    let (db, key) = fixture();
    let mut bytes = Vec::new();
    dump_kdbx4(&db, &key, &mut bytes).unwrap();
    let original = bytes.clone();
    let model = parse_kdbx41_for_write(&bytes, &key, &mut || false).unwrap();
    assert!(model == db);
    assert!(model.validate_kdbx4_attachment_graph().is_some());
    let root = model.root();
    let entry = root.entry_by_name("Header profile fixture").unwrap();
    let current = entry.attachment_by_name("current.dat").unwrap();
    let historical = entry.historical(0).unwrap();
    let earlier = historical.attachment_by_name("protected.dat").unwrap();
    let plain = entry.attachment_by_name("plain.dat").unwrap();
    assert!(current.id() == earlier.id());
    assert!(earlier.is_protected() && earlier.get() == &[1, 2, 3]);
    assert!(!plain.is_protected() && plain.get() == &[4, 5]);
    let mut rewritten = Vec::new();
    dump_kdbx4(&model, &key, &mut rewritten).unwrap();
    assert!(rewritten != original);
    assert!(parse_kdbx41_for_write(&rewritten, &key, &mut || false).unwrap() == model);
    assert!(bytes == original);

    let mut standard = Vec::new();
    let terminator = |header: &mut Vec<u8>| {
        edit_field(
            header,
            DatabaseVersion::get_version_header_size(),
            HEADER_END,
            |_| b"\r\n\r\n".to_vec(),
        );
    };
    dump_with_headers(&db, &key, &mut standard, Some((&terminator, &|_| {}))).unwrap();
    assert!(parse_kdbx41_for_write(&standard, &key, &mut || false).unwrap() == model);
}

#[test]
fn header_profile_refuses_unsupported_inner_seed_lengths() {
    use crate::config::InnerCipherConfig;

    let mut db = Database::new();
    db.config.kdf_config = crate::config::KdfConfig::Aes { rounds: 10 };
    db.root_mut()
        .add_entry()
        .edit(|entry| entry.set_unprotected("Title", "Synthetic seed test"));
    let key = DatabaseKey::new().with_password("synthetic-header-test");

    for (cipher, lengths) in [
        (InnerCipherConfig::ChaCha20, &[0, 31, 33, 63, 65][..]),
        (InnerCipherConfig::Salsa20, &[64][..]),
        (InnerCipherConfig::Plain, &[32][..]),
    ] {
        db.config.inner_cipher_config = cipher;
        for &len in lengths {
            // Build an authenticated fixture with only unprotected XML so the
            // compatibility decision depends on the header length alone.
            let invalid = |header: &mut Vec<u8>| {
                edit_field(header, 0, INNER_HEADER_RANDOM_STREAM_KEY, |_| vec![0; len]);
            };
            let mut bytes = Vec::new();
            dump_with_headers(&db, &key, &mut bytes, Some((&|_| {}, &invalid))).unwrap();
            let original = bytes.clone();
            assert!(parse_kdbx4(&bytes, &key).unwrap() == db);
            assert!(matches!(
                parse_kdbx41_for_write(&bytes, &key, &mut || false),
                Err(crate::db::DatabaseOpenError::Io(error))
                    if error.to_string() == "Authenticated KDBX header is outside the lossless write profile"
            ));
            assert!(bytes == original);
        }
    }
}
