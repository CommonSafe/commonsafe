use super::*;
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

const PASSWORD: &str = "Fictional recovery eligibility passphrase";

struct Cleanup(PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(fs::remove_dir_all(&self.0), module_path!());
    }
}

fn fixture(password: &str) -> std::io::Result<(CreatedVault, Cleanup)> {
    let (editor, _, cleanup) = named_fixture(password)?;
    Ok((editor, cleanup))
}

fn named_fixture(password: &str) -> std::io::Result<(CreatedVault, Arc<CreatedLibrary>, Cleanup)> {
    let library = Arc::new(CreatedLibrary::new_test()?);
    let cleanup = Cleanup(PathBuf::from(format!(
        "/private/tmp/commonsafe-library-test.{}",
        library
            .test_id()
            .ok_or_else(|| std::io::Error::other("Read synthetic recovery fixture library ID"))?
    )));
    let mut editor = CreatedVault::new_with(
        || CreatedStore::initialize_in_library(library.clone(), "Fictional recovery eligibility"),
        password,
    )?;
    assert_eq!(editor.add("Fictional saved entry"), 0);
    editor.save()?;
    Ok((editor, library, cleanup))
}

fn save_draft(mut editor: CreatedVault) -> CreatedVault {
    assert_eq!(editor.add("Fictional draft entry"), 0);
    assert_eq!(
        super::super::recovery::commonsafe_created_vault_save_recovery(&editor),
        0
    );
    editor.lock();
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    editor
}

#[test]
fn recovery_candidate_review_confirms_exact_records_without_writing() -> std::io::Result<()> {
    let (editor, _cleanup) = fixture(PASSWORD)?;
    let mut editor = save_draft(editor);
    let handle = editor.session();
    let head = editor.workspace.load()?;
    let (draft, offset) = editor.workspace.read_current_recovery(&head)?;
    let (foreign, _other_cleanup) = fixture(PASSWORD)?;
    let mut summary = RecoveryReviewSummary {
        current_count: u32::MAX,
        draft_count: u32::MAX,
    };
    // SAFETY: The editor and foreign session are live and summary is separate aligned writable
    // stack storage; refusal is about identity.
    assert!(unsafe {
        commonsafe_synthetic_recovery_review_begin(&editor, foreign.session(), &mut summary)
    }
    .is_null());
    assert_eq!(summary.current_count, u32::MAX);
    let pointer =
        // SAFETY: The editor is a live shared borrow and summary is separate exclusive aligned
        // stack output.
        unsafe { commonsafe_synthetic_recovery_review_begin(&editor, handle, &mut summary) };
    assert!(!pointer.is_null());
    assert_eq!((summary.current_count, summary.draft_count), (1, 2));
    assert_eq!(
        // SAFETY: The review handle was checked non-null and is used serially; foreign editor is
        // a live but intentionally mismatched borrow.
        unsafe { commonsafe_synthetic_recovery_review_confirm(&foreign, pointer, 1) },
        1
    );
    assert_eq!(
        // SAFETY: The live review handle is exclusively used by this synchronous call and the
        // editor remains valid.
        unsafe { commonsafe_synthetic_recovery_review_confirm(&editor, pointer, 0) },
        1
    );
    assert_eq!(
        // SAFETY: The owned review is still live and only serially accessed, even when testing
        // repeat or stale-session refusal.
        unsafe { commonsafe_synthetic_recovery_review_confirm(&editor, pointer, 1) },
        0
    );
    assert_eq!(
        // SAFETY: The owned review is still live and only serially accessed, even when testing
        // repeat or stale-session refusal.
        unsafe { commonsafe_synthetic_recovery_review_confirm(&editor, pointer, 1) },
        1
    );
    assert_eq!(
        // SAFETY: Both review and editor are live and immutably borrowed for the synchronous
        // current-state check.
        unsafe { commonsafe_synthetic_recovery_review_current(&editor, pointer) },
        1
    );
    let readback = (|| -> std::io::Result<()> {
        assert!(
            Vault::open(&head.snapshot.bytes, PASSWORD)
                .map_err(|error| std::io::Error::other(format!(
                    "Read synthetic committed fixture: {error:?}"
                )))?
                .entries()
                .count()
                == 1
        );
        assert!(
            Vault::open(
                draft
                    .bytes
                    .get(offset..)
                    .ok_or_else(|| std::io::Error::other("Locate synthetic draft fixture"))?,
                PASSWORD
            )
            .map_err(|error| std::io::Error::other(format!(
                "Read synthetic draft fixture: {error:?}"
            )))?
            .entries()
            .count()
                == 2
        );
        assert!(editor.workspace.load()? == head);
        assert!(editor.workspace.read_current_recovery(&head)?.0 == draft);
        editor.lock();
        assert_ne!(editor.reopen_read_only(PASSWORD), 0);
        assert!(Review::open(&editor, editor.session()).is_none());
        assert_eq!(
            // SAFETY: The owned review is still live and only serially accessed, even when testing
            // repeat or stale-session refusal.
            unsafe { commonsafe_synthetic_recovery_review_confirm(&editor, pointer, 1) },
            1
        );
        Ok(())
    })();
    // SAFETY: The test owns this non-null review and has completed all borrows; this is its only
    // close.
    unsafe { commonsafe_synthetic_recovery_review_close(pointer) };
    readback
}

#[test]
fn recovery_candidate_review_refuses_dirty_cancelled_substituted_and_historical_drafts(
) -> std::io::Result<()> {
    let (editor, _cleanup) = fixture(PASSWORD)?;
    let mut editor = save_draft(editor);
    let head = editor.workspace.load()?;
    let draft_path = editor.workspace.path().join("recoverable-draft");
    let bytes = fs::read(&draft_path)?;
    let former = editor.workspace.path().join("fixture-original-draft");
    let mut review = Review::open(&editor, editor.session())
        .ok_or_else(|| std::io::Error::other("Open synthetic recovery fixture review"))?;
    assert!(review.confirm(&editor, true, || true).is_none());
    fs::rename(&draft_path, &former)?;
    fs::write(&draft_path, &bytes)?;
    fs::set_permissions(&draft_path, fs::Permissions::from_mode(0o600))?;
    assert!(!review.current(&editor));
    assert!(review.confirm(&editor, true, || false).is_none());
    assert!(fs::read(&draft_path)? == bytes);
    let mut fresh = Review::open(&editor, editor.session())
        .ok_or_else(|| std::io::Error::other("Open synthetic recovery fixture review"))?;
    assert_eq!(editor.add("Fictional uncommitted edit"), 0);
    assert!(Review::open(&editor, editor.session()).is_none());
    assert!(fresh.confirm(&editor, true, || false).is_none());
    assert!(editor.workspace.load()? == head);
    editor.save()?;
    let latest = editor.workspace.load()?;
    assert!(!fresh.current(&editor));
    assert!(Review::open(&editor, editor.session()).is_none());
    assert!(editor.workspace.read_recovery(&latest).is_ok());
    assert!(editor.workspace.read_current_recovery(&latest).is_err());
    let original =
        editor
            .workspace
            .path()
            .join(head.name.to_str().map_err(|error| {
                std::io::Error::other(format!("Read synthetic fixture name: {error}"))
            })?);
    assert!(fs::read(original)? == head.snapshot.bytes);
    assert!(fs::read(draft_path)? == bytes);
    Ok(())
}

#[test]
fn recovery_candidate_requires_authenticated_ciphertext_even_with_a_valid_slot_digest(
) -> std::io::Result<()> {
    let (editor, _cleanup) = fixture(PASSWORD)?;
    let (foreign, _foreign_cleanup) = fixture("Fictional independent passphrase")?;
    let head = editor.workspace.load()?;
    let other = foreign.workspace.load()?;
    editor
        .workspace
        .write_recovery(&head, &other.snapshot.bytes, || false, || {})?;
    let (draft, _) = editor.workspace.read_current_recovery(&head)?;
    assert!(Review::open(&editor, editor.session()).is_none());
    assert!(editor.workspace.load()? == head);
    assert!(editor.workspace.read_current_recovery(&head)?.0 == draft);
    Ok(())
}

fn ready(editor: &CreatedVault) -> std::io::Result<Review> {
    let mut review = Review::open(editor, editor.session())
        .ok_or_else(|| std::io::Error::other("Open synthetic recovery fixture review"))?;
    assert!(review.confirm(editor, true, || false).is_some());
    Ok(review)
}

fn unopened_store(
    editor: &CreatedVault,
    library: &Arc<CreatedLibrary>,
) -> std::io::Result<CreatedStore> {
    CreatedStore::in_library(library.clone(), editor.workspace.id())
}

#[test]
fn recovery_adoption_checks_scope_single_use_and_retains_both_encrypted_copies(
) -> std::io::Result<()> {
    let (editor, _cleanup) = fixture(PASSWORD)?;
    let mut editor = save_draft(editor);
    let (mut foreign, _foreign_cleanup) = fixture(PASSWORD)?;
    let head = editor.workspace.load()?;
    let (draft, offset) = editor.workspace.read_current_recovery(&head)?;
    let mut review = Review::open(&editor, editor.session())
        .ok_or_else(|| std::io::Error::other("Open synthetic recovery fixture review"))?;
    assert_eq!(
        review.adopt(&mut editor, true, || false, |_| Ok(())),
        Adoption::Refused
    );
    assert!(review.confirm(&editor, true, || false).is_some());
    assert_eq!(
        review.adopt(&mut foreign, true, || false, |_| Ok(())),
        Adoption::Refused
    );
    assert_eq!(
        review.adopt(&mut editor, false, || false, |_| Ok(())),
        Adoption::Refused
    );
    let handle = editor.session();
    assert_eq!(
        review.adopt(&mut editor, true, || false, |_| Ok(())),
        Adoption::Committed
    );
    assert_eq!(editor.session(), 0);
    assert!(with_session_result(handle, |vault| Some(vault.entries().count())).is_none());
    assert_eq!(
        review.adopt(&mut editor, true, || false, |_| Ok(())),
        Adoption::Refused
    );
    let new = editor.workspace.load()?;
    assert!(
        new.name != head.name
            && new.snapshot.bytes
                == *draft
                    .bytes
                    .get(offset..)
                    .ok_or_else(|| std::io::Error::other("Locate synthetic recovery fixture"))?
    );
    let original =
        editor
            .workspace
            .path()
            .join(head.name.to_str().map_err(|error| {
                std::io::Error::other(format!("Read synthetic fixture name: {error}"))
            })?);
    assert!(fs::read(original)? == head.snapshot.bytes);
    let (retained, _) = editor.workspace.read_recovery(&new)?;
    assert!(retained == draft);
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    assert!(retained_draft_matches_head(&editor));
    assert!(Review::open(&editor, editor.session()).is_none());
    Ok(())
}

#[test]
fn recovery_adoption_refuses_cancel_dirty_lock_and_substitution_at_manifest_boundary(
) -> std::io::Result<()> {
    use std::sync::atomic::AtomicBool;
    let (editor, _cleanup) = fixture(PASSWORD)?;
    let mut editor = save_draft(editor);
    let head = editor.workspace.load()?;
    let draft_path = editor.workspace.path().join("recoverable-draft");
    let bytes = fs::read(&draft_path)?;
    let stopped = AtomicBool::new(false);
    let mut cancelled = ready(&editor)?;
    assert_eq!(
        cancelled.adopt(
            &mut editor,
            true,
            || stopped.load(Ordering::Acquire),
            |point| {
                if point == CreatedCheckpoint::BeforeManifestCommit {
                    stopped.store(true, Ordering::Release);
                }
                Ok(())
            }
        ),
        Adoption::Refused
    );
    assert!(stopped.load(Ordering::Acquire));
    assert!(editor.workspace.load()? == head);
    assert!(fs::read(&draft_path)? == bytes);

    let mut dirty = ready(&editor)?;
    assert_eq!(editor.add("Fictional dirty state"), 0);
    assert_eq!(
        dirty.adopt(&mut editor, true, || false, |_| Ok(())),
        Adoption::Refused
    );
    editor.lock();
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    let mut locked = ready(&editor)?;
    editor.lock();
    assert_ne!(editor.reopen_read_only(PASSWORD), 0);
    assert_eq!(
        locked.adopt(&mut editor, true, || false, |_| Ok(())),
        Adoption::Refused
    );
    editor.lock();
    assert_ne!(editor.resume_editing(PASSWORD), 0);

    let workspace_path = editor.workspace.path().to_owned();
    let known: std::collections::BTreeSet<_> = fs::read_dir(&workspace_path)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<std::io::Result<_>>()?;
    let mut candidate_replaced = ready(&editor)?;
    let fixture_completed = std::sync::atomic::AtomicBool::new(false);
    assert_eq!(
        candidate_replaced.adopt(
            &mut editor,
            true,
            || false,
            |point| {
                if point == CreatedCheckpoint::BeforeManifestCommit {
                    let new = fs::read_dir(&workspace_path)?
                        .filter_map(Result::ok)
                        .find(|entry| {
                            entry.file_name().to_string_lossy().starts_with("created-")
                                && !known.contains(&entry.file_name())
                        })
                        .ok_or_else(|| {
                            std::io::Error::other("Synthetic fixture generation missing")
                        })?;
                    let old = workspace_path.join("fixture-replaced-generation");
                    fs::rename(new.path(), &old)?;
                    fs::copy(&old, new.path())?;
                    fixture_completed.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                Ok(())
            }
        ),
        Adoption::Refused
    );
    assert!(
        fixture_completed.load(std::sync::atomic::Ordering::Relaxed),
        "Synthetic fixture setup failed before the expected refusal"
    );
    assert!(editor.workspace.load()? == head);
    assert!(fs::read(&draft_path)? == bytes);

    let mut substituted = ready(&editor)?;
    let former = editor.workspace.path().join("fixture-original-draft");
    assert_eq!(
        substituted.adopt(
            &mut editor,
            true,
            || false,
            |point| {
                if point == CreatedCheckpoint::BeforeManifestCommit {
                    fs::rename(&draft_path, &former)?;
                    fs::write(&draft_path, &bytes)?;
                    fs::set_permissions(&draft_path, fs::Permissions::from_mode(0o600))?;
                }
                Ok(())
            }
        ),
        Adoption::Refused
    );
    assert!(editor.workspace.load()? == head);
    assert!(fs::read(&draft_path)? == bytes);
    assert!(fs::read(&former)? == bytes);

    let mut stale = ready(&editor)?;
    assert_eq!(editor.add("Fictional later save"), 0);
    editor.save()?;
    let latest = editor.workspace.load()?;
    assert_eq!(
        stale.adopt(&mut editor, true, || false, |_| Ok(())),
        Adoption::Refused
    );
    assert!(editor.workspace.load()? == latest);
    Ok(())
}

#[test]
fn recovery_adoption_reports_uncertain_after_rename_and_reopens_the_verified_manifest(
) -> std::io::Result<()> {
    let (editor, _cleanup) = fixture(PASSWORD)?;
    let mut editor = save_draft(editor);
    let base = editor.workspace.load()?;
    let (candidate, offset) = editor.workspace.read_current_recovery(&base)?;
    let mut review = ready(&editor)?;
    assert_eq!(
        review.adopt(
            &mut editor,
            true,
            || false,
            |point| {
                if point == CreatedCheckpoint::AfterManifestCommit {
                    return Err(io::Error::other(
                        "fixture injected post-rename sync failure",
                    ));
                }
                Ok(())
            }
        ),
        Adoption::Uncertain
    );
    assert_eq!(editor.session(), 0);
    let newest = editor.workspace.load()?;
    assert!(
        newest.snapshot.bytes
            == *candidate
                .bytes
                .get(offset..)
                .ok_or_else(|| std::io::Error::other("Locate synthetic recovery fixture"))?
    );
    assert!(editor.workspace.read_recovery(&newest)?.0 == candidate);
    editor.latest = Some(newest);
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    assert!(retained_draft_matches_head(&editor));
    Ok(())
}

const ADOPTION_CHILD: &str =
    "created_vault::recovery_candidate_review::tests::recovery_adoption_interruption_child";
const ADOPTION_FIXTURE: &str = "COMMONSAFE_RECOVERY_ADOPTION_FIXTURE";

#[test]
#[ignore = "run only as the synthetic atomic adoption subprocess"]
fn recovery_adoption_interruption_child() -> std::io::Result<()> {
    let Ok(binding) = std::env::var(ADOPTION_FIXTURE) else {
        return Ok(());
    };
    let mut values = binding.split(':');
    let library = Arc::new(CreatedLibrary::open_test(
        Uuid::parse_str(
            values
                .next()
                .ok_or_else(|| std::io::Error::other("Missing synthetic fixture identifier"))?,
        )
        .map_err(std::io::Error::other)?,
    )?);
    let vault = Uuid::parse_str(
        values
            .next()
            .ok_or_else(|| std::io::Error::other("Missing synthetic fixture identifier"))?,
    )
    .map_err(std::io::Error::other)?;
    let target = match values
        .next()
        .ok_or_else(|| std::io::Error::other("Missing synthetic fixture checkpoint"))?
    {
        "before" => CreatedCheckpoint::BeforeManifestCommit,
        "after" => CreatedCheckpoint::AfterManifestCommit,
        _ => panic!("invalid interruption checkpoint"),
    };
    let mut editor = CreatedVault::open_store(CreatedStore::in_library(library, vault)?, PASSWORD)?;
    let result = ready(&editor)?.adopt(
        &mut editor,
        true,
        || false,
        |point| {
            if point == target {
                // SAFETY: getpid takes no arguments and returns this fixture process ID.
                let pid = unsafe { libc::getpid() };
                // SAFETY: The target is this synthetic subprocess only; SIGKILL is a valid
                // signal and no user pointer is passed.
                assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
                loop {
                    std::thread::park();
                }
            }
            Ok(())
        },
    );
    panic!("fixture child missed interruption checkpoint: {result:?}");
}

#[test]
fn recovery_adoption_restart_converges_on_old_or_new_manifest_across_replace() -> std::io::Result<()>
{
    use crate::created_vault::crash_tests::ChildGuard;
    use std::{
        os::unix::process::ExitStatusExt,
        process::{Command, Stdio},
    };
    for phase in ["before", "after"] {
        let (editor, library, _cleanup) = named_fixture(PASSWORD)?;
        let editor = save_draft(editor);
        let base = editor.workspace.load()?;
        let (candidate, offset) = editor.workspace.read_current_recovery(&base)?;
        let binding = format!(
            "{}:{}:{phase}",
            library
                .test_id()
                .ok_or_else(|| std::io::Error::other("Read synthetic fixture library ID"))?,
            editor.workspace.id()
        );
        let mut child = ChildGuard(
            Command::new(std::env::current_exe()?)
                .args(["--ignored", "--exact", ADOPTION_CHILD])
                .env(ADOPTION_FIXTURE, binding)
                .stdout(Stdio::null())
                .spawn()?,
        );
        assert_eq!(child.wait_bounded()?.signal(), Some(libc::SIGKILL));
        let reopened = CreatedVault::open_store(unopened_store(&editor, &library)?, PASSWORD)?;
        let current = reopened.workspace.load()?;
        let (retained, _) = reopened.workspace.read_recovery(&current)?;
        assert!(retained == candidate);
        let original = editor
            .workspace
            .path()
            .join(base.name.to_str().map_err(|error| {
                std::io::Error::other(format!("Read synthetic fixture name: {error}"))
            })?);
        assert!(fs::read(original)? == base.snapshot.bytes);
        if phase == "before" {
            assert!(current == base);
            assert!(Review::open(&reopened, reopened.session()).is_some());
            assert!(!retained_draft_matches_head(&reopened));
        } else {
            assert!(
                current.name != base.name
                    && current.snapshot.bytes
                        == *candidate
                            .bytes
                            .get(offset..)
                            .ok_or_else(|| std::io::Error::other(
                                "Locate synthetic recovery fixture"
                            ))?
            );
            assert!(retained_draft_matches_head(&reopened));
        }
        println!(
            "PASS recovery adoption process interrupted {phase} manifest replacement and reopened"
        );
    }
    Ok(())
}
