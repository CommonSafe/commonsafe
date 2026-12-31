#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::wire::WireCause;
use super::*;
use data_encoding::BASE64;
use std::{fs, path::PathBuf};

const PASSWORD: &str = "Fictional Authenticator fixture password only";
const PART_0: &str = include_str!("../../../fixtures/authenticator-migration/batch-0.txt");
const PART_1: &str = include_str!("../../../fixtures/authenticator-migration/batch-1.txt");
const COMMON_LABEL: &str = "Fictional Café: 0008/a?b";

fn put(bytes: &mut Vec<u8>, mut number: u64) {
    while number >= 128 {
        let [low, ..] = number.to_le_bytes();
        bytes.push(low | 0x80);
        number >>= 7;
    }
    let [low, ..] = number.to_le_bytes();
    bytes.push(low);
}

fn number(bytes: &mut Vec<u8>, field: u64, value: u64) {
    put(bytes, field << 3);
    put(bytes, value);
}

fn data(bytes: &mut Vec<u8>, field: u64, value: &[u8]) {
    put(bytes, field << 3 | 2);
    put(bytes, value.len() as u64);
    bytes.extend_from_slice(value);
}

fn sample(seed: &[u8], label: &[u8], algorithm: u64, digits: u64, kind: u64) -> Vec<u8> {
    let mut row = Vec::new();
    data(&mut row, 1, seed);
    data(&mut row, 2, label);
    number(&mut row, 4, algorithm);
    number(&mut row, 5, digits);
    number(&mut row, 6, kind);
    row
}

fn payload(rows: &[&[u8]], version: u64, count: u64, index: u64, id: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    for row in rows {
        data(&mut bytes, 1, row);
    }
    number(&mut bytes, 2, version);
    number(&mut bytes, 3, count);
    number(&mut bytes, 4, index);
    number(&mut bytes, 5, id);
    bytes
}

fn uri(bytes: &[u8]) -> String {
    format!("otpauth-migration://offline?data={}", BASE64.encode(bytes))
}

#[test]
fn staging_diagnostics_keep_closed_causes_and_cancellation_precedence() {
    use crate::redacted_vault_error::VaultFailureCategory;
    use crate::totp::{OtpError, OtpFailureCause};
    use std::io::{Error as IoError, ErrorKind};

    let destination =
        Error::destination_io(IoError::new(ErrorKind::NotFound, "fictional raw path"));
    assert_eq!(destination, Error::DestinationIo(ErrorKind::NotFound));
    assert!(!format!("{destination:?}").contains("fictional raw path"));
    assert_eq!(
        Error::destination_vault(crate::Error::InvalidDatabase, false),
        Error::DestinationVault(VaultFailureCategory::InvalidDatabase)
    );
    assert_eq!(
        Error::destination_vault(crate::Error::InvalidDatabase, true),
        Error::Cancelled
    );
    let storage = Error::storage_io(
        IoError::new(ErrorKind::PermissionDenied, "fictional raw path"),
        false,
    );
    assert_eq!(storage, Error::StorageIo(ErrorKind::PermissionDenied));
    assert!(!format!("{storage:?}").contains("fictional raw path"));
    assert_eq!(
        Error::storage_io(IoError::other("fictional raw detail"), true),
        Error::Cancelled
    );
    let unsupported = OtpError::Invalid(OtpFailureCause::ProvisioningEncoding);
    assert_eq!(
        Error::UnsupportedOtp(unsupported),
        Error::UnsupportedOtp(OtpError::Invalid(OtpFailureCause::ProvisioningEncoding))
    );
}

#[test]
fn wire_diagnostics_retain_only_closed_cause_categories() -> std::io::Result<()> {
    use data_encoding::{DecodeError, DecodeKind, DecodePartial};
    for (kind, cause) in [
        (DecodeKind::Length, WireCause::EncodingLength),
        (DecodeKind::Symbol, WireCause::EncodingSymbol),
        (DecodeKind::Trailing, WireCause::EncodingTrailing),
        (DecodeKind::Padding, WireCause::EncodingPadding),
    ] {
        let error = Error::from(DecodeError {
            kind,
            position: 12345,
        });
        assert_eq!(error, Error::WireCause(cause));
        assert!(!format!("{error:?}").contains("12345"));
    }
    let partial = Error::from(DecodePartial {
        read: 12344,
        written: 12343,
        error: DecodeError {
            position: 12345,
            kind: DecodeKind::Length,
        },
    });
    assert_eq!(partial, Error::WireCause(WireCause::EncodingLength));
    assert!(!format!("{partial:?}").contains("1234"));
    let numeric = u8::try_from(256_u16)
        .err()
        .ok_or_else(|| std::io::Error::other("Synthetic integer conversion error unavailable"))?;
    assert_eq!(
        Error::from(numeric),
        Error::WireCause(WireCause::IntegerRange)
    );
    let fictional = vec![b'x', 0xff];
    let text = std::str::from_utf8(&fictional)
        .err()
        .ok_or_else(|| std::io::Error::other("Synthetic text conversion error unavailable"))?;
    assert_eq!(Error::from(text), Error::WireCause(WireCause::TextEncoding));
    Ok(())
}

#[test]
fn auth_migration_wire_rejects_malformed_unsupported_and_oversized_data() -> std::io::Result<()> {
    let valid = sample(b"public fictional bytes", b"Fictional", 1, 1, 2);
    for (input, expected) in [
        ("otpauth-migration://elsewhere?data=YQ==", Error::Wire),
        ("otpauth-migration://offline?data=%GG", Error::Wire),
        ("otpauth-migration://offline?data=YQ%2", Error::Wire),
        ("otpauth-migration://offline?data=YQ==&extra=1", Error::Wire),
        ("otpauth-migration://offline?data=YQ==#frag", Error::Wire),
        ("otpauth-migration://offline?data=YQ=!", Error::Wire),
        (
            "otpauth-migration://offline?data=YR==",
            Error::WireCause(WireCause::EncodingTrailing),
        ),
    ] {
        assert_eq!(Batch::default().receive(input), Err(expected));
    }
    assert_eq!(
        Batch::default().receive(&"x".repeat(25 * 1024)),
        Err(Error::Limit)
    );
    let caps = [
        (payload(&[&valid], 2, 1, 0, 0), Error::Unsupported),
        (payload(&[&valid], 1, 9, 0, 1), Error::Limit),
        (payload(&[&valid], 1, 2, 2, 1), Error::Wire),
        (payload(&[&valid], 1, 2, 0, 0), Error::Wire),
        (
            payload(&[&valid], 1, 1, 0, u64::from(u32::MAX)),
            Error::Wire,
        ),
        (payload(&[valid.as_slice(); 17], 1, 1, 0, 0), Error::Limit),
        (vec![0; 6145], Error::Limit),
        (vec![10, 200], Error::Wire),
        (vec![0x90, 0, 1], Error::Wire),
        (vec![0xff; 12], Error::Wire),
    ];
    for (raw, expected) in caps {
        assert_eq!(Batch::default().receive(&uri(&raw)), Err(expected));
    }
    for (row, expected) in [
        (
            sample(b"fixture", b"Fictional", 1, 1, 1),
            Error::Unsupported,
        ),
        (
            sample(b"fixture", b"Fictional", 4, 1, 2),
            Error::Unsupported,
        ),
        (
            sample(b"fixture", b"Fictional", 0, 1, 2),
            Error::Unsupported,
        ),
        (
            sample(b"fixture", b"Fictional", 1, 3, 2),
            Error::Unsupported,
        ),
        (sample(b"", b"Fictional", 1, 1, 2), Error::Limit),
        (sample(&[0; 129], b"Fictional", 1, 1, 2), Error::Limit),
        (
            sample(b"fixture", &[0xff], 1, 1, 2),
            Error::WireCause(WireCause::TextEncoding),
        ),
        (sample(b"fixture", b"Fictional\n", 1, 1, 2), Error::Wire),
        (sample(b"fixture", &[b'a'; 129], 1, 1, 2), Error::Limit),
    ] {
        assert_eq!(
            Batch::default().receive(&uri(&payload(&[&row], 1, 1, 0, 0))),
            Err(expected)
        );
    }
    let mut repeated = payload(&[&valid], 1, 1, 0, 0);
    number(&mut repeated, 2, 1);
    assert_eq!(Batch::default().receive(&uri(&repeated)), Err(Error::Wire));
    let mut extra = valid.clone();
    number(&mut extra, 7, 8);
    assert_eq!(
        Batch::default().receive(&uri(&payload(&[&extra], 1, 1, 0, 0))),
        Err(Error::Unsupported)
    );
    let mut signed = Batch::default();
    signed
        .receive(&uri(&payload(&[&valid], 1, 1, 0, u64::MAX)))
        .map_err(|error| {
            std::io::Error::other(format!("Read synthetic wire fixture: {error:?}"))
        })?;
    assert_eq!(
        signed
            .complete()
            .map_err(|error| std::io::Error::other(format!(
                "Read completed synthetic wire fixture: {error:?}"
            )))?
            .len(),
        1
    );
    Ok(())
}

#[test]
fn auth_migration_batch_deduplicates_parts_and_rejects_conflicts_and_gaps() -> std::io::Result<()> {
    let mut batch = Batch::default();
    batch.receive(PART_1.trim_end()).map_err(|error| {
        std::io::Error::other(format!(
            "Prepare first synthetic fixture segment: {error:?}"
        ))
    })?;
    assert!(matches!(batch.complete(), Err(Error::Incomplete)));
    batch.receive(PART_1.trim_end()).map_err(|error| {
        std::io::Error::other(format!(
            "Read repeated synthetic fixture segment: {error:?}"
        ))
    })?;
    let other = sample(b"other fictional bytes", b"Other", 1, 1, 2);
    for (count, index, id) in [(2, 0, 8), (3, 0, 69021), (2, 1, 69021)] {
        assert_eq!(
            batch.receive(&uri(&payload(&[&other], 1, count, index, id))),
            Err(Error::ConflictingBatch)
        );
    }
    batch.receive(PART_0.trim_end()).map_err(|error| {
        std::io::Error::other(format!(
            "Prepare remaining synthetic fixture segment: {error:?}"
        ))
    })?;
    let records = batch.complete().map_err(|error| {
        std::io::Error::other(format!("Read completed synthetic fixture: {error:?}"))
    })?;
    assert_eq!(records.len(), 4);
    let [first, _, third, fourth] = records.as_slice() else {
        return Err(std::io::Error::other(
            "Expected four synthetic fixture records",
        ));
    };
    assert!(first.name.as_str() == COMMON_LABEL && third.name == first.name);
    assert!(first.seed == fourth.seed && first.seed != third.seed);

    let mut duplicate = Batch::default();
    assert_eq!(
        duplicate.receive(&uri(&payload(&[&other, &other], 1, 1, 0, 1))),
        Err(Error::DuplicateRecord)
    );
    duplicate
        .receive(&uri(&payload(&[&other], 1, 2, 0, 1)))
        .map_err(|error| {
            std::io::Error::other(format!("Prepare synthetic comparison fixture: {error:?}"))
        })?;
    assert_eq!(
        duplicate.receive(&uri(&payload(&[&other], 1, 2, 1, 1))),
        Err(Error::DuplicateRecord)
    );
    assert!(matches!(duplicate.complete(), Err(Error::Incomplete)));
    let mut bounded = Batch::default();
    for part in 0..5u64 {
        let rows: Vec<_> = (0..16)
            .map(|row| {
                sample(
                    b"bounded fictional seed",
                    format!("Fixture {part}/{row}").as_bytes(),
                    1,
                    1,
                    2,
                )
            })
            .collect();
        let slices: Vec<_> = rows.iter().map(Vec::as_slice).collect();
        let result = bounded.receive(&uri(&payload(&slices, 1, 5, part, 7)));
        if part < 4 {
            assert_eq!(result, Ok(()));
        } else {
            assert_eq!(result, Err(Error::Limit));
        }
    }
    assert!(matches!(bounded.complete(), Err(Error::Incomplete)));
    Ok(())
}

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
    }
}

fn fixture() -> std::io::Result<(CreatedVault, Arc<CreatedLibrary>, Cleanup, GroupId)> {
    let library = Arc::new(CreatedLibrary::new_test()?);
    let cleanup = Cleanup(PathBuf::from(format!(
        "/private/tmp/commonsafe-library-test.{}",
        library
            .test_id()
            .ok_or_else(|| std::io::Error::other("Read synthetic import fixture library ID"))?
    )));
    let mut editor = CreatedVault::new_with(
        || CreatedStore::initialize_in_library(library.clone(), "Fictional Authenticator fixture"),
        PASSWORD,
    )?;
    let group = with_session_result(editor.session(), |vault| {
        let mut root = vault.db.root_mut();
        let mut group = root.add_group();
        group.name = "Fictional OTP destination".to_owned();
        let mut entry = group.add_entry();
        entry.set_unprotected(fields::TITLE, "Fictional existing password");
        entry.set_unprotected(fields::USERNAME, " 0008/a?b");
        entry.set_protected(fields::PASSWORD, "Fictional original remains exact");
        entry.set_protected(fields::OTP, "otpauth://totp/Fictional?secret=MY");
        Some(group.id())
    })
    .ok_or_else(|| std::io::Error::other("Seed synthetic import fixture group"))?;
    editor.save()?;
    Ok((editor, library, cleanup, group))
}

fn complete(editor: &CreatedVault, group: GroupId) -> std::io::Result<Intake> {
    let mut intake = Intake::bind(editor, editor.session(), group).map_err(|error| {
        std::io::Error::other(format!("Bind synthetic import fixture: {error:?}"))
    })?;
    intake.receive(editor, PART_1.trim_end()).map_err(|error| {
        std::io::Error::other(format!(
            "Prepare first synthetic import fixture segment: {error:?}"
        ))
    })?;
    intake.receive(editor, PART_0.trim_end()).map_err(|error| {
        std::io::Error::other(format!(
            "Prepare second synthetic import fixture segment: {error:?}"
        ))
    })?;
    Ok(intake)
}

const ADD: Decision = Decision::Import {
    reviewed_separate: false,
};
const ACK: Decision = Decision::Import {
    reviewed_separate: true,
};
const APPROVED: [Decision; 4] = [ACK, ADD, ACK, ACK];

#[test]
#[deny(clippy::unwrap_used, clippy::indexing_slicing)]
fn auth_migration_stage_verifies_protected_totp_and_preserves_existing_entries(
) -> std::io::Result<()> {
    use super::super::spreadsheet_import::tests::FixtureResult;
    let (editor, library, _cleanup, group) = fixture()?;
    let mut intake = complete(&editor, group)?;
    let findings = intake
        .preview(&editor)
        .fixture("Preview synthetic import fixture")?;
    assert_eq!(
        findings
            .iter()
            .map(Finding::requires_separate_review)
            .collect::<Vec<_>>(),
        [true, false, true, true]
    );
    let first = findings
        .first()
        .fixture("Find first synthetic preview row")?;
    let third = findings
        .get(2)
        .fixture("Find third synthetic preview row")?;
    assert!(first.possible_existing_link && first.repeated_label && first.repeated_seed);
    assert!(third.repeated_label && !third.repeated_seed);
    assert!(!format!("{findings:?}").contains(COMMON_LABEL));

    let base = editor
        .workspace
        .load()
        .fixture("Read synthetic fixture generation")?;
    assert_eq!(
        intake.stage(&editor, &APPROVED, true, || false, || {}),
        Ok(4)
    );
    let (recovery, offset) = editor
        .workspace
        .read_recovery(&base)
        .fixture("Read synthetic fixture candidate")?;
    let candidate = recovery
        .bytes
        .get(offset..)
        .fixture("Locate synthetic fixture candidate bytes")?;
    let old =
        Vault::open(&base.snapshot.bytes, PASSWORD).fixture("Open original synthetic fixture")?;
    let reopened = Vault::open(candidate, PASSWORD).fixture("Open staged synthetic fixture")?;
    assert!(Vault::open(candidate, "Incorrect fictional password").is_err());
    assert!(reopened.write_key().is_none());
    let original = old
        .db
        .iter_all_entries()
        .next()
        .fixture("Find original synthetic entry")?;
    assert!(reopened.db.entry(original.id()).as_deref() == Some(&*original));
    let reopened_group = reopened
        .db
        .group(group)
        .fixture("Find synthetic destination group")?;
    let imported = reopened_group
        .entries()
        .filter(|entry| entry.id() != original.id())
        .collect::<Vec<_>>();
    assert_eq!(imported.len(), 4);
    for (entry, (label, issuer, code)) in imported.iter().zip([
        (COMMON_LABEL, "Fictional Café", "94287082"),
        ("Fictional 2", "Co & Co", "46119246"),
        (COMMON_LABEL, "Fictional Café", "90693936"),
        ("Fictional alternate name", "", "287082"),
    ]) {
        assert!(entry.get_password().is_none());
        assert!(entry
            .fields
            .get(fields::OTP)
            .fixture("Find synthetic fixture field")?
            .is_protected());
        assert!(entry.get_title() == Some(label));
        let raw = entry
            .get_raw_otp_value()
            .fixture("Read synthetic fixture value")?;
        let (path, query) = raw
            .strip_prefix("otpauth://totp/")
            .fixture("Read expected synthetic fixture prefix")?
            .split_once('?')
            .fixture("Read synthetic fixture metadata")?;
        assert!(
            percent_encoding::percent_decode_str(path)
                .decode_utf8()
                .fixture("Decode synthetic fixture metadata")?
                == label
        );
        let escaped_issuer = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("issuer="))
            .fixture("Find synthetic fixture issuer")?;
        assert!(
            percent_encoding::percent_decode_str(escaped_issuer)
                .decode_utf8()
                .fixture("Decode synthetic fixture metadata")?
                == issuer
        );
        assert!(
            crate::totp::generate(entry, 59)
                .fixture("Evaluate existing synthetic fixture")?
                .0
                .as_str()
                == code
        );
    }
    let mut second = CreatedVault::open_store(
        CreatedStore::in_library(library, editor.workspace.id())?,
        PASSWORD,
    )?;
    second.lock();
    // SAFETY: The fixture editor is live and exclusively borrowed, and the fictional password
    // literal is readable for its exact length through recovery open.
    let handle = unsafe {
        super::super::recovery::commonsafe_created_vault_open_recovery(
            &mut second,
            PASSWORD.as_ptr(),
            PASSWORD.len(),
        )
    };
    assert_ne!(handle, 0);
    assert!(matches!(second.access, Access::Viewing(current) if current == handle));
    assert_eq!(
        complete(&editor, group)?.stage(&editor, &APPROVED, true, || false, || {}),
        Err(Error::StorageIo(std::io::ErrorKind::AlreadyExists))
    );
    assert!(
        editor
            .workspace
            .read_recovery(&base)
            .fixture("Read synthetic fixture candidate")?
            .0
            .bytes
            == recovery.bytes
    );
    let path = editor.workspace.path().join(
        base.name
            .to_str()
            .fixture("Decode fixture generation name")?,
    );
    assert!(fs::read(path)? == base.snapshot.bytes);
    assert!(
        editor
            .workspace
            .load()
            .fixture("Read synthetic fixture generation")?
            == base
    );
    check_with_pykeepass(&base.snapshot.bytes, candidate)
}

#[test]
fn auth_migration_aborts_stale_locked_unreviewed_and_interrupted_stages() -> std::io::Result<()> {
    use std::sync::atomic::AtomicBool;
    let (mut editor, _library, _cleanup, group) = fixture()?;
    let (other, _other_library, _other_cleanup, _) = fixture()?;
    let base = editor.workspace.load()?;
    assert!(matches!(
        Intake::bind(&editor, other.session(), group),
        Err(Error::Destination)
    ));
    assert!(matches!(
        Intake::bind(
            &editor,
            editor.session(),
            GroupId::from_uuid(Uuid::new_v4())
        ),
        Err(Error::Destination)
    ));
    let mut partial = Intake::bind(&editor, editor.session(), group).map_err(|error| {
        std::io::Error::other(format!("Bind synthetic import fixture: {error:?}"))
    })?;
    partial
        .receive(&editor, PART_1.trim_end())
        .map_err(|error| {
            std::io::Error::other(format!("Prepare synthetic import fixture: {error:?}"))
        })?;
    assert_eq!(
        partial.stage(&editor, &APPROVED, true, || false, || {}),
        Err(Error::Incomplete)
    );
    let mut failed = complete(&editor, group)?;
    assert_eq!(
        failed.receive(&editor, "otpauth-migration://offline?data=%4"),
        Err(Error::Wire)
    );
    assert!(matches!(failed.preview(&editor), Err(Error::Cancelled)));
    assert_eq!(
        complete(&editor, group)?.stage(&other, &APPROVED, true, || false, || {}),
        Err(Error::Destination)
    );
    assert_eq!(
        complete(&editor, group)?.stage(&editor, &APPROVED, false, || false, || {}),
        Err(Error::Review)
    );
    assert_eq!(
        complete(&editor, group)?.stage(&editor, &[ADD; 4], true, || false, || {}),
        Err(Error::Review)
    );
    assert_eq!(
        complete(&editor, group)?.stage(&editor, &[Decision::Skip; 4], true, || false, || {}),
        Err(Error::Review)
    );
    let cancelled = AtomicBool::new(false);
    assert_eq!(
        complete(&editor, group)?.stage(
            &editor,
            &APPROVED,
            true,
            || cancelled.load(Ordering::Acquire),
            || cancelled.store(true, Ordering::Release),
        ),
        Err(Error::Cancelled)
    );
    assert!(cancelled.load(Ordering::Acquire));
    assert!(editor.workspace.read_recovery(&base).is_err());
    let mut intake = complete(&editor, group)?;
    intake.cancel();
    assert!(matches!(intake.preview(&editor), Err(Error::Cancelled)));
    let mut old_session = complete(&editor, group)?;
    editor.lock();
    assert!(matches!(
        old_session.preview(&editor),
        Err(Error::Destination)
    ));
    assert!(old_session.pending.is_none());
    assert_ne!(editor.reopen_read_only(PASSWORD), 0);
    assert!(matches!(
        Intake::bind(&editor, editor.session(), group),
        Err(Error::Destination)
    ));
    editor.lock();
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    let dirty = complete(&editor, group)?;
    assert_eq!(editor.add("Fictional unsaved change"), 0);
    assert_eq!(
        dirty.stage(&editor, &APPROVED, true, || false, || {}),
        Err(Error::Destination)
    );
    let stale = complete(&editor, group)?;
    editor.save()?;
    assert_eq!(
        stale.stage(&editor, &APPROVED, true, || false, || {}),
        Err(Error::Destination)
    );
    assert!(
        fs::read(
            editor
                .workspace
                .path()
                .join(base.name.to_str().map_err(std::io::Error::other)?)
        )? == base.snapshot.bytes
    );
    Ok(())
}

fn check_with_pykeepass(original: &[u8], candidate: &[u8]) -> std::io::Result<()> {
    use std::{
        io::{self, Write},
        process::{Command, Stdio},
    };
    let Some(python) = std::env::var_os("COMMONSAFE_AUTH_MIGRATION_FIXTURE_PYTHON") else {
        return Ok(());
    };
    let mut child = Command::new(python)
        .arg(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/authenticator-migration/check_staging.py"),
        )
        .stdin(Stdio::piped())
        .spawn()?;
    let sent = (|| -> io::Result<()> {
        let mut pipe = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Missing independent fixture reader input pipe"))?;
        for bytes in [original, candidate] {
            let size = u32::try_from(bytes.len())
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
            pipe.write_all(&size.to_le_bytes())?;
            pipe.write_all(bytes)?;
        }
        Ok(())
    })();
    // The pipe closes when the send finishes so the reader sees EOF, even on error.
    let status = child.wait();
    sent?;
    assert!(status?.success());
    Ok(())
}

const INTERRUPT_CHILD: &str =
    "created_vault::authenticator_migration::tests::auth_migration_interruption_child";
const INTERRUPT_LIBRARY: &str = "COMMONSAFE_AUTH_MIGRATION_FIXTURE_LIBRARY";
const INTERRUPT_VAULT: &str = "COMMONSAFE_AUTH_MIGRATION_FIXTURE_VAULT";
const INTERRUPT_GROUP: &str = "COMMONSAFE_AUTH_MIGRATION_FIXTURE_GROUP";

#[test]
#[ignore = "run only as the synthetic Authenticator interruption subprocess"]
fn auth_migration_interruption_child() -> std::io::Result<()> {
    let Ok(test_id) = std::env::var(INTERRUPT_LIBRARY) else {
        return Ok(());
    };
    let library = Arc::new(CreatedLibrary::open_test(
        Uuid::parse_str(&test_id).map_err(std::io::Error::other)?,
    )?);
    let vault = Uuid::parse_str(&std::env::var(INTERRUPT_VAULT).map_err(std::io::Error::other)?)
        .map_err(std::io::Error::other)?;
    let group = GroupId::from_uuid(
        Uuid::parse_str(&std::env::var(INTERRUPT_GROUP).map_err(std::io::Error::other)?)
            .map_err(std::io::Error::other)?,
    );
    let editor = CreatedVault::open_store(CreatedStore::in_library(library, vault)?, PASSWORD)?;
    let outcome = complete(&editor, group)?.stage(
        &editor,
        &APPROVED,
        true,
        || false,
        || {
            // SAFETY: getpid takes no arguments and returns this fixture process ID.
            let pid = unsafe { libc::getpid() };
            // SAFETY: The target is this synthetic subprocess only; SIGKILL is a valid
            // signal and no user pointer is passed.
            assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
            loop {
                std::thread::park();
            }
        },
    );
    match outcome {
        Ok(_) => Err(std::io::Error::other(
            "interruption checkpoint was not reached",
        )),
        Err(error) => Err(std::io::Error::other(format!(
            "Synthetic stage failed before interruption: {error:?}"
        ))),
    }
}

#[test]
fn auth_migration_process_interruption_preserves_the_committed_vault() -> std::io::Result<()> {
    use crate::created_vault::crash_tests::ChildGuard;
    use std::{
        os::unix::process::ExitStatusExt,
        process::{Command, Stdio},
    };
    let (editor, library, _cleanup, group) = fixture()?;
    let base = editor.workspace.load()?;
    let mut child = ChildGuard(
        Command::new(std::env::current_exe()?)
            .args(["--ignored", "--exact", INTERRUPT_CHILD])
            .env(
                INTERRUPT_LIBRARY,
                library
                    .test_id()
                    .ok_or_else(|| std::io::Error::other("Read synthetic fixture library ID"))?
                    .to_string(),
            )
            .env(INTERRUPT_VAULT, editor.workspace.id().to_string())
            .env(INTERRUPT_GROUP, group.uuid().to_string())
            .stdout(Stdio::null())
            .spawn()?,
    );
    assert_eq!(child.wait_bounded()?.signal(), Some(libc::SIGKILL));
    assert!(editor.workspace.load()? == base);
    assert!(editor.workspace.read_recovery(&base).is_err());
    let path =
        editor
            .workspace
            .path()
            .join(base.name.to_str().map_err(|error| {
                std::io::Error::other(format!("Read synthetic fixture name: {error}"))
            })?);
    assert!(fs::read(path)? == base.snapshot.bytes);
    let fresh = CreatedVault::open_store(
        CreatedStore::in_library(library, editor.workspace.id())?,
        PASSWORD,
    )?;
    assert_eq!(
        complete(&fresh, group)?.stage(
            &fresh,
            &[Decision::Skip, ADD, Decision::Skip, Decision::Skip],
            true,
            || false,
            || {}
        ),
        Ok(1)
    );
    assert!(fresh.workspace.read_recovery(&base).is_ok());
    Ok(())
}
