use super::super::super::tests::FixtureResult;
use super::*;
use crate::created_vault::{CreatedLibrary, CreatedStore};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        crate::report_fixture_cleanup(std::fs::remove_dir_all(&self.0), module_path!());
    }
}

struct Fixture {
    editors: [CreatedVault; 3],
    groups: [[u8; 16]; 3],
    _directory: Scratch,
}

impl Fixture {
    fn new() -> std::io::Result<Self> {
        let library = Arc::new(CreatedLibrary::new_test().fixture("Create route fixture library")?);
        let directory = Scratch(PathBuf::from(format!(
            "/private/tmp/commonsafe-library-test.{}",
            library.test_id().fixture("Read route fixture library ID")?
        )));
        let editor = |index| -> std::io::Result<_> {
            let mut editor = CreatedVault::new_with(
                || {
                    CreatedStore::initialize_in_library(
                        library.clone(),
                        &format!("Fictional route {index}"),
                    )
                },
                "Fictional publication fixture only",
            )
            .fixture("Create route fixture vault")?;
            assert_eq!(editor.add("Fictional retained entry"), 0);
            editor.save().fixture("Save route fixture vault")?;
            Ok(editor)
        };
        let editors = [editor(0)?, editor(1)?, editor(2)?];
        let group = |editor: &CreatedVault| {
            with_session_result(editor.session(), |vault| {
                Some(vault.db.root().id().uuid().into_bytes())
            })
            .fixture("Read route fixture group")
        };
        let groups = [
            group(&editors[0])?,
            group(&editors[1])?,
            group(&editors[2])?,
        ];
        Ok(Self {
            editors,
            groups,
            _directory: directory,
        })
    }

    fn bindings(&self) -> [LiveBinding<'_>; 3] {
        let [first, second, third] = self.editors.each_ref();
        let [first_group, second_group, third_group] = self.groups;
        [
            (first, first_group),
            (second, second_group),
            (third, third_group),
        ]
        .map(|(editor, group)| LiveBinding {
            editor,
            session: editor.session(),
            group,
        })
    }

    fn heads(&self) -> std::io::Result<[Committed; 3]> {
        let [first, second, third] = self.editors.each_ref();
        let load = |editor: &CreatedVault| {
            editor
                .workspace
                .load()
                .fixture("Read synthetic fixture head")
        };
        Ok([load(first)?, load(second)?, load(third)?])
    }

    fn earlier_draft(&self, heads: &[Committed; 3]) -> std::io::Result<Vec<u8>> {
        let (draft, _) = self.editors[0]
            .workspace
            .read_current_recovery(&heads[0])
            .fixture("Read earlier synthetic draft")?;
        Ok(draft.bytes)
    }

    fn verify(
        &self,
        heads: [Committed; 3],
        earlier: Vec<u8>,
        reports: Vec<(usize, u32)>,
    ) -> std::io::Result<()> {
        assert_eq!(reports, [(0, 1), (1, 2)]);
        assert_eq!(self.heads()?, heads);
        assert_eq!(self.earlier_draft(&heads)?, earlier);
        let [_, second, third] = self.editors.each_ref();
        let [_, second_head, third_head] = &heads;
        for (editor, head) in [(second, second_head), (third, third_head)] {
            assert!(editor.workspace.recovery_slot_empty(head));
        }
        Ok(())
    }
}

const CHOICES: [u8; 5] = [5, 0, 0, 3, 1];

#[test]
fn native_multi_import_refuses_dirty_scope_after_sealing_without_revision_change(
) -> std::io::Result<()> {
    for dirty in [0, 1] {
        let fixture = Fixture::new()?;
        let heads = fixture.heads()?;
        let bindings = fixture.bindings();
        let mut batch = Batch::open(&bindings, 1).fixture("Open route fixture batch")?;
        let mut reports = Vec::new();
        let mut earlier = None;
        let handle = bindings
            .get(dirty)
            .fixture("Find synthetic fixture binding")?
            .session;
        let revision = with_session_result(handle, |live| live.app_owned_revision);
        let result = batch.stage(
            &bindings,
            &CHOICES,
            || false,
            |index, status| {
                reports.push((index, status));
                if (index, status) == (0, 1) {
                    earlier = Some(fixture.earlier_draft(&heads));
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
        fixture.verify(
            heads,
            earlier.fixture("Capture earlier synthetic draft")??,
            reports,
        )?;
    }
    Ok(())
}

#[test]
fn native_multi_import_refuses_if_source_lock_begins_after_later_route_flush() -> std::io::Result<()>
{
    let fixture = Fixture::new()?;
    let heads = fixture.heads()?;
    let bindings = fixture.bindings();
    let source_handle = bindings[0].session;
    let source = Arc::clone(
        crate::SESSIONS
            .lock()
            .fixture("Access fictional session registry")?
            .open
            .get(&source_handle)
            .fixture("Find exact fictional source session")?,
    );
    let mut batch = Batch::open(&bindings, 1).fixture("Open route fixture batch")?;
    let mut reports = Vec::new();
    let mut earlier = None;
    std::thread::scope(|threads| {
        let result = batch.stage(
            &bindings,
            &CHOICES,
            || false,
            |index, status| {
                reports.push((index, status));
                if (index, status) == (0, 1) {
                    earlier = Some(fixture.earlier_draft(&heads));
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
    fixture.verify(
        heads,
        earlier.fixture("Capture earlier synthetic draft")??,
        reports,
    )?;
    Ok(())
}
