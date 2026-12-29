#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::super::Format;

use super::*;
use crate::{created_vault::CreatedVault, with_session_result, Vault};
use std::{fs, path::PathBuf};

const PASSWORD: &str = "CommonSafe fictional staging test only";
const CSV: &[u8] = include_bytes!("../../../fixtures/spreadsheet-import/valid-and-conflicts.csv");

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn workspace(groups: &[&str]) -> (CreatedVault, Cleanup, Vec<GroupId>) {
    let mut editor = CreatedVault::new(PASSWORD).unwrap();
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
    .unwrap();
    editor.save().unwrap();
    (editor, cleanup, ids)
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
fn spreadsheet_staging_matrix_reopens_eight_entries_and_preserves_originals() {
    let table = Table::parse(CSV, Format::Csv).unwrap();
    let columns = super::super::tests::mapping();
    let (family, _family, family_groups) = workspace(&["Mail", "Finance"]);
    let (child, _child, child_groups) = workspace(&["School", "Mail"]);
    let (lab, _lab, lab_groups) = workspace(&["Infrastructure"]);
    let editors = [&family, &child, &lab];
    let auth = editors.map(|editor| Authorized::bind(editor).unwrap());
    let decisions = [
        selected(&family, family_groups[0], false, true),
        selected(&family, family_groups[1], false, false),
        selected(&lab, lab_groups[0], true, false),
        Decision::Skip,
        selected(&child, child_groups[0], false, false),
        selected(&family, family_groups[0], false, true),
        Decision::Skip,
        selected(&family, family_groups[0], false, false),
        selected(&lab, lab_groups[0], false, false),
        selected(&child, child_groups[1], false, false),
    ];
    let plan = Review::new(&table, &columns, &decisions, &auth).unwrap();
    let stages = plan.stage(&editors).unwrap();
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
            .unwrap();
        let store = super::super::super::CreatedStore::new().unwrap();
        let _stage_dir = Cleanup(store.path().to_owned());
        let committed = store.publish(None, &stage.bytes, |_| {}).unwrap();
        let stage_path = store.path().join(committed.name.to_str().unwrap());
        let original_path = editor
            .workspace
            .path()
            .join(editor.latest.as_ref().unwrap().name.to_str().unwrap());
        let reopened = Vault::open(&fs::read(&stage_path).unwrap(), PASSWORD).unwrap();
        assert!(reopened.write_key().is_none());
        assert_eq!(reopened.db.iter_all_entries().count(), expected.len() + 1);
        let original = Vault::open(&authorization.snapshot.bytes, PASSWORD).unwrap();
        for old in original.db.iter_all_entries() {
            assert!(*reopened.db.entry(old.id()).unwrap() == *old);
        }
        let mut observed_ids = std::collections::HashSet::new();
        for &index in expected {
            let row = &table.rows[index];
            let Decision::Add { route, .. } = decisions[index] else {
                unreachable!()
            };
            let entry = reopened
                .db
                .iter_all_entries()
                .find(|entry| {
                    entry.get_username() == Some(row[2].as_str())
                        && entry.get_password() == Some(row[3].as_str())
                })
                .unwrap();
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
                let value = &entry.fields[key];
                assert!(value.get() == row[col].as_str() && value.is_protected() == protected);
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
                .unwrap();
            assert!(status.success());
        }
        assert!(fs::read(original_path).unwrap() == authorization.snapshot.bytes);
        assert!(editor.verified_latest().unwrap() == authorization.snapshot);
    }
}

#[test]
fn spreadsheet_staging_refuses_unreviewed_and_changed_destinations() {
    let table = Table::parse(CSV, Format::Csv).unwrap();
    let columns = super::super::tests::mapping();
    let (mut editor, _cleanup, groups) = workspace(&["Infrastructure", "Other"]);
    let auth = [Authorized::bind(&editor).unwrap()];
    let mut decisions = [Decision::Skip; 10];
    decisions[2] = selected(&editor, groups[0], false, false);
    assert!(matches!(
        Review::new(&table, &columns, &decisions, &auth),
        Err(StagingError::Review)
    ));

    decisions[2] = Decision::Skip;
    decisions[6] = selected(&editor, groups[0], false, false);
    assert!(matches!(
        Review::new(&table, &columns, &decisions, &auth),
        Err(StagingError::Review)
    ));
    decisions[6] = Decision::Skip;
    for group in [groups[1], GroupId::from_uuid(Uuid::new_v4())] {
        decisions[2] = selected(&editor, group, true, false);
        let review = Review::new(&table, &columns, &decisions, &auth).unwrap();
        assert_eq!(
            review.stage(&[&editor]).err(),
            Some(StagingError::Destination)
        );
    }
    decisions[2] = selected(&editor, groups[0], true, false);
    let review = Review::new(&table, &columns, &decisions, &auth).unwrap();
    assert_eq!(review.stage(&[]).err(), Some(StagingError::Destination));
    let (other, _other_cleanup, _) = workspace(&["Infrastructure"]);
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
    let renewed = [Authorized::bind(&editor).unwrap()];
    let review = Review::new(&table, &columns, &decisions, &renewed).unwrap();
    assert_eq!(editor.add("Unacknowledged synthetic draft"), 0);
    assert_eq!(
        review.stage(&[&editor]).err(),
        Some(StagingError::Destination)
    );
    assert!(editor.verified_latest().unwrap() == auth[0].snapshot);
    editor.save().unwrap();
    assert_eq!(
        review.stage(&[&editor]).err(),
        Some(StagingError::Destination)
    );
    assert!(editor.verified_latest().unwrap() != auth[0].snapshot);
}

const INTERRUPT_FIXTURE: &str = "COMMONSAFE_SPREADSHEET_STAGING_INTERRUPT_FIXTURE";
const INTERRUPT_HELPER: &str =
    "created_vault::spreadsheet_import::staging::tests::spreadsheet_staging_interruption_child";

#[test]
#[ignore = "run only via the synthetic spreadsheet staging interruption test"]
fn spreadsheet_staging_interruption_child() {
    use crate::{atomic_save::CreatedCheckpoint, created_vault::CreatedStore};
    use std::io::{self, Read};

    if std::env::var_os(INTERRUPT_FIXTURE).as_deref() != Some(std::ffi::OsStr::new("1")) {
        return;
    }
    let mut stdin = io::stdin().lock();
    let mut candidates = Vec::new();
    for _ in 0..3 {
        let mut id = [0; 16];
        let mut size = [0; 4];
        stdin.read_exact(&mut id).unwrap();
        stdin.read_exact(&mut size).unwrap();
        let size = u32::from_le_bytes(size) as usize;
        assert!((1..=128 * 1024).contains(&size));
        let mut bytes = vec![0; size];
        stdin.read_exact(&mut bytes).unwrap();
        assert!(Vault::open(&bytes, PASSWORD).is_ok());
        candidates.push((Uuid::from_bytes(id), bytes));
    }
    assert_eq!(stdin.read(&mut [0]).unwrap(), 0);
    for (index, (id, bytes)) in candidates.iter().enumerate() {
        let store = CreatedStore::open(*id).unwrap();
        store
            .publish(None, bytes, |phase| {
                if index == 1 && phase == CreatedCheckpoint::StagedAndFlushed {
                    // SAFETY: The synthetic interrupted-write subprocess signals only itself at
                    // the test checkpoint. PID and signal are plain values with no user pointer
                    // arguments.
                    assert_eq!(unsafe { libc::kill(libc::getpid(), libc::SIGKILL) }, 0);
                    loop {
                        std::thread::park();
                    }
                }
            })
            .unwrap();
    }
    panic!("fixture interruption point was not reached");
}

#[test]
fn spreadsheet_staging_interruption_retains_only_a_verified_recovery_copy() {
    use crate::created_vault::{crash_tests::ChildGuard, CreatedStore};
    use std::{
        io::Write,
        os::unix::process::ExitStatusExt,
        process::{Command, Stdio},
    };

    let table = Table::parse(CSV, Format::Csv).unwrap();
    let columns = super::super::tests::mapping();
    let (family, _family, family_groups) = workspace(&["Finance"]);
    let (child, _child, child_groups) = workspace(&["School"]);
    let (lab, _lab, lab_groups) = workspace(&["Infrastructure"]);
    let editors = [&family, &child, &lab];
    let authorized = editors.map(|editor| Authorized::bind(editor).unwrap());
    let mut decisions = [Decision::Skip; 10];
    decisions[1] = selected(&family, family_groups[0], false, false);
    decisions[4] = selected(&child, child_groups[0], false, false);
    decisions[2] = selected(&lab, lab_groups[0], true, false);
    let review = Review::new(&table, &columns, &decisions, &authorized).unwrap();
    let mut candidates = review.stage(&editors).unwrap();
    candidates.sort_by_key(|candidate| {
        editors
            .iter()
            .position(|editor| editor.workspace.id() == candidate.vault)
            .unwrap()
    });
    assert_eq!(candidates.len(), 3);

    let stores = [(); 3].map(|()| CreatedStore::new().unwrap());
    let _cleanup = stores
        .each_ref()
        .map(|store| Cleanup(store.path().to_owned()));
    let names = |store: &CreatedStore| {
        let mut names = fs::read_dir(store.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    let third_before = names(&stores[2]);
    let mut worker = ChildGuard(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", INTERRUPT_HELPER, "--ignored"])
            .env(INTERRUPT_FIXTURE, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut input = worker.0.stdin.take().unwrap();
    for (store, candidate) in stores.iter().zip(&candidates) {
        input.write_all(store.id().as_bytes()).unwrap();
        input
            .write_all(&u32::try_from(candidate.bytes.len()).unwrap().to_le_bytes())
            .unwrap();
        input.write_all(&candidate.bytes).unwrap();
    }
    drop(input);
    assert_eq!(worker.wait_bounded().signal(), Some(libc::SIGKILL));

    let recovered = CreatedStore::open(stores[0].id()).unwrap().load().unwrap();
    assert!(recovered.snapshot.bytes == candidates[0].bytes);
    let vault = Vault::open(&recovered.snapshot.bytes, PASSWORD).unwrap();
    assert!(vault.write_key().is_none());
    assert_eq!(vault.db.iter_all_entries().count(), 2);
    let imported = vault
        .db
        .iter_all_entries()
        .find(|entry| entry.parent().id() == family_groups[0])
        .unwrap();
    assert!(imported.get_username() == Some(table.rows[1][2].as_str()));
    assert!(imported.get_password() == Some(table.rows[1][3].as_str()));
    assert!(imported.fields[fields::PASSWORD].is_protected());
    assert!(editors
        .iter()
        .all(|source| source.workspace.id() != stores[0].id()));

    for store in &stores[1..] {
        assert_eq!(
            CreatedStore::open(store.id())
                .unwrap()
                .load()
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::NotFound
        );
    }
    let staged_files = |store: &CreatedStore| {
        fs::read_dir(store.path())
            .unwrap()
            .map(Result::unwrap)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("sync-stage-")
            })
            .map(|entry| entry.path())
            .collect::<Vec<_>>()
    };
    let flushed = staged_files(&stores[1]);
    assert_eq!(flushed.len(), 1);
    assert!(fs::read(&flushed[0]).unwrap() == candidates[1].bytes);
    assert_eq!(names(&stores[2]), third_before);

    for (editor, source) in editors.into_iter().zip(authorized) {
        let disk = CreatedStore::open(editor.workspace.id())
            .unwrap()
            .load()
            .unwrap();
        assert!(disk == *editor.latest.as_ref().unwrap());
        assert!(disk.snapshot == source.snapshot);
        let reopened = Vault::open(&disk.snapshot.bytes, PASSWORD).unwrap();
        assert!(reopened.write_key().is_none());
        assert_eq!(reopened.db.iter_all_entries().count(), 1);
    }
}
