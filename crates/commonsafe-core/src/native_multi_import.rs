//! Private three-route fixture. Its route labels are never write authority.
#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::super::{staging, Table};
use super::*;
use crate::{group_is_live, Vault, VisitScope, SESSIONS, VISITING};
use std::sync::atomic::Ordering;

const COLUMNS: [Column<'static>; 8] = [
    Column::Title,
    Column::Url,
    Column::Username,
    Column::Password,
    Column::Notes,
    Column::BoundGroup,
    Column::Vault,
    Column::Custom {
        name: "Recovery Code",
        protected: true,
    },
];

#[repr(C)]
pub struct Binding {
    editor: *const CreatedVault,
    session: u64,
    group: [u8; 16],
}

struct Target {
    authorization: staging::Authorized,
    route: staging::Route,
    base: Committed,
    session: u64,
}

struct Batch {
    source: Scope,
    table: Table,
    rows: Vec<(usize, u32)>,
    targets: [Target; 3],
    attempted: bool,
}

type Report = extern "C" fn(*mut c_void, u32, u32, u32);

struct LiveBinding<'a> {
    editor: &'a CreatedVault,
    session: u64,
    group: [u8; 16],
}

/// # Safety
/// Each non-null editor must be a live, aligned CreatedVault readable for the
/// bindings' borrow, with no concurrent mutation or release.
unsafe fn live_bindings(bindings: &[Binding; 3]) -> Option<[LiveBinding<'_>; 3]> {
    let convert = |binding: &Binding| {
        // SAFETY: The caller provides live, shared editor borrows for all three records.
        let editor = unsafe { binding.editor.as_ref() }?;
        Some(LiveBinding {
            editor,
            session: binding.session,
            group: binding.group,
        })
    };
    Some([
        convert(&bindings[0])?,
        convert(&bindings[1])?,
        convert(&bindings[2])?,
    ])
}

fn with_publication_sessions<T>(
    source: u64,
    target: u64,
    action: impl FnOnce(&Vault, &Vault, &AtomicBool, &AtomicBool) -> Option<T> + std::panic::UnwindSafe,
) -> Option<T> {
    if source == target {
        return with_session_state(source, |vault, closing| {
            action(vault, vault, closing, closing)
        });
    }
    if VISITING.get() {
        return None;
    }
    std::panic::catch_unwind(|| {
        let (source_session, target_session) = {
            let sessions = SESSIONS.lock().ok()?;
            (
                Arc::clone(sessions.open.get(&source)?),
                Arc::clone(sessions.open.get(&target)?),
            )
        };
        let source_closing = &source_session.closing;
        let target_closing = &target_session.closing;
        let closing =
            || source_closing.load(Ordering::Acquire) || target_closing.load(Ordering::Acquire);
        if closing() {
            return None;
        }
        // Every two-session operation acquires the smaller handle first. Do not
        // hold the registry while waiting for a vault or reenter it from callbacks.
        let (source_live, target_live) = if source < target {
            (
                source_session.vault.lock().ok()?,
                target_session.vault.lock().ok()?,
            )
        } else {
            let target_live = target_session.vault.lock().ok()?;
            (source_session.vault.lock().ok()?, target_live)
        };
        if closing() {
            return None;
        }
        VISITING.set(true);
        let _scope = VisitScope;
        let result = action(
            source_live.as_ref()?,
            target_live.as_ref()?,
            source_closing,
            target_closing,
        )?;
        (!closing()).then_some(result)
    })
    .ok()
    .flatten()
}

fn matches_saved_model(
    live: &Vault,
    base: &Committed,
    stopped: impl FnMut() -> bool,
) -> Option<()> {
    let saved = Vault {
        db: Vault::parse_bounded(
            &base.snapshot.bytes,
            live.write_key()?.clone(),
            stopped,
            true,
        )
        .ok()?,
        save_key: None,
        app_owned_revision: None,
    };
    (saved.db == live.db).then_some(())
}

impl Batch {
    #[deny(clippy::indexing_slicing)]
    fn open(bindings: &[LiveBinding<'_>; 3], fixture: u32) -> Option<Self> {
        let editors = bindings.each_ref().map(|binding| binding.editor);
        let (bytes, format) = match fixture {
            1 => (
                include_bytes!("../../../fixtures/native-multi-import/routes.csv").as_slice(),
                Format::Csv,
            ),
            2 => (
                include_bytes!("../../../fixtures/native-multi-import/routes.tsv").as_slice(),
                Format::Tsv,
            ),
            _ => return None,
        };
        let [first, ..] = bindings;
        let source = Scope::bind(first.editor, first.session, bytes)?;
        let mut table = Table::parse(&source.file.read().ok()?, format).ok()?;
        let mut targets = Vec::new();
        let mut names = Vec::new();
        for (editor, binding) in editors.into_iter().zip(bindings) {
            let id = editor.workspace.id();
            if !editor.workspace.is_test_library()
                || editor.session() != binding.session
                || targets
                    .iter()
                    .any(|target: &Target| target.route.vault == id)
            {
                return None;
            }
            let group = GroupId::from_uuid(Uuid::from_bytes(binding.group));
            let name = with_session_result(binding.session, |vault| {
                if !group_is_live(&vault.db, group) {
                    return None;
                }
                Some(vault.db.group(group)?.name.clone())
            })?;
            names.push(name);
            targets.push(Target {
                authorization: staging::Authorized::bind(editor).ok()?,
                route: staging::Route { vault: id, group },
                base: editor.workspace.load().ok()?,
                session: binding.session,
            });
        }
        for row in &mut table.rows {
            let [_, _, _, _, _, group, route_label, _] = row.as_mut_slice() else {
                return None;
            };
            let index = route(route_label.as_str())?;
            // Replace routing metadata only. Group authority comes from the
            // bound UUID and exact live name, never from the spreadsheet.
            *group = zeroize::Zeroizing::new(names.get(index)?.clone());
        }
        let rows = table
            .preview(&COLUMNS)
            .ok()?
            .into_iter()
            .zip(&table.rows)
            .map(|(row, values)| {
                let [_, url, username, password, _, _, route_label, _] = values.as_slice() else {
                    return None;
                };
                let index = route(route_label.as_str())?;
                let binding = bindings.get(index)?;
                let existing = with_session_result(binding.session, |vault| {
                    Some(vault.db.iter_all_entries().any(|entry| {
                        group_is_live(&vault.db, entry.parent_id())
                            && entry.get_url() == Some(url.as_str())
                            && entry.get_username() == Some(username.as_str())
                    }))
                })?;
                let flags = u32::from(row.incomplete_identity || password.is_empty())
                    | (u32::from(row.cells.iter().any(|cell| cell.formula_like)) << 1)
                    | (u32::from(existing || row.duplicate_of.is_some() || row.competing_values)
                        << 2)
                    | 32;
                Some((index, flags))
            })
            .collect::<Option<_>>()?;
        let batch = Self {
            source,
            table,
            rows,
            targets: targets.try_into().ok()?,
            attempted: false,
        };
        batch.current(bindings, editors).then_some(batch)
    }

    fn current(&self, bindings: &[LiveBinding<'_>; 3], editors: [&CreatedVault; 3]) -> bool {
        let [source_editor, ..] = editors;
        self.source.current(source_editor)
            && self
                .targets
                .iter()
                .zip(bindings)
                .zip(editors)
                .all(|((target, binding), editor)| {
                    target.route.group.uuid().as_bytes() == &binding.group
                        && target.session == binding.session
                        && target.authorization.matches(editor)
                })
    }

    fn stage(
        &mut self,
        bindings: &[LiveBinding<'_>; 3],
        choices: &[u8],
        cancel: impl Fn() -> bool + std::panic::RefUnwindSafe,
        mut report: impl FnMut(usize, u32),
        flushed: impl Fn(usize) + std::panic::RefUnwindSafe,
    ) -> Option<()> {
        let editors = bindings.each_ref().map(|binding| binding.editor);
        if self.attempted
            || cancel()
            || !self.current(bindings, editors)
            || choices.len() != self.rows.len()
        {
            return None;
        }
        self.attempted = true;
        let [source_editor, ..] = editors;
        let mut selected = [false; 3];
        let decisions = choices
            .iter()
            .zip(&self.rows)
            .map(|(&choice, &(index, flags))| {
                if choice == 0 {
                    return Some(staging::Decision::Skip);
                }
                if choice & 1 == 0
                    || choice & !7 != 0
                    || flags & 1 != 0
                    || (u32::from(choice) & flags & 6) != (flags & 6)
                {
                    return None;
                }
                *selected.get_mut(index)? = true;
                Some(staging::Decision::Add {
                    route: self.targets.get(index)?.route,
                    literal: choice & 2 != 0,
                    separate: choice & 4 != 0,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let mut authorizations = Vec::new();
        for (index, ((editor, target), chosen)) in
            editors.iter().zip(&self.targets).zip(selected).enumerate()
        {
            if chosen {
                if !editor.workspace.recovery_slot_empty(&target.base) {
                    report(index, 2);
                    return None;
                }
                authorizations.push(staging::Authorized::bind(editor).ok()?);
            }
        }
        let review =
            staging::Review::new(&self.table, &COLUMNS, &decisions, &authorizations).ok()?;
        let stages = review.stage_checked(&editors, &cancel).ok()?;
        if !self.current(bindings, editors) {
            return None;
        }
        for (index, stage) in selected
            .into_iter()
            .enumerate()
            .filter_map(|(index, chosen)| chosen.then_some(index))
            .zip(stages)
        {
            let target = self.targets.get(index)?;
            let editor = *editors.get(index)?;
            if cancel() {
                return None;
            }
            if stage.vault != target.route.vault
                || !self.source.current(source_editor)
                || !target.authorization.matches(editor)
                || !editor.workspace.recovery_slot_empty(&target.base)
            {
                report(index, 2);
                return None;
            }
            let published = AtomicBool::new(false);
            let result = with_publication_sessions(
                self.source.session,
                target.session,
                |source_live, target_live, source_closing, target_closing| {
                    if source_live.app_owned_revision != Some(self.source.revision)
                        || !target.authorization.matches_revision(target_live)
                    {
                        return None;
                    }
                    let closing = || {
                        source_closing.load(Ordering::Acquire)
                            || target_closing.load(Ordering::Acquire)
                    };
                    let stopped = || closing() || cancel() || closing();
                    matches_saved_model(source_live, &self.source.base, stopped)?;
                    if index != 0 {
                        matches_saved_model(target_live, &target.base, stopped)?;
                    } else if self.source.base != target.base {
                        return None;
                    }

                    let write = || {
                        editor.workspace.write_recovery_observed(
                            &target.base,
                            &stage.bytes,
                            || stopped() || self.source.file.read().is_err() || closing(),
                            || flushed(index),
                            || published.store(true, Ordering::Release),
                        )
                    };
                    // For distinct workspaces hold the exact source head lease until
                    // the target publication finishes. Leases refuse contention.
                    if index == 0 {
                        write().ok()
                    } else {
                        source_editor
                            .workspace
                            .with_committed_head(&self.source.base, write)
                            .ok()
                    }
                },
            );
            if result.is_none() {
                // A failed sync or revocation after rename leaves an uncertain draft.
                report(
                    index,
                    if published.load(Ordering::Acquire) {
                        3
                    } else {
                        2
                    },
                );
                return None;
            }
            report(index, 1);
        }
        Some(())
    }
}

fn route(label: &str) -> Option<usize> {
    ["Family", "Ryland", "Homelab"]
        .iter()
        .position(|expected| *expected == label)
}

/// Opens a private review. The returned handle belongs to the caller.
///
/// # Safety
/// Non-null bindings must point to three initialized, aligned bindings. Their
/// non-null editors must remain valid shared CreatedVault borrows until return.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_batch_open(
    bindings: *const [Binding; 3],
    fixture: u32,
) -> *mut c_void {
    // SAFETY: A non-null pointer is a shared borrow of the initialized three-record array.
    let Some(bindings) = (unsafe { bindings.as_ref() }) else {
        return std::ptr::null_mut();
    };
    // SAFETY: Each non-null editor is a live shared borrow as required by this ABI.
    let Some(bindings) = (unsafe { live_bindings(bindings) }) else {
        return std::ptr::null_mut();
    };
    Batch::open(&bindings, fixture).map_or(std::ptr::null_mut(), |batch| {
        Box::into_raw(Box::new(batch)).cast()
    })
}

/// # Safety
/// A non-null handle must be the uniquely owned result of batch open, with
/// no in-flight borrows. Close consumes it exactly once.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_batch_close(handle: *mut c_void) {
    if !handle.is_null() {
        // SAFETY: The caller transfers the sole owning pointer from batch_open.
        drop(unsafe { Box::from_raw(handle.cast::<Batch>()) });
    }
}

/// # Safety
/// Non-null handle and bindings must remain immutable and live for the call,
/// with the correct Batch type and three initialized bindings whose non-null
/// editors are live shared CreatedVault borrows. The synchronous callback
/// must accept context and may not release or mutate any borrowed object.
/// Discard provisional visitor output on any nonzero return.
#[no_mangle]
#[deny(clippy::cast_possible_truncation)]
pub unsafe extern "C" fn commonsafe_synthetic_batch_rows(
    handle: *const c_void,
    bindings: *const [Binding; 3],
    context: *mut c_void,
    report: Option<Report>,
) -> i32 {
    let (Some(batch), Some(bindings), Some(report)) = (
        // SAFETY: A non-null handle is a live shared Batch borrow for this call.
        unsafe { handle.cast::<Batch>().as_ref() },
        // SAFETY: The caller keeps the aligned three-binding array live and immutable.
        unsafe { bindings.as_ref() },
        report,
    ) else {
        return 1;
    };
    // SAFETY: Each non-null editor is a live shared borrow as required by this ABI.
    let Some(bindings) = (unsafe { live_bindings(bindings) }) else {
        return 1;
    };
    let editors = bindings.each_ref().map(|binding| binding.editor);
    if !batch.current(&bindings, editors) {
        return 1;
    }
    for (index, &(route, flags)) in batch.rows.iter().enumerate() {
        let (Ok(index), Ok(route)) = (u32::try_from(index), u32::try_from(route)) else {
            return 1;
        };
        report(context, index, route, flags);
    }
    0
}

/// Reports durable staging, refusal before publication, or uncertainty after
/// publication for attempted routes. Earlier drafts survive an overall error.
///
/// # Safety
/// A non-null handle must be an exclusive, live Batch borrow. Non-null bindings
/// and their editors must meet batch_rows’ contract. A non-null choices buffer
/// must contain count readable, immutable bytes for the call. Both synchronous
/// callbacks must accept context and may not access the batch or mutate, release,
/// or reenter any borrowed editor or session.
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_batch_stage(
    handle: *mut c_void,
    bindings: *const [Binding; 3],
    choices: *const u8,
    count: usize,
    confirmed: i32,
    context: *mut c_void,
    cancel: Option<crate::CancelCheck>,
    report: Option<Report>,
) -> i32 {
    let (Some(batch), Some(bindings), Some(report)) = (
        // SAFETY: The caller guarantees a non-null handle is borrowed exclusively.
        unsafe { handle.cast::<Batch>().as_mut() },
        // SAFETY: The caller keeps the aligned three-binding array live and immutable.
        unsafe { bindings.as_ref() },
        report,
    ) else {
        return 1;
    };
    if confirmed != 1 || choices.is_null() || count != batch.rows.len() {
        return 1;
    }
    // SAFETY: Each non-null editor is a live shared borrow as required by this ABI.
    let Some(bindings) = (unsafe { live_bindings(bindings) }) else {
        return 1;
    };
    let cancelled = || cancel.is_some_and(|check| check(context) != 0);
    batch
        .stage(
            &bindings,
            // SAFETY: Choices are non-null, bounded by the reviewed row count,
            // and the caller guarantees count initialized bytes until return.
            unsafe { std::slice::from_raw_parts(choices, count) },
            cancelled,
            |route, status| {
                if let Ok(route) = u32::try_from(route) {
                    report(context, route, status, 0);
                }
            },
            |_| {},
        )
        .map_or(1, |()| 0)
}

#[cfg(test)]
#[path = "native_multi_import_tests.rs"]
mod tests;
