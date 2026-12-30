//! Recognize one supported KeeAgent attachment pair without interpreting its payload.
use crate::with_session_result;
use keepass::db::{AttachmentRef, EntryId, EntryRef};
use quick_xml::{escape::resolve_predefined_entity, events::Event, Reader};
use std::panic::UnwindSafe;
use zeroize::Zeroizing;

use super::attachments::{valid_name, MAX_ITEM_BYTES, MAX_NAMES};

pub(crate) const SETTINGS_NAME: &str = "KeeAgent.settings";
const MAX_SETTINGS_BYTES: usize = 8192;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pairing {
    Missing,
    Unsupported,
    Linked {
        revision: u64,
        name: String,
        enabled: bool,
        protected: bool,
    },
}

struct Settings {
    name: Zeroizing<String>,
    enabled: bool,
}

pub(crate) fn inspect(handle: u64, id: EntryId) -> Option<Pairing> {
    with_session_result(handle, |vault| {
        let revision = vault.app_owned_revision?;
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        Some(match link(&entry) {
            Ok(Some((settings, key))) => Pairing::Linked {
                revision,
                name: settings.name.to_string(),
                enabled: settings.enabled,
                protected: key.data.is_protected(),
            },
            Ok(None) => Pairing::Missing,
            Err(()) => Pairing::Unsupported,
        })
    })
}

pub(crate) fn read<T>(
    handle: u64,
    id: EntryId,
    revision: u64,
    receive: impl FnOnce(&[u8]) -> T + UnwindSafe,
) -> Option<T> {
    with_session_result(handle, |vault| {
        if vault.app_owned_revision? != revision {
            return None;
        }
        vault.write_key()?;
        let entry = vault.live_entry(id)?;
        let (_, key) = link(&entry).ok()??;
        Some(receive(key.data.get()))
    })
}

fn link<'a>(entry: &'a EntryRef<'_>) -> Result<Option<(Settings, AttachmentRef<'a>)>, ()> {
    let count = entry.attachments_named().count();
    if count > MAX_NAMES {
        return Err(());
    }
    let Some(settings) = named(entry, SETTINGS_NAME)? else {
        return Ok(None);
    };
    let parsed = parse(settings.data.get()).ok_or(())?;
    let key = named(entry, &parsed.name)?.ok_or(())?;
    if key.id() == settings.id() || !(1..=MAX_ITEM_BYTES).contains(&key.data.get().len()) {
        return Err(());
    }
    Ok(Some((parsed, key)))
}

fn named<'a>(entry: &'a EntryRef<'_>, expected: &str) -> Result<Option<AttachmentRef<'a>>, ()> {
    let folded = expected.to_lowercase();
    let mut matches = entry
        .attachments_named()
        .filter(|(name, _)| name.to_lowercase() == folded);
    match (matches.next(), matches.next()) {
        (Some((name, attachment)), None) if name == expected => Ok(Some(attachment)),
        (None, None) => Ok(None),
        _ => Err(()),
    }
}

fn decode(bytes: &[u8]) -> Option<(Zeroizing<String>, bool)> {
    if !(1..=MAX_SETTINGS_BYTES).contains(&bytes.len()) {
        return None;
    }
    let (xml, utf16) = match bytes {
        [first @ 0xff, 0xfe, tail @ ..] | [first @ 0xfe, 0xff, tail @ ..] => {
            if tail.len() % 2 != 0 {
                return None;
            }
            let little = *first == 0xff;
            let units = tail.as_chunks::<2>().0.iter().copied().map(|pair| {
                if little {
                    u16::from_le_bytes(pair)
                } else {
                    u16::from_be_bytes(pair)
                }
            });
            let mut xml = Zeroizing::new(String::new());
            for ch in char::decode_utf16(units) {
                xml.push(ch.ok()?);
            }
            (xml, true)
        }
        _ => (
            Zeroizing::new(
                std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
                    .ok()?
                    .to_owned(),
            ),
            false,
        ),
    };
    xml.chars()
        .all(|ch| matches!(ch, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'))
        .then_some((xml, utf16))
}

type Xml<'a> = Reader<&'a [u8]>;

fn next<'a>(xml: &mut Xml<'a>) -> Option<Event<'a>> {
    loop {
        match xml.read_event().ok()? {
            Event::Text(text) if text.as_ref().bytes().all(|b| b.is_ascii_whitespace()) => {}
            event => return Some(event),
        }
    }
}

fn close(xml: &mut Xml<'_>, name: &str) -> Option<()> {
    matches!(next(xml)?, Event::End(tag) if tag.name().as_ref() == name).then_some(())
}

fn leaf(xml: &mut Xml<'_>, name: &str) -> Option<Zeroizing<String>> {
    let mut value = Zeroizing::new(String::new());
    match next(xml)? {
        Event::Empty(tag) if tag.name().as_ref() == name && tag.attributes().next().is_none() => {
            return Some(value);
        }
        Event::Start(tag) if tag.name().as_ref() == name && tag.attributes().next().is_none() => {}
        _ => return None,
    }
    loop {
        match xml.read_event().ok()? {
            Event::Text(text) => value.push_str(text.as_ref()),
            Event::GeneralRef(reference) => {
                value.push_str(resolve_predefined_entity(reference.as_ref())?);
            }
            Event::End(tag) if tag.name().as_ref() == name => return Some(value),
            _ => return None,
        }
    }
}

fn flag(xml: &mut Xml<'_>, name: &str) -> Option<bool> {
    match leaf(xml, name)?.as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse(bytes: &[u8]) -> Option<Settings> {
    let (text, utf16) = decode(bytes)?;
    let mut xml = Reader::from_str(&text);
    let mut root = xml.read_event().ok()?;
    if let Event::Decl(declaration) = root {
        let expected = if utf16 { "UTF-16" } else { "UTF-8" };
        let syntax = format!("xml version=\"1.0\" encoding=\"{expected}\"");
        if declaration.as_ref().trim_end() != syntax {
            return None;
        }
        root = next(&mut xml)?;
    } else if utf16 {
        return None;
    } else if matches!(&root, Event::Text(text) if text.as_ref().bytes().all(|b| b.is_ascii_whitespace()))
    {
        root = next(&mut xml)?;
    }
    let Event::Start(root) = root else {
        return None;
    };
    if root.name().as_ref() != "EntrySettings" {
        return None;
    }
    for attr in root.attributes() {
        let attr = attr.ok()?;
        match (attr.key.as_ref(), attr.value.as_bytes()) {
            ("xmlns:xsd", b"http://www.w3.org/2001/XMLSchema")
            | ("xmlns:xsi", b"http://www.w3.org/2001/XMLSchema-instance") => {}
            _ => return None,
        }
    }

    let enabled = flag(&mut xml, "AllowUseOfSshKey")?;
    // Validate the flags written by the reference application. They have no
    // side effects in CommonSafe and the original settings remain opaque.
    for name in [
        "AddAtDatabaseOpen",
        "RemoveAtDatabaseClose",
        "UseConfirmConstraintWhenAdding",
        "UseLifetimeConstraintWhenAdding",
    ] {
        flag(&mut xml, name)?;
    }
    let duration = leaf(&mut xml, "LifetimeConstraintDuration")?;
    if duration.is_empty() || duration.len() > 10 || !duration.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match next(&mut xml)? {
        Event::Start(tag)
            if tag.name().as_ref() == "Location" && tag.attributes().next().is_none() => {}
        _ => return None,
    }
    if leaf(&mut xml, "SelectedType")?.as_str() != "attachment" {
        return None;
    }
    let name = leaf(&mut xml, "AttachmentName")?;
    if !valid_name(&name)
        || name.trim() != name.as_str()
        || name.eq_ignore_ascii_case(SETTINGS_NAME)
        || flag(&mut xml, "SaveAttachmentToTempFile")?
        || !leaf(&mut xml, "FileName")?.is_empty()
    {
        return None;
    }
    close(&mut xml, "Location")?;
    close(&mut xml, "EntrySettings")?;
    matches!(next(&mut xml)?, Event::Eof).then_some(Settings { name, enabled })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn document(name: &str) -> String {
        format!(
            r#"<EntrySettings xmlns:xsd="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <AllowUseOfSshKey>true</AllowUseOfSshKey>
  <AddAtDatabaseOpen>true</AddAtDatabaseOpen>
  <RemoveAtDatabaseClose>true</RemoveAtDatabaseClose>
  <UseConfirmConstraintWhenAdding>false</UseConfirmConstraintWhenAdding>
  <UseLifetimeConstraintWhenAdding>false</UseLifetimeConstraintWhenAdding>
  <LifetimeConstraintDuration>600</LifetimeConstraintDuration>
  <Location>
    <SelectedType>attachment</SelectedType>
    <AttachmentName>{name}</AttachmentName>
    <SaveAttachmentToTempFile>false</SaveAttachmentToTempFile>
    <FileName/>
  </Location>
</EntrySettings>"#
        )
    }

    pub(crate) fn fixture(name: &str) -> Vec<u8> {
        let source = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-16\" ?>\n{}",
            document(name)
        );
        let mut bytes = vec![0xff, 0xfe];
        for unit in source.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn keeagent_link_requires_unique_entry_local_binary_references() -> std::io::Result<()> {
        use keepass::db::Value;
        let mut vault = super::super::create("Synthetic link checks").map_err(|error| {
            std::io::Error::other(format!("Create fictional link fixture: {error:?}"))
        })?;
        let mut root = vault.db.root_mut();
        let missing = root.add_entry().id();
        let mut dangling = root.add_entry();
        dangling.add_attachment(SETTINGS_NAME, Value::protected(fixture("opaque.bin")));
        let dangling = dangling.id();
        let mut ambiguous = root.add_entry();
        ambiguous.add_attachment(SETTINGS_NAME, Value::protected(fixture("opaque.bin")));
        ambiguous.add_attachment("opaque.bin", Value::protected(vec![1]));
        ambiguous.add_attachment("OPAQUE.BIN", Value::protected(vec![2]));
        let ambiguous = ambiguous.id();
        let mut duplicate = root.add_entry();
        duplicate.add_attachment(SETTINGS_NAME, Value::protected(fixture("opaque.bin")));
        duplicate.add_attachment("keeagent.settings", Value::protected(fixture("opaque.bin")));
        duplicate.add_attachment("opaque.bin", Value::protected(vec![3]));
        let duplicate = duplicate.id();
        let mut boundary = root.add_entry();
        boundary.add_attachment(SETTINGS_NAME, Value::protected(fixture("opaque.bin")));
        boundary.add_attachment("opaque.bin", Value::protected(vec![0; MAX_ITEM_BYTES + 1]));
        let boundary = boundary.id();
        let handle = crate::register_session(vault)
            .ok_or_else(|| std::io::Error::other("Register fictional link fixture"))?;
        assert_eq!(inspect(handle, missing), Some(Pairing::Missing));
        for id in [dangling, ambiguous, duplicate, boundary] {
            assert_eq!(inspect(handle, id), Some(Pairing::Unsupported));
            assert_eq!(
                read(handle, id, 0, |_| panic!("unsupported pairing")),
                None::<()>
            );
        }
        crate::commonsafe_lock(handle);
        Ok(())
    }

    #[test]
    fn keeagent_profile_accepts_attachment_only_and_refuses_unsupported_settings(
    ) -> std::io::Result<()> {
        let settings = parse(&fixture("opaque &amp; 東京.bin"))
            .ok_or_else(|| std::io::Error::other("Read fictional settings fixture"))?;
        assert_eq!(settings.name.as_str(), "opaque & 東京.bin");
        assert!(settings.enabled);
        let raw = document("opaque.bin");
        let decoded = parse(raw.as_bytes())
            .ok_or_else(|| std::io::Error::other("Read fictional plain settings fixture"))?;
        assert_eq!(decoded.name.as_str(), "opaque.bin");
        for input in [
            document("../opaque.bin"),
            document(SETTINGS_NAME),
            document("&external;"),
            raw.replace("attachment</SelectedType>", "file</SelectedType>"),
            raw.replace("<FileName/>", "<FileName>/synthetic/path</FileName>"),
            raw.replace(
                "false</SaveAttachmentToTempFile>",
                "true</SaveAttachmentToTempFile>",
            ),
            raw.replace(
                "<AttachmentName>",
                "<AttachmentName>first.bin</AttachmentName><AttachmentName>",
            ),
            raw.replace("<Location>", "<Other/><Location>"),
            format!("<!DOCTYPE EntrySettings>{raw}"),
            format!("{raw}<EntrySettings/>"),
            " ".repeat(MAX_SETTINGS_BYTES + 1),
        ] {
            assert!(parse(input.as_bytes()).is_none());
        }
        let mut malformed = fixture("inert.bin");
        malformed.push(0);
        assert!(parse(&malformed).is_none());
        Ok(())
    }
}
