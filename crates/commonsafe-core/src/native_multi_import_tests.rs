use super::*;
use crate::created_vault::{CreatedLibrary, CreatedStore};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Fixture {
    editors: [CreatedVault; 3],
    groups: [[u8; 16]; 3],
    _directory: Scratch,
}

impl Fixture {
    fn new() -> Self {
        let library = Arc::new(CreatedLibrary::new_test().unwrap());
        let directory = Scratch(PathBuf::from(format!(
            "/private/tmp/commonsafe-library-test.{}",
            library.test_id().unwrap()
        )));
        let editors = std::array::from_fn(|index| {
            let mut editor = CreatedVault::new_with(
                || {
                    CreatedStore::initialize_in_library(
                        library.clone(),
                        &format!("Fictional route {index}"),
                    )
                },
                "Fictional publication fixture only",
            )
            .unwrap();
            assert_eq!(editor.add("Fictional retained entry"), 0);
            editor.save().unwrap();
            editor
        });
        let groups = editors.each_ref().map(|editor| {
            with_session_result(editor.session(), |vault| {
                Some(vault.db.root().id().uuid().into_bytes())
            })
            .unwrap()
        });
        Self {
            editors,
            groups,
            _directory: directory,
        }
    }

    fn bindings(&self) -> [LiveBinding<'_>; 3] {
        std::array::from_fn(|index| LiveBinding {
            editor: &self.editors[index],
            session: self.editors[index].session(),
            group: self.groups[index],
        })
    }

    fn heads(&self) -> [Committed; 3] {
        self.editors
            .each_ref()
            .map(|editor| editor.workspace.load().unwrap())
    }

    fn earlier_draft(&self, heads: &[Committed; 3]) -> Vec<u8> {
        self.editors[0]
            .workspace
            .read_current_recovery(&heads[0])
            .unwrap()
            .0
            .bytes
    }

    fn verify(&self, heads: [Committed; 3], earlier: Vec<u8>, reports: Vec<(usize, u32)>) {
        assert_eq!(reports, [(0, 1), (1, 2)]);
        assert_eq!(self.heads(), heads);
        assert_eq!(self.earlier_draft(&heads), earlier);
        for index in [1, 2] {
            assert!(self.editors[index]
                .workspace
                .recovery_slot_empty(&heads[index]));
        }
    }
}

const CHOICES: [u8; 5] = [5, 0, 0, 3, 1];

#[test]
fn native_multi_import_refuses_dirty_scope_after_sealing_without_revision_change() {
    for dirty in [0, 1] {
        let fixture = Fixture::new();
        let heads = fixture.heads();
        let bindings = fixture.bindings();
        let mut batch = Batch::open(&bindings, 1).unwrap();
        let mut reports = Vec::new();
        let mut earlier = Vec::new();
        let handle = bindings[dirty].session;
        let revision = with_session_result(handle, |live| live.app_owned_revision);
        let result = batch.stage(
            &bindings,
            &CHOICES,
            || false,
            |index, status| {
                reports.push((index, status));
                if (index, status) == (0, 1) {
                    earlier = fixture.earlier_draft(&heads);
                    assert_eq!(crate::created_model::add(handle, "Fictional dirty edit"), 0);
                    assert_eq!(
                        with_session_result(handle, |live| live.app_owned_revision),
                        revision
                    );
                }
            },
            |_| {},
        );
        assert!(result.is_none());
        fixture.verify(heads, earlier, reports);
    }
}

#[test]
fn native_multi_import_refuses_if_source_lock_begins_after_later_route_flush() {
    let fixture = Fixture::new();
    let heads = fixture.heads();
    let bindings = fixture.bindings();
    let source_handle = bindings[0].session;
    let source = Arc::clone(
        crate::SESSIONS
            .lock()
            .unwrap()
            .open
            .get(&source_handle)
            .unwrap(),
    );
    let mut batch = Batch::open(&bindings, 1).unwrap();
    let mut reports = Vec::new();
    let mut earlier = Vec::new();
    std::thread::scope(|threads| {
        let result = batch.stage(
            &bindings,
            &CHOICES,
            || false,
            |index, status| {
                reports.push((index, status));
                if (index, status) == (0, 1) {
                    earlier = fixture.earlier_draft(&heads);
                }
            },
            |index| {
                if index == 1 {
                    threads.spawn(move || crate::commonsafe_lock(source_handle));
                    let deadline = Instant::now() + Duration::from_secs(5);
                    while !source.closing.load(Ordering::Acquire) {
                        assert!(Instant::now() < deadline, "source lock did not start");
                        std::thread::yield_now();
                    }
                }
            },
        );
        assert!(result.is_none());
    });
    fixture.verify(heads, earlier, reports);
}
