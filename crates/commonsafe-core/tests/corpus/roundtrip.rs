use super::{Error, Vault};
use keepass::{
    config::{CompressionConfig, DatabaseVersion, KdfConfig, OuterCipherConfig},
    db::{fields, CustomDataValue, DatabaseSaveError, EntryId},
    Database, DatabaseKey,
};
use std::{fs::File, io::Write, path::Path};
use uuid::Uuid;

#[path = "fixtures.rs"]
mod fixtures;
use fixtures::*;

const ATTACHMENT: &[u8] = &[0, 255, 10, 128, 0, 65, 13];

fn key() -> DatabaseKey {
    DatabaseKey::new().with_password(MASTER)
}

fn xml(mut bytes: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
    let xml = Database::get_xml(&mut bytes, key())?;
    String::from_utf8(xml).map_err(|error| error.utf8_error().into())
}

fn target() -> EntryId {
    EntryId::from_uuid(Uuid::from_u128(TARGET))
}

// This private constructor is compiled only into the unit-test executable.
// Inputs are fixed synthetic fixture bytes. Nothing is registered with the ABI.
fn isolated_vault(bytes: &[u8]) -> std::io::Result<Vault> {
    let mut vault = Vault::open(bytes, MASTER).map_err(|error| {
        std::io::Error::other(format!("Open synthetic corpus fixture: {error:?}"))
    })?;
    assert!(vault.save_key.is_none());
    vault.save_key = Some(key());
    Ok(vault)
}

#[test]
fn one_edit_preserves_the_modeled_kdbx41_matrix() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::var_os("COMMONSAFE_CORPUS_OUTPUT");
    for &(name, bytes) in MATRIX {
        let mut vault = isolated_vault(bytes)?;
        let mut expected = Database::parse(bytes, key())?;
        assert_eq!(expected.config.version, DatabaseVersion::KDB4(1), "{name}");

        let cipher = match expected.config.outer_cipher_config {
            OuterCipherConfig::AES256 => "aes",
            OuterCipherConfig::ChaCha20 => "chacha20",
            OuterCipherConfig::Twofish => "twofish",
            ref other => return Err(format!("unexpected cipher {other:?}").into()),
        };
        let kdf = match expected.config.kdf_config {
            KdfConfig::Aes { rounds: 1000 } => "aes",
            KdfConfig::Argon2 {
                iterations: 2,
                memory: 1_048_576,
                parallelism: 1,
                ..
            } => "argon2d",
            KdfConfig::Argon2id {
                iterations: 2,
                memory: 1_048_576,
                parallelism: 1,
                ..
            } => "argon2id",
            ref other => return Err(format!("unexpected KDF settings {other:?}").into()),
        };
        assert_eq!(name, format!("4.1-{cipher}-{kdf}"));
        let compression = if name == "4.1-twofish-aes" {
            CompressionConfig::None
        } else {
            CompressionConfig::GZip
        };
        assert_eq!(expected.config.compression_config, compression, "{name}");

        let entry = expected
            .entry(target())
            .ok_or("Missing modeled fixture entry")?;
        let protected = entry
            .fields
            .get("Protected extra")
            .ok_or("Missing protected fixture field")?;
        assert!(protected.is_protected(), "{name}");
        assert_eq!(protected.get(), " private 東京 🔒 ", "{name}");
        assert_eq!(
            expected
                .meta
                .custom_data
                .get("org.example.fixture")
                .ok_or("Missing modeled fixture custom data")?
                .value,
            Some(CustomDataValue::String("opaque metadata & 雪".into())),
            "{name}"
        );
        let attachment_entry = expected
            .entry(EntryId::from_uuid(Uuid::from_u128(13)))
            .ok_or("Missing attachment fixture entry")?;
        let (filename, attachment) = attachment_entry
            .attachments_named()
            .next()
            .ok_or("Missing modeled attachment")?;
        assert_eq!(
            (filename, attachment.data.get().as_slice()),
            ("sample.bin", ATTACHMENT),
            "{name}"
        );
        let history = entry
            .history
            .as_ref()
            .ok_or("Missing modeled fixture history")?
            .get_entries();
        assert_eq!(history.len(), 1, "{name}");
        let historic = history
            .first()
            .ok_or("Missing modeled fixture history version")?;
        assert_eq!(historic.get_password(), Some("historical 🔑"), "{name}");
        assert!(
            historic
                .fields
                .get(fields::PASSWORD)
                .ok_or("Missing historical fixture field")?
                .is_protected(),
            "{name}"
        );

        expected
            .entry_mut(target())
            .ok_or("Missing expected entry for fixture edit")?
            .set_protected(fields::PASSWORD, EDITED);
        vault.change_password(target(), EDITED).map_err(|error| {
            std::io::Error::other(format!("Apply modeled fixture edit: {error:?}"))
        })?;
        let snapshot = vault.save_snapshot().map_err(|error| {
            std::io::Error::other(format!("Serialize modeled fixture: {error:?}"))
        })?;
        assert!(
            Database::parse(&snapshot, key())? == expected,
            "{name} modeled contents changed"
        );
        let reopened = Vault::open(&snapshot, MASTER)
            .map_err(|error| std::io::Error::other(format!("Reopen modeled fixture: {error:?}")))?;
        assert!(
            reopened.save_key.is_none(),
            "{name} output gained write access"
        );

        // The independent reader uses a fresh temporary directory and these fixed filenames.
        if let Some(directory) = &output {
            File::create_new(Path::new(directory).join(format!("{name}.kdbx")))?
                .write_all(&snapshot)?;
        }
    }
    Ok(())
}

#[test]
fn kdbx40_preflight_refuses_to_edit_or_serialize_even_with_a_test_key(
) -> Result<(), Box<dyn std::error::Error>> {
    let mut vault = isolated_vault(V4_0)?;
    assert_eq!(vault.db.config.version, DatabaseVersion::KDB4(0));
    let mut output = Vec::new();
    assert!(matches!(
        vault.db.save(&mut output, key()),
        Err(DatabaseSaveError::UnsupportedVersion)
    ));
    assert!(output.is_empty());
    assert_eq!(
        vault.change_password(target(), EDITED),
        Err(Error::ReadOnly)
    );
    assert_eq!(vault.save_snapshot(), Err(Error::ReadOnly));
    assert_eq!(vault.serialize(MASTER), Err(Error::ReadOnly));
    assert_eq!(
        vault
            .db
            .entry(target())
            .ok_or("Read expected synthetic corpus entry")?
            .get_password(),
        Some(" original 🔑 ")
    );
    assert_eq!(
        Database::parse(LEGACY, key())?.config.version,
        DatabaseVersion::KDB3(1)
    );
    Ok(())
}

#[test]
fn modeled_equality_misses_namespaced_xml_and_force_once_metadata(
) -> Result<(), Box<dyn std::error::Error>> {
    // Compare the actual embedded XML. The parsed model alone cannot detect these losses.
    let before = xml(NAMESPACED)?;
    assert_eq!(before.matches("<ext:Extension ").count(), 7);
    for location in [
        "file",
        "meta",
        "root",
        "group-times",
        "entry",
        "history",
        "custom-data",
    ] {
        assert!(before.contains(&format!(">unknown-{location}</ext:Extension>")));
    }
    for location in ["protected-field", "attachment"] {
        assert!(before.contains(&format!(":label=\"unknown-{location}\"")));
    }
    assert!(before.contains("<MasterKeyChangeForceOnce>True</MasterKeyChangeForceOnce>"));

    let db = Database::parse(NAMESPACED, key())?;
    let &(_, reference) = MATRIX.first().ok_or("Missing reference corpus fixture")?;
    assert!(db == Database::parse(reference, key())?);
    let mut output = Vec::new();
    db.save(&mut output, key())?;
    assert!(db == Database::parse(&output, key())?);
    let after = xml(&output)?;
    for marker in [
        "urn:commonsafe:synthetic-extension",
        "unknown-",
        "MasterKeyChangeForceOnce",
    ] {
        assert!(!after.contains(marker), "unexpectedly retained {marker}");
    }
    Ok(())
}

#[test]
fn direct_group_extension_is_rejected_during_model_parse() -> Result<(), Box<dyn std::error::Error>>
{
    assert!(xml(UNKNOWN_GROUP_CHILD)?.contains(">unknown-group-child</"));
    let error = Database::parse(UNKNOWN_GROUP_CHILD, key())
        .err()
        .ok_or("Expected synthetic group extension rejection")?;
    assert!(
        error.to_string().contains("expected `Group` or `Entry`"),
        "{error}"
    );
    Ok(())
}

#[test]
fn unknown_xml_extensions_are_lost_in_an_isolated_roundtrip(
) -> Result<(), Box<dyn std::error::Error>> {
    let before = xml(UNKNOWN)?;
    for payload in ["unknown-meta", "unknown-entry"] {
        assert!(before.contains(&format!(
            "<CommonsafeFixtureExtension>{payload}</CommonsafeFixtureExtension>"
        )));
    }
    let mut vault = isolated_vault(UNKNOWN)?;
    vault.change_password(target(), EDITED).map_err(|error| {
        std::io::Error::other(format!("Edit synthetic corpus fixture: {error:?}"))
    })?;
    let output = vault.save_snapshot().map_err(|error| {
        std::io::Error::other(format!("Save synthetic corpus fixture: {error:?}"))
    })?;
    assert!(!xml(&output)?.contains("CommonsafeFixtureExtension"));
    let reopened = Vault::open(&output, MASTER).map_err(|error| {
        std::io::Error::other(format!("Read synthetic corpus fixture: {error:?}"))
    })?;
    assert!(reopened.save_key.is_none());
    assert_eq!(
        reopened
            .db
            .entry(target())
            .ok_or("Read expected synthetic corpus entry")?
            .get_password(),
        Some(EDITED)
    );
    Ok(())
}

#[test]
fn duplicate_current_uuid_is_distinct_from_history_reusing_its_entry_uuid(
) -> Result<(), Box<dyn std::error::Error>> {
    let uuid = "<UUID>AAAAAAAAAAAAAAAAAAAACw==</UUID>";
    assert_eq!(
        MATRIX
            .first()
            .map(|(_, bytes)| xml(bytes).map(|text| text.matches(uuid).count()))
            .transpose()?,
        Some(2),
        "entry and history"
    );
    assert_eq!(
        xml(DUPLICATE_UUID)?.matches(uuid).count(),
        3,
        "two current entries and history"
    );
    let err = Database::parse(DUPLICATE_UUID, key())
        .err()
        .ok_or("Expected synthetic duplicate identity rejection")?;
    assert!(
        err.to_string().contains("already exists in the database"),
        "{err}"
    );
    Ok(())
}

fn export_rich_specimen(name: &str, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(directory) = std::env::var_os("COMMONSAFE_RICH_TEST_OUTPUT") {
        File::create_new(Path::new(&directory).join(name))?.write_all(bytes)?;
    }
    Ok(())
}

#[test]
fn independent_standard_inner_key_qualifies_for_a_test_only_title_edit() -> std::io::Result<()> {
    check_independent_rich_edit(
        include_bytes!("../../../../fixtures/compatibility-rich/pykeepass-rich-standard-key.kdbx"),
        "commonsafe-edited-pykeepass-standard-key.kdbx",
    )
}

#[test]
fn independent_legacy_inner_key_qualifies_for_a_test_only_title_edit() -> std::io::Result<()> {
    check_independent_rich_edit(
        include_bytes!("../../../../fixtures/compatibility-rich/pykeepass-rich.kdbx"),
        "commonsafe-edited-pykeepass.kdbx",
    )
}

#[test]
fn independent_passkey_fields_are_preserved_in_test_only_title_edit() -> std::io::Result<()> {
    check_independent_rich_edit(
        include_bytes!("../../../../fixtures/compatibility-rich/pykeepass-passkey.kdbx"),
        "commonsafe-edited-pykeepass-passkey.kdbx",
    )
}

fn check_independent_rich_edit(source: &[u8], candidate_name: &str) -> std::io::Result<()> {
    const TITLE: &str = "Independent synthetic login";
    const EDIT: &str = "CommonSafe edited synthetic login";
    let id = EntryId::from_uuid(Uuid::from_u128(25));
    let original = source.to_vec();

    let mut import = Vault::open(source, MASTER)
        .map_err(|error| std::io::Error::other(format!("Open independent fixture: {error:?}")))?;
    assert_eq!(
        import.edit_entry(id, super::EntryField::Title, EDIT),
        Err(Error::ReadOnly)
    );
    assert_eq!(import.serialize(MASTER), Err(Error::ReadOnly));

    let mut expected =
        Database::parse_kdbx41_for_write(source, key(), || false).map_err(|error| {
            std::io::Error::other(format!("Read expected fixture model: {error:?}"))
        })?;
    let entry = expected
        .entry(id)
        .ok_or_else(|| std::io::Error::other("Missing rich fixture entry"))?;
    assert_eq!(entry.get_title(), Some(TITLE));
    assert_eq!(entry.parent().name, "Services");
    assert_eq!(
        entry
            .parent()
            .parent()
            .ok_or_else(|| std::io::Error::other("Missing fixture parent group"))?
            .name,
        "Household"
    );
    assert_eq!(entry.get("Email"), Some("synthetic@example.invalid"));
    assert_eq!(
        entry.get("Recovery reference"),
        Some("private synthetic 東京")
    );
    assert!(entry
        .fields
        .get("Recovery reference")
        .ok_or_else(|| std::io::Error::other("Missing fixture reference field"))?
        .is_protected());
    assert_eq!(entry.tags, ["family", "sample"]);
    assert_eq!(entry.times.expires, Some(true));
    assert_eq!(
        entry
            .custom_icon()
            .ok_or_else(|| std::io::Error::other("Missing rich fixture icon"))?
            .name
            .as_deref(),
        Some("Independent synthetic icon")
    );
    let protected = entry
        .attachment_by_name("live.bin")
        .ok_or_else(|| std::io::Error::other("Missing live fixture attachment"))?;
    assert_eq!(protected.data.get().as_slice(), &[0, 255, 17, 0]);
    assert!(protected.data.is_protected());
    assert_eq!(
        entry
            .attachment_by_name("alias.bin")
            .ok_or_else(|| std::io::Error::other("Missing fixture attachment alias"))?
            .id(),
        protected.id()
    );
    let history = entry
        .historical(0)
        .ok_or_else(|| std::io::Error::other("Missing historical fixture entry"))?;
    assert_eq!(history.get_password(), Some("old synthetic password"));
    assert_eq!(
        history
            .attachment_by_name("original.bin")
            .ok_or_else(|| std::io::Error::other("Missing historical fixture attachment"))?
            .id(),
        protected.id()
    );
    let plain = entry
        .attachment_by_name("plain.bin")
        .ok_or_else(|| std::io::Error::other("Missing plain fixture attachment"))?;
    assert_eq!(plain.data.get().as_slice(), &[9, 0, 13]);
    assert!(!plain.data.is_protected());

    let mut writable = isolated_vault(source)?;
    writable
        .edit_entry(id, super::EntryField::Title, EDIT)
        .map_err(|error| std::io::Error::other(format!("Edit fixture title: {error:?}")))?;
    let candidate = writable
        .save_snapshot()
        .map_err(|error| std::io::Error::other(format!("Save fixture snapshot: {error:?}")))?;
    expected
        .entry_mut(id)
        .ok_or_else(|| std::io::Error::other("Missing expected fixture entry"))?
        .set_unprotected(fields::TITLE, EDIT);
    let reopened = Database::parse_kdbx41_for_write(&candidate, key(), || false)
        .map_err(|error| std::io::Error::other(format!("Read edited fixture model: {error:?}")))?;
    assert_eq!(reopened, expected);
    assert_eq!(source, original);
    assert!(Vault::open(&candidate, MASTER)
        .map_err(|error| std::io::Error::other(format!("Reopen edited fixture: {error:?}")))?
        .save_key
        .is_none());
    export_rich_specimen(candidate_name, &candidate)
}

#[test]
fn rich_created_vault_reopens_without_dropping_untouched_fields(
) -> Result<(), Box<dyn std::error::Error>> {
    use keepass::db::{CustomDataItem, GroupId, Times, Value};

    let created = Times::epoch();
    let group_id = GroupId::from_uuid(Uuid::from_u128(0x100));
    let archive_id = GroupId::from_uuid(Uuid::from_u128(0x101));
    let trash_id = GroupId::from_uuid(Uuid::from_u128(0x102));
    let removed_id = Uuid::from_u128(0x200);
    let create_key = || DatabaseKey::new().with_password(MASTER);
    let mut db = Database::new();
    db.config.kdf_config = KdfConfig::Aes { rounds: 1_000 };
    db.meta.recyclebin_enabled = Some(true);
    db.meta.recyclebin_uuid = Some(trash_id.uuid());
    db.meta.custom_data.insert(
        "org.example.synthetic".to_owned(),
        CustomDataItem {
            value: Some(CustomDataValue::String("opaque-app-data".into())),
            last_modification_time: Some(created),
        },
    );
    db.deleted_objects.insert(removed_id, Some(created));
    db.root_mut().name = "Synthetic family".into();
    let mut root = db.root_mut();
    root.add_group_with_id(trash_id)?.name = "Recycle Bin".into();
    let mut group = root.add_group_with_id(group_id)?;
    group.name = "Household".into();
    group.tags.push("group-sentinel".into());
    let mut archive = group.add_group_with_id(archive_id)?;
    archive.name = "Archive".into();
    let mut entry = archive.add_entry_with_id(target())?;
    entry.set_unprotected(fields::TITLE, "Synthetic service");
    entry.set_unprotected("Email", "synthetic@example.invalid");
    entry.set_protected("Recovery reference", "dummy 東京");
    entry.set_protected(fields::PASSWORD, "older synthetic value");
    entry.set_protected(fields::NOTES, "first synthetic line\nsecond synthetic line");
    entry.tags.push("entry-sentinel".into());
    entry.quality_check = false;
    entry.times.expires = Some(true);
    entry.times.expiry = created;
    entry.times.creation = Some(created);
    entry.times.usage_count = Some(17);
    let prior = (*entry).clone();
    entry
        .history
        .get_or_insert_with(Default::default)
        .add_entry(prior);
    entry.set_protected(fields::PASSWORD, "current synthetic value");
    entry.add_attachment("fixture.bin", Value::protected(ATTACHMENT.to_vec()));
    let png = data_encoding::BASE64.decode(
        b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aJxsAAAAASUVORK5CYII=",
    )?;
    let mut icon = entry.set_icon_custom_new(png.clone());
    icon.name = Some("Synthetic icon".into());
    icon.last_modification_time = Some(created);
    entry.move_to(group_id)?;

    let mut source = Vec::new();
    db.save(&mut source, create_key())?;
    let mut writable = isolated_vault(&source)?;
    writable
        .edit_entry(target(), super::EntryField::Title, "Edited service")
        .map_err(|error| {
            std::io::Error::other(format!("Edit fictional rich fixture title: {error:?}"))
        })?;
    let candidate = writable.save_snapshot().map_err(|error| {
        std::io::Error::other(format!("Serialize edited rich fixture: {error:?}"))
    })?;
    assert_ne!(source, candidate);
    export_rich_specimen("commonsafe-created-rich.kdbx", &candidate)?;

    for (bytes, title) in [
        (source.as_slice(), "Synthetic service"),
        (candidate.as_slice(), "Edited service"),
    ] {
        // Verify the raw authenticated XML as well as values from the typed model.
        // In particular, the expected markers come from the fixture, not a second parse.
        let embedded = xml(bytes)?;
        for marker in [
            "<Key>Email</Key>",
            "<Value>synthetic@example.invalid</Value>",
            "<Key>Recovery reference</Key><Value Protected=\"True\">",
            "<Name>Synthetic icon</Name>",
            "<LastModificationTime>",
            "<PreviousParentGroup>",
            "<QualityCheck>False</QualityCheck>",
            "<Tags>group-sentinel</Tags>",
            "<Tags>entry-sentinel</Tags>",
            "<Expires>True</Expires>",
            "<UsageCount>17</UsageCount>",
            "<DeletedObject>",
            "<RecycleBinUUID>",
            "<History>",
            "<Key>fixture.bin</Key>",
            "<Key>org.example.synthetic</Key>",
        ] {
            assert!(embedded.contains(marker), "missing XML marker {marker}");
        }
        let parsed = Database::parse(bytes, create_key())?;
        let checked = Database::parse_kdbx41_for_write(bytes, create_key(), || false)?;
        assert_eq!(parsed, checked);
        let entry = parsed.entry(target()).ok_or("Missing rich fixture entry")?;
        assert_eq!(entry.get_title(), Some(title));
        assert_eq!(entry.parent().id(), group_id);
        assert_eq!(
            entry
                .previous_parent()
                .ok_or("Missing previous parent")?
                .id(),
            archive_id
        );
        assert_eq!(entry.get("Email"), Some("synthetic@example.invalid"));
        assert!(!entry
            .fields
            .get("Email")
            .ok_or("Missing Email field")?
            .is_protected());
        assert_eq!(entry.get("Recovery reference"), Some("dummy 東京"));
        assert!(entry
            .fields
            .get("Recovery reference")
            .ok_or("Missing recovery reference field")?
            .is_protected());
        assert_eq!(
            entry.get(fields::NOTES),
            Some("first synthetic line\nsecond synthetic line")
        );
        assert!(entry
            .fields
            .get(fields::NOTES)
            .ok_or("Missing fictional notes")?
            .is_protected());
        assert_eq!(entry.get_password(), Some("current synthetic value"));
        assert_eq!(entry.times.creation, Some(created));
        assert_eq!(entry.times.expiry, created);
        assert_eq!(entry.times.expires, Some(true));
        assert_eq!(entry.times.usage_count, Some(17));
        assert!(!entry.quality_check);
        assert_eq!(entry.tags, ["entry-sentinel"]);
        assert_eq!(entry.parent().tags, ["group-sentinel"]);
        assert_eq!(
            entry
                .history
                .as_ref()
                .ok_or("Missing rich fixture history")?
                .get_entries()
                .first()
                .ok_or("Missing first history version")?
                .get_password(),
            Some("older synthetic value")
        );
        let attachment = entry
            .attachment_by_name("fixture.bin")
            .ok_or("Missing rich fixture attachment")?;
        assert_eq!(attachment.data.get().as_slice(), ATTACHMENT);
        assert!(attachment.data.is_protected());
        let icon = entry.custom_icon().ok_or("Missing rich fixture icon")?;
        assert_eq!(icon.data, png);
        assert_eq!(icon.name.as_deref(), Some("Synthetic icon"));
        assert_eq!(icon.last_modification_time, Some(created));
        assert_eq!(
            parsed
                .recycle_bin()
                .ok_or("Missing rich fixture recycle bin")?
                .id(),
            trash_id
        );
        assert_eq!(
            parsed.deleted_objects.get(&removed_id),
            Some(&Some(created))
        );
        assert_eq!(
            parsed
                .meta
                .custom_data
                .get("org.example.synthetic")
                .ok_or("Missing synthetic custom metadata")?
                .last_modification_time,
            Some(created)
        );
        let mut ordinary = Vault::open(bytes, MASTER).map_err(|error| {
            std::io::Error::other(format!("Open rich fixture as ordinary vault: {error:?}"))
        })?;
        assert_eq!(
            ordinary.change_password(target(), EDITED),
            Err(Error::ReadOnly)
        );
        assert_eq!(ordinary.serialize(MASTER), Err(Error::ReadOnly));
    }
    Ok(())
}

#[test]
fn attachment_reverse_links_cover_live_and_historical_versions(
) -> Result<(), Box<dyn std::error::Error>> {
    use keepass::db::Value;

    let mut db = Database::new();
    db.config.kdf_config = KdfConfig::Aes { rounds: 1_000 };
    let mut root = db.root_mut();
    let mut entry = root.add_entry_with_id(target())?;
    entry.set_unprotected(fields::TITLE, "Historical synthetic");
    entry.add_attachment("shared.bin", Value::protected(vec![0, 7, 255]));
    let history = (*entry).clone();
    entry
        .history
        .get_or_insert_with(Default::default)
        .add_entry(history);
    entry.set_unprotected(fields::TITLE, "Live synthetic");
    entry.add_attachment("distinct.bin", Value::unprotected(vec![9, 0, 13]));
    let mut source = Vec::new();
    db.save(&mut source, key())?;

    let check = |bytes: &[u8], expected_live| -> Result<(), Box<dyn std::error::Error>> {
        let reopened = Database::parse(bytes, key())?;
        let live = reopened
            .entry(target())
            .ok_or("Missing live attachment fixture entry")?;
        let prior = live
            .historical(0)
            .ok_or("Missing historical attachment fixture entry")?;
        let shared = live
            .attachment_by_name("shared.bin")
            .ok_or("Missing shared attachment")?;
        assert_eq!(
            shared.id(),
            prior
                .attachment_by_name("shared.bin")
                .ok_or("Missing historical shared attachment")?
                .id()
        );
        assert_eq!(shared.data.get().as_slice(), &[0, 7, 255]);
        assert!(shared.data.is_protected());
        let current = shared
            .entries(false)
            .map(|entry| {
                entry
                    .get_title()
                    .map(str::to_owned)
                    .ok_or("Missing live fixture title")
            })
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(current, [expected_live]);
        let mut all = shared
            .entries(true)
            .map(|entry| {
                entry
                    .get_title()
                    .map(str::to_owned)
                    .ok_or("Missing retained fixture title")
            })
            .collect::<Result<Vec<_>, _>>()?;
        all.sort_unstable();
        let mut expected = [expected_live, "Historical synthetic"];
        expected.sort_unstable();
        assert_eq!(all, expected);
        let distinct = live
            .attachment_by_name("distinct.bin")
            .ok_or("Missing distinct attachment")?;
        assert_ne!(shared.id(), distinct.id());
        assert_eq!(distinct.data.get().as_slice(), &[9, 0, 13]);
        assert!(!distinct.data.is_protected());
        assert_eq!(distinct.entries(true).count(), 1);
        assert!(prior.attachment_by_name("distinct.bin").is_none());
        let embedded = xml(bytes)?;
        assert_eq!(
            embedded
                .matches("<Key>shared.bin</Key><Value Ref=\"0\"")
                .count(),
            2
        );
        assert_eq!(
            embedded
                .matches("<Key>distinct.bin</Key><Value Ref=\"1\"")
                .count(),
            1
        );
        Ok(())
    };
    check(&source, "Live synthetic")?;
    let mut writable = isolated_vault(&source)?;
    writable
        .edit_entry(target(), super::EntryField::Title, "Edited synthetic")
        .map_err(|error| {
            std::io::Error::other(format!("Edit live attachment fixture title: {error:?}"))
        })?;
    check(
        &writable.save_snapshot().map_err(|error| {
            std::io::Error::other(format!("Serialize edited attachment fixture: {error:?}"))
        })?,
        "Edited synthetic",
    )?;
    Ok(())
}

#[test]
fn strict_write_open_refuses_authenticated_xml_that_the_read_model_loses(
) -> Result<(), Box<dyn std::error::Error>> {
    for bytes in [UNKNOWN, NAMESPACED] {
        let read = Vault::open(bytes, MASTER).map_err(|error| {
            std::io::Error::other(format!("Read synthetic corpus fixture: {error:?}"))
        })?;
        assert_eq!(
            read.db
                .entry(target())
                .ok_or("Read expected synthetic corpus entry")?
                .get_title(),
            Some(TITLE)
        );
        assert!(read.save_key.is_none());
        let result = Database::parse_kdbx41_for_write(bytes, key(), || false);
        assert_eq!(
            result
                .err()
                .ok_or("Expected synthetic fixture write refusal")?
                .to_string(),
            "Authenticated KDBX XML is outside the lossless write profile"
        );
    }
    assert!(Database::parse_kdbx41_for_write(UNKNOWN_GROUP_CHILD, key(), || false).is_err());
    assert!(Database::parse_kdbx41_for_write(DUPLICATE_UUID, key(), || false).is_err());
    assert!(Database::parse_kdbx41_for_write(V4_0, key(), || false).is_err());
    assert!(Database::parse_kdbx41_for_write(
        NAMESPACED,
        DatabaseKey::new().with_password("wrong synthetic key"),
        || false,
    )
    .is_err());
    Ok(())
}
