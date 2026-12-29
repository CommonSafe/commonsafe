pub(crate) mod attachment;
pub(crate) mod autotype;
pub(crate) mod color;
pub(crate) mod custom_data;
pub(crate) mod entry;
pub(crate) mod group;
pub(crate) mod history;
pub(crate) mod icon;
pub(crate) mod meta;
pub(crate) mod times;
pub(crate) mod value;
mod wipe;

use std::collections::HashMap;

pub use attachment::{Attachment, AttachmentId, AttachmentMut, AttachmentRef};
pub use autotype::{AutoType, AutoTypeAssociation, DataTransferObfuscation};
pub use color::{Color, ParseColorError};
pub use custom_data::{CustomDataItem, CustomDataValue};
pub use entry::{DestinationGroupNotFoundError, Entry, EntryId, EntryMut, EntryRef, EntryTrack};
pub use group::{
    DuplicateEntryIdError, DuplicateGroupIdError, Group, GroupId, GroupMut, GroupRef, GroupTrack,
    MoveGroupError,
};
pub use history::History;
pub use icon::{CustomIcon, CustomIconId, CustomIconMut, CustomIconNotFoundError, CustomIconRef, Icon};
pub use meta::{MemoryProtection, Meta};
pub use times::Times;
pub use value::Value;

use crate::config::DatabaseConfig;

use chrono::NaiveDateTime;
use uuid::Uuid;

/// A decrypted KeePass database
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serialization", derive(serde::Serialize))]
pub struct Database {
    /// Configuration settings of the database such as encryption and compression algorithms
    pub config: DatabaseConfig,

    /// Metadata of the KeePass database
    pub meta: Meta,

    /// Root node of the KeePass database
    pub(crate) root: GroupId,

    /// All attachments in the database, stored in a flat HashMap
    pub(crate) attachments: HashMap<AttachmentId, Attachment>,

    /// All custom icons in the database, stored in a flat HashMap
    pub(crate) custom_icons: HashMap<CustomIconId, CustomIcon>,

    /// All entries in the database, stored in a flat HashMap
    pub(crate) entries: HashMap<EntryId, Entry>,

    /// All groups in the database, stored in a flat HashMap
    pub(crate) groups: HashMap<GroupId, Group>,

    /// References to previously-deleted objects and their deletion times.
    pub deleted_objects: HashMap<Uuid, Option<NaiveDateTime>>,
}

impl Database {
    /// Create a new database with a single root group and no entries, groups, or attachments.
    ///
    /// The root group will be assigned a new random UUID.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self::new_with_root_id(GroupId::new())
    }

    /// Create a new database with the given configuration and a single root group.
    ///
    /// The root group will be assigned a new random UUID.
    pub fn with_config(config: DatabaseConfig) -> Self {
        Self::with_data(config, GroupId::new())
    }

    /// Create a new database with the given group UUID
    pub fn new_with_root_id(root_id: GroupId) -> Self {
        let root = Group::with_id(root_id, None);

        let mut groups = HashMap::new();
        groups.insert(root_id, root);

        Database {
            config: DatabaseConfig::default(),
            meta: Meta::default(),
            root: root_id,
            attachments: HashMap::new(),
            custom_icons: HashMap::new(),
            entries: HashMap::new(),
            groups,
            deleted_objects: HashMap::new(),
        }
    }

    pub(crate) fn with_data(config: DatabaseConfig, root_id: GroupId) -> Self {
        let root = Group::with_id(root_id, None);

        let mut groups = HashMap::new();
        groups.insert(root_id, root);

        Database {
            config,
            meta: Meta::default(),
            root: root_id,
            attachments: HashMap::new(),
            custom_icons: HashMap::new(),
            entries: HashMap::new(),
            groups,
            deleted_objects: HashMap::new(),
        }
    }

    /// Get an immutable reference to the root group of the database.
    pub fn root(&self) -> GroupRef<'_> {
        GroupRef::new(self, self.root)
    }

    /// Get a mutable reference to the root group of the database.
    pub fn root_mut(&mut self) -> GroupMut<'_> {
        GroupMut::new(self, self.root)
    }

    /// Get an immutable reference to the recycle bin group, if it exists
    pub fn recycle_bin(&self) -> Option<GroupRef<'_>> {
        let recyclebin_id = self.meta.recyclebin_uuid.map(GroupId::from_uuid)?;
        self.group(recyclebin_id)
    }

    /// Get a mutable reference to the recycle bin group, if it exists
    pub fn recycle_bin_mut(&mut self) -> Option<GroupMut<'_>> {
        let recyclebin_id = self.meta.recyclebin_uuid.map(GroupId::from_uuid)?;
        self.group_mut(recyclebin_id)
    }

    /// Validate all attachment links and return the exact model that KDBX 4
    /// serialization is expected to reconstruct. A sparse pool is remapped in
    /// ascending ID order, and only the IDs and their references may change.
    /// An inconsistent graph is rejected without modifying this database.
    #[cfg(feature = "save_kdbx4")]
    pub fn checked_kdbx4_attachment_layout(&self) -> Option<std::borrow::Cow<'_, Self>> {
        self.validate_kdbx4_attachment_graph()?;
        Some(if self.has_dense_attachment_ids() {
            std::borrow::Cow::Borrowed(self)
        } else {
            std::borrow::Cow::Owned(self.with_dense_attachment_ids())
        })
    }

    /// Check both directions of the attachment graph, keeping existing IDs.
    #[cfg(feature = "save_kdbx4")]
    pub fn validate_kdbx4_attachment_graph(&self) -> Option<()> {
        for (id, attachment) in &self.attachments {
            if *id != attachment.id {
                return None;
            }
            for &(entry_id, index) in &attachment.entries {
                let entry = self.entries.get(&entry_id)?;
                let version = match index {
                    Some(index) => entry.history.as_ref()?.entries.get(index)?,
                    None => entry,
                };
                if !version.attachments.values().any(|reference| reference == id) {
                    return None;
                }
            }
        }
        for (&entry_id, entry) in &self.entries {
            let history = entry.history.iter().flat_map(|history| history.entries.iter());
            let versions = std::iter::once((None, entry))
                .chain(history.enumerate().map(|(index, entry)| (Some(index), entry)));
            for (index, version) in versions {
                for id in version.attachments.values() {
                    if !self.attachments.get(id)?.entries.contains(&(entry_id, index)) {
                        return None;
                    }
                }
            }
        }
        Some(())
    }

    /// True when the attachment IDs are exactly 0..n, as a file stores them.
    #[cfg(feature = "save_kdbx4")]
    pub(crate) fn has_dense_attachment_ids(&self) -> bool {
        (0..self.attachments.len()).all(|i| self.attachments.contains_key(&AttachmentId::new(i)))
    }

    /// A copy of the database whose attachment IDs run 0..n in their current
    /// order, with every reference to them (entries and their history)
    /// updated. Removing an attachment leaves a gap in the IDs, while a file
    /// refers to attachments by their position in the inner header: without
    /// this, every attachment after the gap would be read back as the next
    /// one's data.
    #[cfg(feature = "save_kdbx4")]
    pub(crate) fn with_dense_attachment_ids(&self) -> Database {
        let mut ids: Vec<AttachmentId> = self.attachments.keys().copied().collect();
        ids.sort_by_key(|id| id.id());
        let renumbered: HashMap<AttachmentId, AttachmentId> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, AttachmentId::new(i)))
            .collect();
        let new_id = |id: &AttachmentId| renumbered.get(id).copied().unwrap_or(*id);

        let mut db = self.clone();
        db.attachments = db
            .attachments
            .into_values()
            .map(|mut attachment| {
                attachment.id = new_id(&attachment.id);
                (attachment.id, attachment)
            })
            .collect();
        for entry in db.entries.values_mut() {
            for id in entry.attachments.values_mut() {
                *id = new_id(id);
            }
            if let Some(history) = entry.history.as_mut() {
                for version in history.entries.iter_mut() {
                    for id in version.attachments.values_mut() {
                        *id = new_id(id);
                    }
                }
            }
        }
        db
    }

    /// Rebuilds each attachment's references from the entries and their
    /// history as they are now, and removes the attachments that nothing
    /// refers to any more. Returns how many were removed.
    ///
    /// Replacing an entry's history directly (to trim it, say) leaves the
    /// attachments only the dropped versions used in the database, where
    /// saving would still write them, and leaves references to history
    /// positions that no longer hold the same version. This puts both right.
    pub fn remove_unused_attachments(&mut self) -> usize {
        for attachment in self.attachments.values_mut() {
            attachment.entries.clear();
        }
        for entry in self.entries.values() {
            let versions = entry.history.iter().flat_map(|h| h.entries.iter().enumerate());
            let uses = std::iter::once((None, entry))
                .chain(versions.map(|(i, version)| (Some(i), version)))
                .flat_map(|(index, version)| version.attachments.values().map(move |id| (index, *id)));
            for (index, id) in uses {
                if let Some(attachment) = self.attachments.get_mut(&id) {
                    attachment.entries.insert((entry.id, index));
                }
            }
        }
        let before = self.attachments.len();
        self.attachments
            .retain(|_, attachment| !attachment.entries.is_empty());
        before - self.attachments.len()
    }

    /// Get the number of attachments in the database
    pub fn num_attachments(&self) -> usize {
        self.attachments.len()
    }

    /// Get the number of custom icons in the database
    pub fn num_custom_icons(&self) -> usize {
        self.custom_icons.len()
    }

    /// Get the number of entries in the database
    pub fn num_entries(&self) -> usize {
        self.entries.len()
    }

    /// Get the number of groups in the database, including the root group and the recycle bin (if it exists)
    pub fn num_groups(&self) -> usize {
        self.groups.len()
    }

    /// Iterate over all attachments with immutable access.
    pub fn iter_all_attachments(&self) -> impl Iterator<Item = AttachmentRef<'_>> + '_ {
        self.attachments
            .keys()
            .map(move |id| AttachmentRef::new(self, *id))
    }

    /// Iterate over all attachments with mutable access. The provided closure is
    /// called for each `AttachmentMut` and borrows are limited to the closure body.
    pub fn foreach_attachment_mut<F>(&mut self, mut f: F)
    where
        F: FnMut(AttachmentMut<'_>),
    {
        let ids: Vec<AttachmentId> = self.attachments.keys().copied().collect();
        for id in ids {
            f(AttachmentMut::new(self, id));
        }
    }

    /// Iterate over all entries with immutable access.
    pub fn iter_all_entries(&self) -> impl Iterator<Item = EntryRef<'_>> + '_ {
        self.entries.keys().map(move |id| EntryRef::new(self, *id))
    }

    /// Iterate over all entries with mutable access. The provided closure is
    /// called for each `EntryMut` and borrows are limited to the closure body.
    pub fn foreach_entry_mut<F>(&mut self, mut f: F)
    where
        F: FnMut(EntryMut<'_>),
    {
        let ids: Vec<EntryId> = self.entries.keys().copied().collect();
        for id in ids {
            f(EntryMut::new(self, id));
        }
    }

    /// Iterate over all custom icons with immutable access.
    pub fn iter_all_custom_icons(&self) -> impl Iterator<Item = CustomIconRef<'_>> + '_ {
        self.custom_icons
            .keys()
            .map(move |id| CustomIconRef::new(self, *id))
    }

    /// Iterate over all custom icons with mutable access. The provided closure is
    /// called for each `CustomIconMut` and borrows are limited to the closure body.
    pub fn foreach_custom_icon_mut<F>(&mut self, mut f: F)
    where
        F: FnMut(CustomIconMut<'_>),
    {
        let ids: Vec<CustomIconId> = self.custom_icons.keys().copied().collect();
        for id in ids {
            f(CustomIconMut::new(self, id));
        }
    }

    /// Iterate over all groups with immutable access. This includes the root group and the recycle
    /// bin (if it exists).
    pub fn iter_all_groups(&self) -> impl Iterator<Item = GroupRef<'_>> + '_ {
        self.groups.keys().map(move |id| GroupRef::new(self, *id))
    }

    /// Iterate over all groups with mutable access. The provided closure is
    /// called for each `GroupMut` and borrows are limited to the closure body.
    pub fn foreach_group_mut<F>(&mut self, mut f: F)
    where
        F: FnMut(GroupMut<'_>),
    {
        let ids: Vec<GroupId> = self.groups.keys().copied().collect();
        for id in ids {
            f(GroupMut::new(self, id));
        }
    }

    /// Get an immutable reference to the attachment with the given ID, if it exists
    pub fn attachment(&self, id: AttachmentId) -> Option<AttachmentRef<'_>> {
        self.attachments
            .contains_key(&id)
            .then(move || AttachmentRef::new(self, id))
    }

    /// Get a mutable reference to the attachment with the given ID, if it exists
    pub fn attachment_mut(&mut self, id: AttachmentId) -> Option<AttachmentMut<'_>> {
        self.attachments
            .contains_key(&id)
            .then(move || AttachmentMut::new(self, id))
    }

    /// Get an immutable reference to the custom icon with the given ID, if it exists
    pub fn custom_icon(&self, id: CustomIconId) -> Option<CustomIconRef<'_>> {
        self.custom_icons
            .contains_key(&id)
            .then(move || CustomIconRef::new(self, id))
    }

    /// Get a mutable reference to the custom icon with the given ID, if it exists
    pub fn custom_icon_mut(&mut self, id: CustomIconId) -> Option<CustomIconMut<'_>> {
        self.custom_icons
            .contains_key(&id)
            .then(move || CustomIconMut::new(self, id))
    }

    /// Get an immutable reference to the entry with the given ID, if it exists
    pub fn entry(&self, id: EntryId) -> Option<EntryRef<'_>> {
        self.entries
            .contains_key(&id)
            .then(move || EntryRef::new(self, id))
    }

    /// Get a mutable reference to the entry with the given ID, if it exists
    pub fn entry_mut(&mut self, id: EntryId) -> Option<EntryMut<'_>> {
        self.entries
            .contains_key(&id)
            .then(move || EntryMut::new(self, id))
    }

    /// Get an immutable reference to the group with the given ID, if it exists
    pub fn group(&self, id: GroupId) -> Option<GroupRef<'_>> {
        self.groups
            .contains_key(&id)
            .then(move || GroupRef::new(self, id))
    }

    /// Get a mutable reference to the group with the given ID, if it exists
    pub fn group_mut(&mut self, id: GroupId) -> Option<GroupMut<'_>> {
        self.groups
            .contains_key(&id)
            .then(move || GroupMut::new(self, id))
    }
}
