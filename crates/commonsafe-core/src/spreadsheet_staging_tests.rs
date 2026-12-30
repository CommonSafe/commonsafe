#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::super::Format;

use super::super::tests::FixtureResult;
use super::*;
use crate::{created_vault::CreatedVault, with_session_result, Vault};
use std::{fs, path::PathBuf};

const PASSWORD: &str = "CommonSafe fictional staging test only";
const CSV: &[u8] = include_bytes!("../../../fixtures/spreadsheet-import/valid-and-conflicts.csv");

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
    }
}

fn workspace(groups: &[&str]) -> std::io::Result<(CreatedVault, Cleanup, Vec<GroupId>)> {
    let mut editor = CreatedVault::new(PASSWORD).fixture("Create fictional staging workspace")?;
    let cleanup = Cleanup(editor.workspace.path().to_owned());
    let ids = with_session_result(editor.session(), |vault| {
        let mut root = vault.db.root_mut();
        root.add_entry()
            .set_unprotected(fields::TITLE, "Preserved synthetic entry");
        let ids: Vec<_> = groups
            .iter()
            .map(|name| {
                let mut group = root.add_group();
                group.name = (*name).to_owned();
                group.id()
            })
            .collect();
        Some(ids)
    })
    .fixture("Prepare fictional staging groups")?;
    editor.save().fixture("Save fictional staging workspace")?;
    Ok((editor, cleanup, ids))
}

fn selected(editor: &CreatedVault, group: GroupId, literal: bool, separate: bool) -> Decision {
    Decision::Add {
        route: Route {
            vault: editor.workspace.id(),
            group,
        },
        literal,
        separate,
    }
}

#[test]
fn spreadsheet_staging_matrix_reopens_eight_entries_and_preserves_originals() -> std::io::Result<()>
{
    let table = Table::parse(CSV, Format::Csv).fixture("Parse staging corpus")?;
    let columns = super::super::tests::mapping();
    let (family, _family, family_groups) = workspace(&["Mail", "Finance"])?;
    let (child, _child, child_groups) = workspace(&["School", "Mail"])?;
    let (lab, _lab, lab_groups) = workspace(&["Infrastructure"])?;
    let [family_mail, family_finance] = family_groups.as_slice() else {
        return Err(std::io::Error::other("Unexpected fixture groups"));
    };
    let [child_school, child_mail] = child_groups.as_slice() else {
        return Err(std::io::Error::other("Unexpected fixture groups"));
    };
    let [lab_infrastructure] = lab_groups.as_slice() else {
        return Err(std::io::Error::other("Unexpected fixture groups"));
    };
    let editors = [&family, &child, &lab];
    let auth = [
        Authorized::bind(&family).fixture("Authorize family fixture")?,
        Authorized::bind(&child).fixture("Authorize child fixture")?,
        Authorized::bind(&lab).fixture("Authorize lab fixture")?,
    ];
    let decisions = [
        selected(&family, *family_mail, false, true),
        selected(&family, *family_finance, false, false),
        selected(&lab, *lab_infrastructure, true, false),
        Decision::Skip,
        selected(&child, *child_school, false, false),
        selected(&family, *family_mail, false, true),
        Decision::Skip,
        selected(&family, *family_mail, false, false),
        selected(&lab, *lab_infrastructure, false, false),
        selected(&child, *child_mail, false, false),
    ];
    let plan =
        Review::new(&table, &columns, &decisions, &auth).fixture("Review staging selections")?;
    let stages = plan.stage(&editors).fixture("Stage reviewed rows")?;
    assert_eq!(stages.len(), 3);

    // Optional independent checker operates only on this freshly generated
    // synthetic output, never on external vaults or caller-provided paths.
    let independent = std::env::var_os("COMMONSAFE_IMPORT_FIXTURE_PYTHON");
    for (editor, expected, authorization) in [
        (&family, &[0, 1, 5, 7][..], &auth[0]),
        (&child, &[4, 9][..], &auth[1]),
        (&lab, &[2, 8][..], &auth[2]),
    ] {
        let stage = stages
            .iter()
            .find(|stage| stage.vault == editor.workspace.id())
            .fixture("Find destination candidate")?;
        let store =
            super::super::super::CreatedStore::new().fixture("Create candidate readback store")?;
        let _stage_dir = Cleanup(store.path().to_owned());
        let committed = store
            .publish(None, &stage.bytes, |_| {})
            .fixture("Publish disposable candidate")?;
        let stage_path = store
            .path()
            .join(committed.name.to_str().fixture("Decode candidate name")?);
        let original_path = editor.workspace.path().join(
            editor
                .latest
                .as_ref()
                .fixture("Read original generation")?
                .name
                .to_str()
                .fixture("Decode original generation name")?,
        );
        let reopened = Vault::open(
            &fs::read(&stage_path).fixture("Read staged bytes")?,
            PASSWORD,
        )
        .fixture("Open staged vault")?;
        assert!(reopened.write_key().is_none());
        assert_eq!(reopened.db.iter_all_entries().count(), expected.len() + 1);
        let original =
            Vault::open(&authorization.snapshot.bytes, PASSWORD).fixture("Open original vault")?;
        for old in original.db.iter_all_entries() {
            assert!(
                *reopened
                    .db
                    .entry(old.id())
                    .fixture("Find unchanged original entry")?
                    == *old
            );
        }
        let mut observed_ids = std::collections::HashSet::new();
        for &index in expected {
            let row = table.rows.get(index).fixture("Missing staged corpus row")?;
            let username = row.get(2).fixture("Missing staged username column")?;
            let password = row.get(3).fixture("Missing staged password column")?;
            let Decision::Add { route, .. } =
                decisions.get(index).fixture("Missing row decision")?
            else {
                return Err(std::io::Error::other("Expected an add decision"));
            };
            let entry = reopened
                .db
                .iter_all_entries()
                .find(|entry| {
                    entry.get_username() == Some(username.as_str())
                        && entry.get_password() == Some(password.as_str())
                })
                .fixture("Find staged fixture entry")?;
            assert!(observed_ids.insert(entry.id()));
            assert_eq!(entry.parent().id(), route.group);
            for (key, col, protected) in [
                (fields::TITLE, 0, false),
                (fields::URL, 1, false),
                (fields::USERNAME, 2, false),
                (fields::PASSWORD, 3, true),
                (fields::NOTES, 4, true),
                ("Recovery Code", 7, true),
                ("Other Info", 8, false),
            ] {
                let value = entry
                    .fields
                    .get(key)
                    .fixture("Missing staged entry field")?;
                assert!(
                    value.get()
                        == row
                            .get(col)
                            .fixture("Missing expected corpus column")?
                            .as_str()
                        && value.is_protected() == protected
                );
            }
        }
        if let Some(python) = &independent {
            let status = std::process::Command::new(python)
                .arg(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../../fixtures/spreadsheet-import/check_staging.py"),
                )
                .arg(&original_path)
                .arg(&stage_path)
                .args(expected.iter().map(|index| index.to_string()))
                .status()
                .fixture("Run independent staging reader")?;
            assert!(status.success());
        }
        assert!(
            fs::read(original_path).fixture("Read original bytes")? == authorization.snapshot.bytes
        );
        assert!(
            editor
                .verified_latest()
                .fixture("Verify retained source snapshot")?
                == authorization.snapshot
        );
    }
    Ok(())
}

#[test]
fn spreadsheet_staging_refuses_unreviewed_and_changed_destinations() -> std::io::Result<()> {
    let table = Table::parse(CSV, Format::Csv).fixture("Parse staging refusal corpus")?;
    let columns = super::super::tests::mapping();
    let (mut editor, _cleanup, groups) = workspace(&["Infrastructure", "Other"])?;
    let [primary, alternate] = groups.as_slice() else {
        return Err(std::io::Error::other("Expected two staging fixture groups"));
    };
    let auth = [Authorized::bind(&editor).fixture("Authorize original destination")?];
    let mut decisions = [Decision::Skip; 10];
    decisions[2] = selected(&editor, *primary, false, false);
    assert!(matches!(
        Review::new(&table, &columns, &decisions, &auth),
        Err(StagingError::Review)
    ));

    decisions[2] = Decision::Skip;
    decisions[6] = selected(&editor, *primary, false, false);
    assert!(matches!(
        Review::new(&table, &columns, &decisions, &auth),
        Err(StagingError::Review)
    ));
    decisions[6] = Decision::Skip;
    for group in [*alternate, GroupId::from_uuid(Uuid::new_v4())] {
        decisions[2] = selected(&editor, group, true, false);
        let review =
            Review::new(&table, &columns, &decisions, &auth).fixture("Review alternate group")?;
        assert_eq!(
            review.stage(&[&editor]).err(),
            Some(StagingError::Destination)
        );
    }
    decisions[2] = selected(&editor, *primary, true, false);
    let review =
        Review::new(&table, &columns, &decisions, &auth).fixture("Review expected group")?;
    assert_eq!(review.stage(&[]).err(), Some(StagingError::Destination));
    let (other, _other_cleanup, _) = workspace(&["Infrastructure"])?;
    assert_eq!(
        review.stage(&[&other]).err(),
        Some(StagingError::Destination)
    );

    editor.lock();
    assert_eq!(
        review.stage(&[&editor]).err(),
        Some(StagingError::Destination)
    );
    assert_ne!(editor.reopen_read_only(PASSWORD), 0);
    assert!(Authorized::bind(&editor).is_err());
    editor.lock();
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    assert_eq!(
        review.stage(&[&editor]).err(),
        Some(StagingError::Destination)
    );
    let renewed = [Authorized::bind(&editor).fixture("Authorize reopened destination")?];
    let review = Review::new(&table, &columns, &decisions, &renewed)
        .fixture("Review renewed destination")?;
    assert_eq!(editor.add("Unacknowledged synthetic draft"), 0);
    assert_eq!(
        review.stage(&[&editor]).err(),
        Some(StagingError::Destination)
    );
    assert!(editor.verified_latest().fixture("Verify prior commit")? == auth[0].snapshot);
    editor.save().fixture("Save changed destination")?;
    assert_eq!(
        review.stage(&[&editor]).err(),
        Some(StagingError::Destination)
    );
    assert!(editor.verified_latest().fixture("Verify updated commit")? != auth[0].snapshot);
    Ok(())
}

const INTERRUPT_FIXTURE: &str = "COMMONSAFE_SPREADSHEET_STAGING_INTERRUPT_FIXTURE";
const INTERRUPT_HELPER: &str =
    "created_vault::spreadsheet_import::staging::tests::spreadsheet_staging_interruption_child";

#[test]
#[ignore = "run only via the synthetic spreadsheet staging interruption test"]
fn spreadsheet_staging_interruption_child() -> std::io::Result<()> {
    use crate::{atomic_save::CreatedCheckpoint, created_vault::CreatedStore};
    use std::io::{self, Read};

    if std::env::var_os(INTERRUPT_FIXTURE).as_deref() != Some(std::ffi::OsStr::new("1")) {
        return Ok(());
    }
    let mut stdin = io::stdin().lock();
    let mut candidates = Vec::new();
    for _ in 0..3 {
        let mut id = [0; 16];
        let mut size = [0; 4];
        stdin.read_exact(&mut id)?;
        stdin.read_exact(&mut size)?;
        let size = u32::from_le_bytes(size) as usize;
        assert!((1..=128 * 1024).contains(&size));
        let mut bytes = vec![0; size];
        stdin.read_exact(&mut bytes)?;
        assert!(Vault::open(&bytes, PASSWORD).is_ok());
        candidates.push((Uuid::from_bytes(id), bytes));
    }
    assert_eq!(stdin.read(&mut [0])?, 0);
    for (index, (id, bytes)) in candidates.iter().enumerate() {
        let store = CreatedStore::open(*id)?;
        store.publish(None, bytes, |phase| {
            if index == 1 && phase == CreatedCheckpoint::StagedAndFlushed {
                // SAFETY: getpid takes no arguments and returns this fixture process ID.
                let pid = unsafe { libc::getpid() };
                // SAFETY: The target is this synthetic subprocess only; SIGKILL is a valid
                // signal and no user pointer is passed.
                assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
                loop {
                    std::thread::park();
                }
            }
        })?;
    }
    Err(io::Error::other(
        "fixture interruption point was not reached",
    ))
}

#[test]
fn spreadsheet_staging_interruption_retains_only_a_verified_recovery_copy() -> std::io::Result<()> {
    use crate::created_vault::{crash_tests::ChildGuard, CreatedStore};
    use std::{
        io::Write,
        os::unix::process::ExitStatusExt,
        process::{Command, Stdio},
    };

    let table = Table::parse(CSV, Format::Csv).fixture("Parse fictional staging corpus")?;
    let columns = super::super::tests::mapping();
    let (family, _family, family_groups) = workspace(&["Finance"])?;
    let (child, _child, child_groups) = workspace(&["School"])?;
    let (lab, _lab, lab_groups) = workspace(&["Infrastructure"])?;
    let editors = [&family, &child, &lab];
    let authorized = [
        Authorized::bind(&family).fixture("Authorize family fixture")?,
        Authorized::bind(&child).fixture("Authorize child fixture")?,
        Authorized::bind(&lab).fixture("Authorize lab fixture")?,
    ];
    let family_group = *family_groups.first().fixture("Find family fixture group")?;
    let child_group = *child_groups.first().fixture("Find child fixture group")?;
    let lab_group = *lab_groups.first().fixture("Find lab fixture group")?;
    let mut decisions = [Decision::Skip; 10];
    decisions[1] = selected(&family, family_group, false, false);
    decisions[4] = selected(&child, child_group, false, false);
    decisions[2] = selected(&lab, lab_group, true, false);
    let review = Review::new(&table, &columns, &decisions, &authorized)
        .fixture("Review fictional staging selections")?;
    let mut candidates = review
        .stage(&editors)
        .fixture("Stage fictional candidates")?;
    let mut ranked = candidates
        .drain(..)
        .map(|candidate| {
            let position = editors
                .iter()
                .position(|editor| editor.workspace.id() == candidate.vault)
                .fixture("Find candidate source fixture")?;
            Ok((position, candidate))
        })
        .collect::<std::io::Result<Vec<_>>>()?;
    ranked.sort_by_key(|(position, _)| *position);
    candidates.extend(ranked.into_iter().map(|(_, candidate)| candidate));
    assert_eq!(candidates.len(), 3);

    let stores = [
        CreatedStore::new().fixture("Create first candidate store")?,
        CreatedStore::new().fixture("Create second candidate store")?,
        CreatedStore::new().fixture("Create third candidate store")?,
    ];
    let _cleanup = stores
        .each_ref()
        .map(|store| Cleanup(store.path().to_owned()));
    let names = |store: &CreatedStore| -> std::io::Result<Vec<_>> {
        let mut names = fs::read_dir(store.path())?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<std::io::Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    };
    let third_before = names(&stores[2])?;
    let mut worker = ChildGuard(
        Command::new(std::env::current_exe()?)
            .args(["--exact", INTERRUPT_HELPER, "--ignored"])
            .env(INTERRUPT_FIXTURE, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?,
    );
    let mut input = worker.0.stdin.take().fixture("Open fixture worker input")?;
    for (store, candidate) in stores.iter().zip(&candidates) {
        input.write_all(store.id().as_bytes())?;
        input.write_all(
            &u32::try_from(candidate.bytes.len())
                .fixture("Fixture candidate byte count")?
                .to_le_bytes(),
        )?;
        input.write_all(&candidate.bytes)?;
    }
    drop(input);
    assert_eq!(worker.wait_bounded()?.signal(), Some(libc::SIGKILL));

    let recovered = CreatedStore::open(stores[0].id())
        .fixture("Open recovered fictional candidate store")?
        .load()
        .fixture("Load recovered fictional candidate")?;
    let first_candidate = candidates
        .first()
        .fixture("Find first fictional candidate")?;
    assert!(recovered.snapshot.bytes == first_candidate.bytes);
    let vault = Vault::open(&recovered.snapshot.bytes, PASSWORD)
        .fixture("Open recovered fictional candidate")?;
    assert!(vault.write_key().is_none());
    assert_eq!(vault.db.iter_all_entries().count(), 2);
    let imported = vault
        .db
        .iter_all_entries()
        .find(|entry| entry.parent().id() == family_group)
        .fixture("Find imported fictional entry")?;
    let source_row = table.rows.get(1).fixture("Read fictional source row")?;
    let source_username = source_row
        .get(2)
        .fixture("Read fictional source username")?;
    let source_value = source_row.get(3).fixture("Read fictional source value")?;
    assert!(imported.get_username() == Some(source_username.as_str()));
    assert!(imported.get_password() == Some(source_value.as_str()));
    assert!(imported
        .fields
        .get(fields::PASSWORD)
        .fixture("Find imported fictional field")?
        .is_protected());
    assert!(editors
        .iter()
        .all(|source| source.workspace.id() != stores[0].id()));

    for store in &stores[1..] {
        assert_eq!(
            CreatedStore::open(store.id())
                .fixture("Open remaining fictional candidate store")?
                .load()
                .err()
                .fixture("Expected unpublished fictional candidate to be absent")?
                .kind(),
            std::io::ErrorKind::NotFound
        );
    }
    let staged_files = |store: &CreatedStore| -> std::io::Result<Vec<_>> {
        let mut files = Vec::new();
        for entry in fs::read_dir(store.path())? {
            let entry = entry?;
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with("sync-stage-")
            {
                files.push(entry.path());
            }
        }
        Ok(files)
    };
    let flushed = staged_files(&stores[1])?;
    assert_eq!(flushed.len(), 1);
    let flushed_file = flushed.first().fixture("Find flushed fictional stage")?;
    let second_candidate = candidates
        .get(1)
        .fixture("Find second fictional candidate")?;
    assert!(fs::read(flushed_file)? == second_candidate.bytes);
    assert_eq!(names(&stores[2])?, third_before);

    for (editor, source) in editors.into_iter().zip(authorized) {
        let disk = CreatedStore::open(editor.workspace.id())
            .fixture("Open fictional source store")?
            .load()
            .fixture("Load fictional source store")?;
        assert!(
            disk == *editor
                .latest
                .as_ref()
                .fixture("Read fictional source snapshot")?
        );
        assert!(disk.snapshot == source.snapshot);
        let reopened = Vault::open(&disk.snapshot.bytes, PASSWORD)
            .fixture("Reopen fictional source snapshot")?;
        assert!(reopened.write_key().is_none());
        assert_eq!(reopened.db.iter_all_entries().count(), 1);
    }
    Ok(())
}
