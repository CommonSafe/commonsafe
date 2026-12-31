//! Explicit, bounded same-database merge planning for synthetic acceptance.

use super::{attachments, classification, custom};
use crate::{valid_edit_value, EntryField, Vault};
use keepass::db::{fields, AttachmentId, EntryId, EntryRef, Value};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
#[path = "created_entry_merge_tests.rs"]
pub(crate) mod tests;

const FAMILY: [&str; 4] = [fields::USERNAME, fields::PASSWORD, fields::URL, fields::OTP];
const MAX_SELECTION: usize = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Refusal {
    Selection,
    Unsupported,
    Limit,
    Choice,
}

pub(crate) struct Plan {
    pub(crate) survivor: EntryId,
    pub(crate) entries: Vec<EntryId>,
    credentials: Vec<EntryId>,
    fields: BTreeMap<String, Vec<EntryId>>,
    notes: Vec<EntryId>,
    protected_notes: bool,
    tags: Vec<String>,
    attachments: BTreeMap<String, AttachmentId>,
}

#[derive(Default)]
pub(crate) struct Choices<'a> {
    pub(crate) credentials: Option<EntryId>,
    pub(crate) fields: BTreeMap<String, EntryId>,
    pub(crate) notes: Option<&'a str>,
}

pub(crate) struct Reviewed<'a> {
    pub(crate) credentials: Option<EntryId>,
    pub(crate) fields: BTreeMap<String, EntryId>,
    pub(crate) notes: Option<&'a str>,
    pub(crate) note_source: Option<EntryId>,
}

fn supported(entry: &EntryRef<'_>, survivor: &EntryRef<'_>) -> bool {
    entry.autotype == survivor.autotype
        && entry.custom_data == survivor.custom_data
        && entry.icon() == survivor.icon()
        && entry.foreground_color == survivor.foreground_color
        && entry.background_color == survivor.background_color
        && entry.override_url == survivor.override_url
        && entry.quality_check == survivor.quality_check
        && entry.times.expires == survivor.times.expires
        && entry.times.expiry == survivor.times.expiry
        && entry.fields.iter().all(|(key, value)| {
            let kind = if key == fields::TITLE {
                EntryField::Title
            } else {
                EntryField::Notes
            };
            let known =
                key == fields::TITLE || key == fields::NOTES || FAMILY.contains(&key.as_str());
            (known || custom::valid_name(key) && custom::valid_name(key.trim()))
                && valid_edit_value(kind, value.as_str())
        })
        && entry.fields.get(fields::OTP).is_none_or(|value| {
            value.is_protected()
                && matches!(
                    crate::totp::created_edit_needed(entry, Some(value.as_str())),
                    Ok(false)
                )
        })
}

fn family<'a>(entry: &'a EntryRef<'_>) -> [Option<&'a Value<String>>; 4] {
    FAMILY.map(|key| entry.fields.get(key))
}

fn has_matching_field(
    vault: &Vault,
    sources: &[EntryId],
    key: &str,
    value: &Value<String>,
) -> Result<bool, Refusal> {
    for &source in sources {
        let entry = vault.db.entry(source).ok_or(Refusal::Selection)?;
        let existing = entry.fields.get(key).ok_or(Refusal::Unsupported)?;
        if existing == value {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Plan {
    pub(crate) fn inspect(
        vault: &Vault,
        selection: &[EntryId],
        survivor: EntryId,
    ) -> Result<Self, Refusal> {
        if !(2..=MAX_SELECTION).contains(&selection.len()) || !selection.contains(&survivor) {
            return Err(Refusal::Selection);
        }
        let selected: BTreeSet<_> = selection.iter().map(|id| id.uuid()).collect();
        if selected.len() != selection.len() {
            return Err(Refusal::Selection);
        }
        let entries = std::iter::once(survivor)
            .chain(
                selected
                    .into_iter()
                    .map(EntryId::from_uuid)
                    .filter(|id| *id != survivor),
            )
            .collect::<Vec<_>>();
        let peers = entries
            .iter()
            .map(|&id| vault.live_entry(id))
            .collect::<Option<Vec<_>>>()
            .ok_or(Refusal::Selection)?;
        let base = peers.first().ok_or(Refusal::Selection)?;
        let mut credentials = Vec::new();
        let mut fields = BTreeMap::<String, Vec<EntryId>>::new();
        let mut spellings = BTreeMap::<String, &str>::new();
        let mut notes = Vec::new();
        let mut protected_notes = false;
        let mut tags = Vec::new();
        for peer in &peers {
            if !supported(peer, base) {
                return Err(Refusal::Unsupported);
            }
            let bundle = family(peer);
            if bundle.iter().any(Option::is_some) {
                let mut matched = false;
                for &id in &credentials {
                    let existing = vault.db.entry(id).ok_or(Refusal::Selection)?;
                    if family(&existing) == bundle {
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    credentials.push(peer.id());
                }
            }
            for (key, value) in &peer.fields {
                if FAMILY.contains(&key.as_str()) {
                    continue;
                }
                if key == fields::NOTES {
                    protected_notes |= value.is_protected();
                    if !has_matching_field(vault, &notes, key, value)? {
                        notes.push(peer.id());
                    }
                    continue;
                }
                if spellings
                    .insert(key.trim().to_lowercase(), key)
                    .is_some_and(|old| old != key)
                {
                    return Err(Refusal::Unsupported);
                }
                let choices = fields.entry(key.clone()).or_default();
                if !has_matching_field(vault, choices, key, value)? {
                    choices.push(peer.id());
                }
            }
            for tag in &peer.tags {
                if !(1..=128).contains(&tag.len())
                    || tag.trim() != tag
                    || tag
                        .chars()
                        .any(|ch| ch.is_control() || matches!(ch, ',' | ';'))
                {
                    return Err(Refusal::Unsupported);
                }
                if !tags.contains(tag) {
                    tags.push(tag.clone());
                }
            }
        }
        if tags.len() > classification::MAX_TAGS || fields.len() > custom::MAX_FIELDS {
            return Err(Refusal::Limit);
        }
        let attachments = plan_attachments(vault, &peers)?;
        Ok(Self {
            survivor,
            entries,
            credentials,
            fields,
            notes,
            protected_notes,
            tags,
            attachments,
        })
    }

    pub(crate) fn comparison_fields(&self) -> impl Iterator<Item = &str> {
        [
            fields::TITLE,
            fields::USERNAME,
            fields::PASSWORD,
            fields::URL,
            fields::OTP,
            fields::NOTES,
        ]
        .into_iter()
        .chain(
            self.fields
                .keys()
                .filter(|key| key.as_str() != fields::TITLE)
                .map(String::as_str),
        )
    }

    pub(crate) fn needs_notes(&self) -> bool {
        self.notes.len() > 1
    }

    // Row IDs are meaningful only within this immutable review. No stored
    // field values, credential hashes or attachment bytes cross this boundary.
    #[deny(clippy::arithmetic_side_effects, clippy::cast_possible_truncation)]
    pub(crate) fn conflicts(
        &self,
        mut visit: impl FnMut(u32, u32, &str, Option<EntryId>),
    ) -> Option<()> {
        if self.credentials.len() > 1 {
            for id in &self.credentials {
                visit(0, 1, "", Some(*id));
            }
        }
        if self.needs_notes() {
            visit(1, 2, "", None);
        }
        for (index, (key, sources)) in self.fields.iter().enumerate() {
            if sources.len() > 1 {
                let row = u32::try_from(index).ok()?.checked_add(2)?;
                for id in sources {
                    visit(row, 3, key, Some(*id));
                }
            }
        }
        Some(())
    }

    pub(crate) fn choose(&self, choices: &mut Choices<'_>, row: u32, id: EntryId) -> Option<()> {
        if row == 0 {
            return (self.credentials.len() > 1
                && self.credentials.contains(&id)
                && choices.credentials.replace(id).is_none())
            .then_some(());
        }
        let index = usize::try_from(row.checked_sub(2)?).ok()?;
        let (key, options) = self.fields.iter().nth(index)?;
        (options.len() > 1
            && options.contains(&id)
            && choices.fields.insert(key.clone(), id).is_none())
        .then_some(())
    }

    pub(crate) fn resolve<'a>(&self, decisions: Choices<'a>) -> Result<Reviewed<'a>, Refusal> {
        fn source(
            options: &[EntryId],
            choice: Option<EntryId>,
        ) -> Result<Option<EntryId>, Refusal> {
            match (options, choice) {
                ([], None) => Ok(None),
                ([only], None) => Ok(Some(*only)),
                (options, Some(picked)) if options.contains(&picked) => Ok(Some(picked)),
                _ => Err(Refusal::Choice),
            }
        }
        if decisions
            .fields
            .keys()
            .any(|key| !self.fields.contains_key(key))
            || (self.notes.len() > 1 && decisions.notes.is_none())
            || decisions
                .notes
                .is_some_and(|notes| !valid_edit_value(EntryField::Notes, notes))
        {
            return Err(Refusal::Choice);
        }
        let mut fields = BTreeMap::new();
        for (key, options) in &self.fields {
            let id = source(options, decisions.fields.get(key).copied())?.ok_or(Refusal::Choice)?;
            fields.insert(key.clone(), id);
        }
        Ok(Reviewed {
            credentials: source(&self.credentials, decisions.credentials)?,
            fields,
            notes: decisions.notes,
            note_source: self.notes.first().copied(),
        })
    }
}

fn collect_merge_attachments<'a>(
    peers: &'a [EntryRef<'_>],
) -> Result<Vec<(&'a str, AttachmentId)>, Refusal> {
    let mut all = Vec::new();
    for peer in peers {
        let mut attachments: Vec<_> = peer.attachments_named().collect();
        attachments.sort_by(|left, right| left.0.cmp(right.0));
        if attachments.len() > attachments::MAX_NAMES {
            return Err(Refusal::Limit);
        }
        for (name, attachment) in attachments {
            if !attachments::valid_name(name)
                || name.eq_ignore_ascii_case(super::ssh_pairing::SETTINGS_NAME)
            {
                return Err(Refusal::Unsupported);
            }
            if attachment.data.get().len() > attachments::MAX_ITEM_BYTES {
                return Err(Refusal::Limit);
            }
            all.push((name, attachment.id()));
        }
    }
    Ok(all)
}

fn plan_attachments(
    vault: &Vault,
    peers: &[EntryRef<'_>],
) -> Result<BTreeMap<String, AttachmentId>, Refusal> {
    let all = collect_merge_attachments(peers)?;
    let reserved: BTreeSet<_> = all.iter().map(|(name, _)| name.to_lowercase()).collect();
    let mut prior = BTreeMap::<&str, Vec<AttachmentId>>::new();
    let mut chosen = BTreeSet::new();
    let mut names = BTreeMap::new();
    'attachments: for (name, id) in all {
        let originals = prior.entry(name).or_default();
        for &old in originals.iter() {
            let original = vault.db.attachment(old).ok_or(Refusal::Unsupported)?;
            let candidate = vault.db.attachment(id).ok_or(Refusal::Unsupported)?;
            if original.data == candidate.data {
                continue 'attachments;
            }
        }
        originals.push(id);
        let mut final_name = name.to_owned();
        if chosen.contains(&final_name.to_lowercase()) {
            for number in 2..=MAX_SELECTION * attachments::MAX_NAMES + 1 {
                let renamed = format!("{name} ({number})");
                let folded = renamed.to_lowercase();
                if !chosen.contains(&folded) && !reserved.contains(&folded) {
                    final_name = renamed;
                    break;
                }
            }
        }
        if !attachments::valid_name(&final_name) || !chosen.insert(final_name.to_lowercase()) {
            return Err(Refusal::Limit);
        }
        names.insert(final_name, id);
    }
    if names.len() > attachments::MAX_NAMES {
        return Err(Refusal::Limit);
    }
    Ok(names)
}

impl Plan {
    // Both models must already have been verified against the same committed
    // snapshot. Only the disposable candidate can be mutated here.
    pub(crate) fn apply(
        &self,
        source: &Vault,
        candidate: &mut Vault,
        choices: Choices<'_>,
    ) -> Option<()> {
        let resolved = self.resolve(choices).ok()?;
        let mut survivor = super::history::checkpoint_for_edit(candidate, self.survivor)?;
        if let Some(credential_source) = resolved.credentials {
            let origin = source.live_entry(credential_source)?;
            for key in FAMILY {
                match origin.fields.get(key) {
                    Some(value) => {
                        survivor.set(key, value.clone());
                    }
                    None => {
                        survivor.fields.remove(key);
                    }
                }
            }
        }
        for (key, id) in resolved.fields {
            survivor.set(
                key.clone(),
                source.live_entry(id)?.fields.get(&key)?.clone(),
            );
        }
        let existing = resolved.note_source.and_then(|id| source.live_entry(id));
        if let Some(notes) = resolved
            .notes
            .or_else(|| existing.as_ref()?.get(fields::NOTES))
        {
            if self.protected_notes {
                survivor.set_protected(fields::NOTES, notes);
            } else {
                survivor.set_unprotected(fields::NOTES, notes);
            }
        }
        survivor.tags.clone_from(&self.tags);
        for (name, id) in &self.attachments {
            let original = source.db.attachment(*id)?;
            if let Some(existing) = survivor.attachment_by_name_mut(name) {
                if existing.data != original.data {
                    return None;
                }
            } else {
                survivor.add_attachment(name, original.data.clone());
            }
        }
        for &id in self.entries.iter().filter(|&&id| id != self.survivor) {
            super::recycle::relocate(candidate, id, false)?;
        }
        (attachments::within_pool_budget(&candidate.db)
            && candidate.db.validate_kdbx4_attachment_graph().is_some())
        .then_some(())
    }
}
