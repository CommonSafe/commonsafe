use super::{AttachmentId, CustomIconId, Entry, EntryId, EntryMut, Icon};
use crate::db::CustomDataValue;
use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
};

#[cfg(feature = "save_kdbx4")]
use {super::super::wipe::wipe_entry, crate::db::Value, zeroize::Zeroize};

type Links = HashSet<(EntryId, Option<usize>)>;
type LinkPlan<K> = HashMap<K, Vec<Option<usize>>>;
type EntryLinkPlan = (LinkPlan<AttachmentId>, LinkPlan<CustomIconId>);

impl Entry {
    /// Subtract a conservative budget for this version's owned fields and
    /// reference names. Attachment and icon payloads stay in the shared pools.
    pub fn charge_history_budget(&self, budget: &mut usize) -> Option<()> {
        let mut charge = |bytes: usize| {
            *budget = budget.checked_sub(bytes.checked_add(64)?)?;
            Some(())
        };
        charge(std::mem::size_of::<Self>())?;
        for (name, value) in &self.fields {
            charge(name.len())?;
            charge(value.get().len())?;
        }
        for (name, item) in &self.custom_data {
            charge(name.len())?;
            match &item.value {
                Some(CustomDataValue::String(value)) => charge(value.len())?,
                Some(CustomDataValue::Binary(value)) => charge(value.len())?,
                None => {}
            }
        }
        for name in self.attachments.keys().chain(&self.tags) {
            charge(name.len())?;
        }
        if let Some(url) = &self.override_url {
            charge(url.len())?;
        }
        if let Some(auto) = &self.autotype {
            if let Some(sequence) = &auto.default_sequence {
                charge(sequence.len())?;
            }
            for rule in &auto.associations {
                charge(rule.window.len())?;
                charge(rule.sequence.len())?;
            }
        }
        Some(())
    }

    /// Whether restoring this version would change the live item's content.
    /// Activity timestamps and group context do not participate in this comparison.
    pub fn history_restore_needed(&self, index: usize) -> Option<bool> {
        let selected = self.history.as_ref()?.entries.get(index)?;
        Some(
            self.fields != selected.fields
                || self.autotype != selected.autotype
                || self.tags != selected.tags
                || self.custom_data != selected.custom_data
                || self.icon != selected.icon
                || self.foreground_color != selected.foreground_color
                || self.background_color != selected.background_color
                || self.override_url != selected.override_url
                || self.quality_check != selected.quality_check
                || self.attachments != selected.attachments
                || self.times.expires != selected.times.expires
                || self.times.expiry != selected.times.expiry,
        )
    }
}

fn checked_plan<'a, K: Copy + Eq + Hash + 'a>(
    id: EntryId,
    mut expected: HashSet<(K, Option<usize>)>,
    pool: impl Iterator<Item = (K, &'a Links)>,
    map_index: impl Fn(Option<usize>, &mut Vec<Option<usize>>) -> Option<()>,
) -> Option<LinkPlan<K>> {
    let mut shifted = LinkPlan::<K>::new();
    for (key, links) in pool {
        for &(_, index) in links.iter().filter(|(owner, _)| *owner == id) {
            if !expected.remove(&(key, index)) {
                return None;
            }
            map_index(index, shifted.entry(key).or_default())?;
        }
    }
    expected.is_empty().then_some(shifted)
}

fn install_links<'a, K: Eq + Hash + 'a>(
    id: EntryId,
    plan: LinkPlan<K>,
    pool: impl Iterator<Item = (K, &'a mut Links)>,
) {
    for (key, links) in pool {
        if let Some(positions) = plan.get(&key) {
            links.retain(|(owner, _)| *owner != id);
            links.extend(positions.iter().map(|&index| (id, index)));
        }
    }
}

impl EntryMut<'_> {
    /// Prepend an exact copy of the live entry, preserving the existing
    /// version order and all shared binary and custom icon relationships.
    /// Refuses an inconsistent reference graph for this entry.
    pub fn snapshot_history(&mut self) -> Option<()> {
        self.record_recovery(None).map(|_| ())
    }

    /// Restore a selected historical version's content. Keep the live entry's
    /// identity, group context and activity timestamps. Preserve the old live
    /// content as a recovery record. Returns false for an exact content no-op.
    pub fn restore_history(&mut self, index: usize) -> Option<bool> {
        self.record_recovery(Some(index))
    }

    fn record_recovery(&mut self, restore: Option<usize>) -> Option<bool> {
        if self.history_index.is_some() {
            return None;
        }
        let changed = match restore {
            Some(index) => self.history_restore_needed(index)?,
            None => true,
        };
        let (attachments, icons) = self.checked_links(|index, positions| {
            let after = match index {
                None => 0,
                Some(index) => index.checked_add(1)?,
            };
            positions.push(Some(after));
            if index == restore {
                positions.push(None);
            }
            Some(())
        })?;

        if !changed {
            return Some(false);
        }
        if let Some(index) = restore {
            let mut candidate = self.history.as_ref()?.entries.get(index)?.clone();
            candidate.previous_parent_group = self.previous_parent_group;
            let expiry = candidate.times.expiry;
            let expires = candidate.times.expires;
            candidate.times = self.times.clone();
            candidate.times.expiry = expiry;
            candidate.times.expires = expires;
            let mut recovery = std::mem::replace(&mut **self, candidate);
            let mut history = recovery.history.take().unwrap_or_default();
            history.add_entry(recovery);
            self.history = Some(history);
        } else {
            // Clone only the live record, leaving previous versions in place.
            let mut history = self.history.take().unwrap_or_default();
            history.add_entry((**self).clone());
            self.history = Some(history);
        }
        self.install_links(attachments, icons);
        Some(true)
    }

    fn checked_links(
        &self,
        map_index: impl Fn(Option<usize>, &mut Vec<Option<usize>>) -> Option<()>,
    ) -> Option<EntryLinkPlan> {
        let id = self.id;
        let mut attachments = HashSet::new();
        let mut icons = HashSet::new();
        let prior = self
            .history
            .iter()
            .flat_map(|history| history.entries.iter());
        for (index, version) in std::iter::once((None, &**self)).chain(
            prior
                .enumerate()
                .map(|(index, version)| (Some(index), version)),
        ) {
            if version.id != id
                || version.parent != self.parent
                || (index.is_some() && version.history.is_some())
            {
                return None;
            }
            attachments.extend(version.attachments.values().map(|&key| (key, index)));
            if let Some(Icon::Custom(key)) = version.icon {
                icons.insert((key, index));
            }
        }
        let attachments = checked_plan(
            id,
            attachments,
            self.database
                .attachments
                .iter()
                .map(|(&key, value)| (key, &value.entries)),
            &map_index,
        )?;
        let icons = checked_plan(
            id,
            icons,
            self.database
                .custom_icons
                .iter()
                .map(|(&key, value)| (key, &value.entries)),
            &map_index,
        )?;

        Some((attachments, icons))
    }

    fn install_links(
        &mut self,
        attachments: LinkPlan<AttachmentId>,
        icons: LinkPlan<CustomIconId>,
    ) {
        install_links(
            self.id,
            attachments,
            self.database
                .attachments
                .iter_mut()
                .map(|(&key, value)| (key, &mut value.entries)),
        );
        install_links(
            self.id,
            icons,
            self.database
                .custom_icons
                .iter_mut()
                .map(|(&key, value)| (key, &mut value.entries)),
        );
    }

    /// Permanently remove one version in the draft and collect only payloads
    /// that lost their final reference as a result.
    #[cfg(feature = "save_kdbx4")]
    pub fn remove_history_version(&mut self, position: usize) -> Option<()> {
        if self.history_index.is_some() {
            return None;
        }
        let version = self.history.as_ref()?.entries.get(position)?;
        self.database.validate_kdbx4_attachment_graph()?;
        if let Some(Icon::Custom(icon)) = version.icon {
            self.check_icon_links(icon)?;
        }
        let (attachments, icons) = self.checked_links(|index, positions| {
            match index {
                Some(index) if index == position => {}
                Some(index) if index > position => positions.push(Some(index - 1)),
                _ => positions.push(index),
            }
            Some(())
        })?;
        let mut removed = self.history.as_mut()?.entries.remove(position);
        self.install_links(attachments, icons);
        for id in removed.attachments.values() {
            if self
                .database
                .attachments
                .get(id)
                .is_some_and(|item| item.entries.is_empty())
            {
                if let Some(Value::Unprotected(mut bytes)) =
                    self.database.attachments.remove(id).map(|item| item.data)
                {
                    bytes.zeroize();
                }
            }
        }
        if let Some(Icon::Custom(id)) = removed.icon {
            if self
                .database
                .custom_icons
                .get(&id)
                .is_some_and(|icon| icon.entries.is_empty() && icon.groups.is_empty())
            {
                if let Some(mut icon) = self.database.custom_icons.remove(&id) {
                    icon.name.zeroize();
                    icon.data.zeroize();
                }
            }
        }
        wipe_entry(&mut removed);
        Some(())
    }

    #[cfg(feature = "save_kdbx4")]
    fn check_icon_links(&self, id: CustomIconId) -> Option<()> {
        let icon = self.database.custom_icons.get(&id)?;
        let expected_groups: HashSet<_> = self
            .database
            .groups
            .iter()
            .filter_map(|(&group_id, group)| {
                (group.icon == Some(Icon::Custom(id))).then_some(group_id)
            })
            .collect();
        if icon.groups != expected_groups {
            return None;
        }
        let mut expected_entries = Links::new();
        for (&entry_id, entry) in &self.database.entries {
            if entry.icon == Some(Icon::Custom(id)) {
                expected_entries.insert((entry_id, None));
            }
            for (index, version) in entry
                .history
                .iter()
                .flat_map(|history| history.entries.iter())
                .enumerate()
            {
                if version.icon == Some(Icon::Custom(id)) {
                    expected_entries.insert((entry_id, Some(index)));
                }
            }
        }
        (icon.entries == expected_entries).then_some(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{db::Value, Database, DatabaseKey};

    #[test]
    fn snapshot_history_reindexes_aliases_and_rejects_inconsistent_links() {
        let mut db = Database::new();
        let mut root = db.root_mut();
        let mut entry = root.add_entry();
        let id = entry.id();
        let attachment = entry
            .add_attachment("first", Value::protected(vec![0, 8, 255]))
            .id();
        entry.attachments.insert("alias".into(), attachment);
        entry.snapshot_history().unwrap();
        entry.rename_attachment("first", "renamed");
        entry.snapshot_history().unwrap();
        assert!(db.checked_kdbx4_attachment_layout().is_some());
        let mut ciphertext = Vec::new();
        let key = DatabaseKey::new().with_password("synthetic snapshot aliases");
        db.save(&mut ciphertext, key.clone()).unwrap();
        let reopened = Database::open(&mut ciphertext.as_slice(), key).unwrap();
        assert_eq!(reopened, db);
        let entry = reopened.entry(id).unwrap();
        let newest = entry.historical(0).unwrap();
        let oldest = entry.historical(1).unwrap();
        for (version, other) in [(newest, "renamed"), (oldest, "first")] {
            assert_eq!(
                version.attachment_by_name("alias").unwrap().id(),
                attachment
            );
            assert_eq!(version.attachment_by_name(other).unwrap().id(), attachment);
            let payload = version.attachment_by_name("alias").unwrap();
            assert!(payload.data.is_protected());
            assert_eq!(payload.data.get().as_slice(), &[0, 8, 255]);
            assert_eq!(payload.entries(true).count(), 3);
        }
        db.attachments
            .get_mut(&attachment)
            .unwrap()
            .entries
            .remove(&(id, Some(1)));
        let broken = db.clone();
        assert!(db.entry_mut(id).unwrap().snapshot_history().is_none());
        assert_eq!(db, broken);
    }
}

#[cfg(all(test, feature = "save_kdbx4"))]
mod restore_tests {
    use crate::{
        db::{fields, Value},
        Database, DatabaseKey,
    };

    #[test]
    fn restore_keeps_cross_entry_aliases_and_moves_only_selected_reverse_links() {
        let mut db = Database::new();
        let mut root = db.root_mut();
        let mut ballast = root.add_entry();
        let ballast_id = ballast.id();
        ballast.add_attachment("discard before save", Value::unprotected(vec![42]));
        let mut entry = root.add_entry();
        let id = entry.id();
        entry.set_unprotected(fields::TITLE, "Synthetic older");
        let first = entry
            .add_attachment("older", Value::protected(vec![0, 8, 255]))
            .id();
        entry.attachments.insert("alias".into(), first);
        let old_icon = entry.set_icon_custom_new(vec![1, 2, 3]).id();
        entry.snapshot_history().unwrap();

        entry.rename_attachment("older", "renamed");
        entry.set_unprotected(fields::TITLE, "Synthetic middle");
        entry.snapshot_history().unwrap();

        entry.remove_attachment_by_name("renamed");
        entry.remove_attachment_by_name("alias");
        let current = entry
            .add_attachment("current", Value::unprotected(vec![4, 5, 6]))
            .id();
        let current_icon = entry.set_icon_custom_new(vec![7, 8, 9]).id();
        entry.set_unprotected(fields::TITLE, "Synthetic current");

        let mut sibling = root.add_entry();
        let sibling_id = sibling.id();
        sibling.attachments.insert("sibling".into(), first);
        sibling.set_icon_custom(old_icon).unwrap();
        db.attachments
            .get_mut(&first)
            .unwrap()
            .entries
            .insert((sibling_id, None));

        let mut broken = db.clone();
        broken
            .custom_icons
            .get_mut(&old_icon)
            .unwrap()
            .entries
            .remove(&(id, Some(1)));
        let before = broken.clone();
        assert_eq!(broken.entry_mut(id).unwrap().restore_history(1), None);
        assert_eq!(broken, before);

        assert_eq!(db.entry_mut(id).unwrap().restore_history(1), Some(true));
        let unchanged = db.clone();
        assert_eq!(db.entry_mut(id).unwrap().restore_history(2), Some(false));
        assert_eq!(db, unchanged);
        assert_eq!(db.attachments[&first].entries.len(), 4);
        assert!(db.attachments[&first].entries.contains(&(sibling_id, None)));
        assert!(!db.attachments[&current].entries.contains(&(id, None)));
        assert!(db.attachments[&current].entries.contains(&(id, Some(0))));
        assert!(!db.custom_icons[&current_icon].entries.contains(&(id, None)));
        assert!(db.custom_icons[&current_icon]
            .entries
            .contains(&(id, Some(0))));
        db.entry_mut(ballast_id)
            .unwrap()
            .remove_attachment_by_name("discard before save");
        let normalized = db.checked_kdbx4_attachment_layout().unwrap();
        assert!(!db.has_dense_attachment_ids());

        let key = DatabaseKey::new().with_password("synthetic restore aliases");
        let mut ciphertext = Vec::new();
        db.save(&mut ciphertext, key.clone()).unwrap();
        let reopened = Database::open(&mut ciphertext.as_slice(), key).unwrap();
        assert_eq!(reopened, *normalized);
        let entry = reopened.entry(id).unwrap();
        assert_eq!(entry.get_title(), Some("Synthetic older"));
        for name in ["older", "alias"] {
            let binary = entry.attachment_by_name(name).unwrap();
            assert_eq!(binary.id().id(), first.id() - 1);
            assert_eq!(
                reopened
                    .entry(sibling_id)
                    .unwrap()
                    .attachment_by_name("sibling")
                    .unwrap()
                    .id(),
                binary.id()
            );
            assert!(binary.data.is_protected());
            assert_eq!(binary.data.get().as_slice(), &[0, 8, 255]);
        }
        let recovery = entry.historical(0).unwrap();
        assert_eq!(recovery.get_title(), Some("Synthetic current"));
        assert_eq!(
            recovery.attachment_by_name("current").unwrap().id().id(),
            current.id() - 1
        );
        assert_eq!(
            entry.historical(1).unwrap().get_title(),
            Some("Synthetic middle")
        );
        assert_eq!(
            entry.historical(2).unwrap().get_title(),
            Some("Synthetic older")
        );
    }
}

#[cfg(all(test, feature = "save_kdbx4"))]
mod retention_tests {
    use crate::{
        db::{fields, Value},
        Database, DatabaseKey,
    };

    #[test]
    fn remove_history_preserves_shared_links_and_compacts_only_unreferenced_payloads() {
        let mut db = Database::new();
        let mut root = db.root_mut();
        let mut entry = root.add_entry();
        let id = entry.id();
        entry.set_protected(fields::PASSWORD, "Synthetic oldest");
        let shared = entry
            .add_attachment("shared", Value::protected(vec![1, 0, 255]))
            .id();
        entry.attachments.insert("alias".into(), shared);
        entry.snapshot_history().unwrap();
        entry.set_protected(fields::PASSWORD, "Synthetic middle");
        let unused = entry
            .add_attachment("retired", Value::unprotected(vec![8]))
            .id();
        let old_icon = entry.set_icon_custom_new(vec![1, 2, 3]).id();
        entry.snapshot_history().unwrap();
        entry.remove_attachment_by_name("retired");
        entry.set_icon_builtin(1);
        let retained = entry
            .add_attachment("retained", Value::protected(vec![3, 8, 13]))
            .id();
        entry.set_protected(fields::PASSWORD, "Synthetic live");
        entry.snapshot_history().unwrap();
        let mut sibling = root.add_entry();
        let sibling_id = sibling.id();
        sibling.attachments.insert("sibling".into(), shared);
        db.attachments
            .get_mut(&shared)
            .unwrap()
            .entries
            .insert((sibling_id, None));

        let mut broken = db.clone();
        broken
            .attachments
            .get_mut(&shared)
            .unwrap()
            .entries
            .remove(&(sibling_id, None));
        let before = broken.clone();
        assert!(broken
            .entry_mut(id)
            .unwrap()
            .remove_history_version(1)
            .is_none());
        assert_eq!(broken, before);
        assert!(db
            .entry_mut(id)
            .unwrap()
            .remove_history_version(1)
            .is_some());
        assert!(!db.attachments.contains_key(&unused));
        assert!(!db.custom_icons.contains_key(&old_icon));
        assert_eq!(db.attachments[&shared].entries.len(), 4);
        assert_eq!(db.attachments[&retained].entries.len(), 2);
        assert!(!db.has_dense_attachment_ids());
        let key = DatabaseKey::new().with_password("Synthetic selected history removal");
        let mut ciphertext = Vec::new();
        db.save(&mut ciphertext, key.clone()).unwrap();
        let reopened = Database::open(&mut ciphertext.as_slice(), key).unwrap();
        assert_eq!(reopened, *db.checked_kdbx4_attachment_layout().unwrap());
        let live = reopened.entry(id).unwrap();
        assert_eq!(live.get_password(), Some("Synthetic live"));
        assert_eq!(
            live.historical(0).unwrap().get_password(),
            Some("Synthetic live")
        );
        assert_eq!(
            live.historical(1).unwrap().get_password(),
            Some("Synthetic oldest")
        );
        assert!(live.historical(2).is_none());
        assert_eq!(
            live.attachment_by_name("alias").unwrap().id(),
            live.attachment_by_name("shared").unwrap().id()
        );
        let binary = live.attachment_by_name("retained").unwrap();
        assert_eq!(binary.id().id(), retained.id() - 1);
        assert_eq!(binary.data.get().as_slice(), &[3, 8, 13]);
        assert!(binary.data.is_protected());
    }
}
