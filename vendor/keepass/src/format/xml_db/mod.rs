//! XML (de)serialization for KeePass databases.
//!
//! This module provides types that mirror the ones in `crate::db`, but are tailored to closely fit
//! the XML structure of KeePass databases for easy `#[derive(Serialize, Deserialize)]`.
//!
//! See <https://keepass.info/help/download/KDBX_XML.xsd> for an XML schema.

pub mod custom_serde;
pub mod entry;
pub mod group;
pub mod meta;
pub mod tags;
pub mod times;
pub mod timestamp;

use serde::{Deserialize, Serialize, Serializer};

use base64::{engine::general_purpose as base64_engine, Engine as _};
use std::collections::{HashMap, HashSet};
use thiserror::Error;
use uuid::Uuid;

use crate::{
    crypt::ciphers::Cipher,
    db::{GroupId, Value},
    format::xml_db::{
        custom_serde::cs_opt_string, entry::UnprotectError, group::Group, meta::Meta, timestamp::Timestamp,
    },
};
#[cfg(feature = "save_kdbx4")]
use crate::{crypt::CryptographyError, db::DatabaseSaveError};

pub fn parse_xml(
    data: &[u8],
    header_attachments: &[Value<Vec<u8>>],
    inner_decryptor: &mut dyn Cipher,
) -> Result<crate::db::Database, ParseXmlError> {
    let kdbx: KeePassFile = quick_xml::de::from_reader(data)?;
    Ok(kdbx.xml_to_db(inner_decryptor, header_attachments)?)
}

/// Errors that can occur during parsing of the inner XML database of a KDBX file
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ParseXmlError {
    /// Errors related to XML deserialization or serialization.
    #[error("Error parsing XML inside KDBX: {0}")]
    Xml(#[from] quick_xml::DeError),

    /// Errors related to unprotecting entries, such as decryption failures or unsupported
    /// encryption methods.
    #[error("Error unprotecting entry: {0}")]
    Unprotect(#[from] UnprotectError),
}

#[cfg(feature = "save_kdbx4")]
#[allow(clippy::type_complexity)]
pub fn to_xml(
    db: &crate::db::Database,
    inner_encryptor: &mut dyn Cipher,
) -> Result<(Vec<u8>, Vec<crate::db::Value<Vec<u8>>>), DatabaseSaveError> {
    // The file refers to attachments by their position in the inner header,
    // so the IDs must run 0..n; removing an attachment leaves a gap.
    let renumbered;
    let db = if db.has_dense_attachment_ids() {
        db
    } else {
        renumbered = db.with_dense_attachment_ids();
        &renumbered
    };
    let xml = writer_xml(db, inner_encryptor)?.as_bytes().to_vec();

    let mut attachments: Vec<(usize, Value<Vec<u8>>)> = db
        .attachments
        .iter()
        .map(|(id, attachment)| (id.id(), attachment.data.clone()))
        .collect();

    attachments.sort_by_key(|(id, _)| *id);

    let attachments = attachments.into_iter().map(|(_, data)| data).collect();

    Ok((xml, attachments))
}

#[cfg(feature = "save_kdbx4")]
pub(crate) fn writer_xml(
    db: &crate::db::Database,
    inner_encryptor: &mut dyn Cipher,
) -> Result<zeroize::Zeroizing<String>, DatabaseSaveError> {
    let kdbx = KeePassFile::db_to_xml(db, inner_encryptor)?;
    Ok(zeroize::Zeroizing::new(quick_xml::se::to_string_with_root("KeePassFile", &kdbx)?))
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct KeePassFile {
    meta: Meta,
    root: Root,
}

impl KeePassFile {
    /// Convert from XML representation to database representation.
    fn xml_to_db(
        mut self,
        inner_decryptor: &mut dyn Cipher,
        header_attachments: &[Value<Vec<u8>>],
    ) -> Result<crate::db::Database, UnprotectError> {
        let mut db = crate::db::Database::new_with_root_id(GroupId::from_uuid(self.root.group.uuid.0));

        let mut attachments = HashMap::new();

        // convert header attachments (KDBX4-style) to database attachments
        for (i, header_attachment) in header_attachments.iter().enumerate() {
            let attachment = crate::db::Attachment {
                id: crate::db::AttachmentId::new(i),
                entries: HashSet::new(),
                data: header_attachment.clone(),
            };
            attachments.insert(attachment.id, attachment);
        }

        // convert XML attachments (KDBX3-style) to database attachments
        if let Some(binaries) = self.meta.binaries.take() {
            for binary in binaries.binaries {
                // Entries point at the pool by the ID attribute (`<Value Ref="N"/>`),
                // so the attachment has to keep that ID.
                let id = crate::db::AttachmentId::new(binary.id);
                let data = binary.xml_to_db(inner_decryptor)?;

                if attachments
                    .insert(
                        id,
                        crate::db::Attachment {
                            id,
                            entries: HashSet::new(),
                            data,
                        },
                    )
                    .is_some()
                {
                    return Err(UnprotectError::DuplicateAttachmentId);
                }
            }
        }

        let custom_icons = self
            .meta
            .custom_icons
            .take()
            .map(|ci| {
                ci.icons
                    .into_iter()
                    .map(|icon| {
                        let ci: crate::db::CustomIcon = icon.into();
                        (ci.id, ci)
                    })
                    .collect()
            })
            .unwrap_or_default();

        db.meta = self.meta.into();

        db.deleted_objects = self
            .root
            .deleted_objects
            .map(|del_objs| {
                del_objs
                    .objects
                    .into_iter()
                    .map(|obj| (obj.uuid.0, obj.deletion_time.map(|ts| ts.time)))
                    .collect()
            })
            .unwrap_or_default();

        self.root
            .group
            .xml_to_db_handle(db.root_mut(), &custom_icons, inner_decryptor)?;

        db.attachments = attachments;
        db.custom_icons = custom_icons;

        // Forward references come from each entry version. Restore the reverse
        // relationships against the live UUID and the exact history index.
        for (&entry_id, entry) in &db.entries {
            let history = entry
                .history
                .iter()
                .flat_map(|history| history.entries.iter());
            let versions = std::iter::once((None, entry)).chain(
                history
                    .enumerate()
                    .map(|(index, entry)| (Some(index), entry)),
            );
            for (index, version) in versions {
                for attachment_id in version.attachments.values() {
                    let attachment = db
                        .attachments
                        .get_mut(attachment_id)
                        .ok_or(UnprotectError::MissingAttachment)?;
                    attachment.entries.insert((entry_id, index));
                }
                if let Some(crate::db::Icon::Custom(icon_id)) = version.icon {
                    if let Some(icon) = db.custom_icons.get_mut(&icon_id) {
                        icon.entries.insert((entry_id, index));
                    }
                }
            }
        }

        let group_ids: Vec<crate::db::GroupId> = db.groups.keys().copied().collect();
        for group_id in group_ids {
            if let Some(crate::db::Icon::Custom(icon_id)) =
                db.groups.get(&group_id).and_then(|g| g.icon.as_ref())
            {
                if let Some(icon) = db.custom_icons.get_mut(icon_id) {
                    icon.groups.insert(group_id);
                }
            }
        }

        Ok(db)
    }

    /// Convert from database representation to XML representation.
    #[cfg(feature = "save_kdbx4")]
    fn db_to_xml(db: &crate::db::Database, inner_cipher: &mut dyn Cipher) -> Result<Self, CryptographyError> {
        use crate::format::xml_db::meta::Icon;

        let group = Group::db_to_xml(db.root(), inner_cipher)?;

        let mut meta: Meta = db.meta.clone().into();
        meta.custom_icons.get_or_insert_default().icons =
            db.custom_icons.values().cloned().map(Icon::from).collect();

        let deleted_objects = if db.deleted_objects.is_empty() {
            None
        } else {
            Some(DeletedObjects {
                objects: db
                    .deleted_objects
                    .iter()
                    .map(|(uuid, deletion_time)| DeletedObject {
                        uuid: UUID(*uuid),
                        deletion_time: deletion_time.map(Timestamp::from),
                    })
                    .collect(),
            })
        };

        Ok(KeePassFile {
            meta,
            root: Root {
                group,
                deleted_objects,
            },
        })
    }
}

/// A UUID deserialized from a Base64 string.
#[allow(clippy::upper_case_acronyms)] // Keep the name consistent with KeePass XML schema
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct UUID(Uuid);

impl<'de> Deserialize<'de> for UUID {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let input = String::deserialize(deserializer)?;

        let v = base64_engine::STANDARD
            .decode(input)
            .map_err(serde::de::Error::custom)?;

        let uuid = Uuid::from_slice(&v).map_err(serde::de::Error::custom)?;
        Ok(UUID(uuid))
    }
}

impl Serialize for UUID {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let b64 = base64_engine::STANDARD.encode(self.0.as_bytes());
        serializer.serialize_str(&b64)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Root {
    #[serde(rename = "Group")]
    pub group: Group,

    #[serde(default, rename = "DeletedObjects")]
    pub deleted_objects: Option<DeletedObjects>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DeletedObjects {
    #[serde(default, rename = "DeletedObject")]
    pub objects: Vec<DeletedObject>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DeletedObject {
    #[serde(rename = "UUID")]
    uuid: UUID,

    #[serde(
        default,
        rename = "DeletionTime",
        alias = "deletion_time",
        with = "cs_opt_string"
    )]
    deletion_time: Option<Timestamp>,
}

#[allow(clippy::unwrap_used)]
#[cfg(test)]
mod tests {

    use super::*;

    #[derive(Serialize, Deserialize)]
    struct Test<T>(T);

    #[test]
    fn attachment_xml_rejects_invalid_references_and_duplicate_names() {
        let xml = |fields: &str| {
            format!(
            "<KeePassFile><Meta/><Root><Group><UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><Name>Fixture</Name><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAg==</UUID>{fields}</Entry></Group></Root></KeePassFile>"
        )
        };
        let pool = [Value::unprotected(vec![1]), Value::protected(vec![2])];
        for fields in [
            r#"<Binary><Key>Missing</Key><Value Ref="2"/></Binary>"#,
            r#"<Binary><Key>Negative</Key><Value Ref="-1"/></Binary>"#,
            r#"<Binary><Key>Absent</Key><Value/></Binary>"#,
            r#"<Binary><Key>Same</Key><Value Ref="0"/></Binary><Binary><Key>Same</Key><Value Ref="1"/></Binary>"#,
            r#"<History><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAg==</UUID><Binary><Key>Missing</Key><Value Ref="2"/></Binary></Entry></History>"#,
        ] {
            let mut cipher = crate::crypt::ciphers::PlainCipher::new(&[]).unwrap();
            assert!(
                parse_xml(xml(fields).as_bytes(), &pool, &mut cipher).is_err(),
                "{}",
                fields
            );
        }

        let duplicate_id = xml("").replace(
            "<Meta/>",
            r#"<Meta><Binaries><Binary ID="0">Aw==</Binary></Binaries></Meta>"#,
        );
        let mut cipher = crate::crypt::ciphers::PlainCipher::new(&[]).unwrap();
        assert!(matches!(
            parse_xml(duplicate_id.as_bytes(), &pool, &mut cipher),
            Err(ParseXmlError::Unprotect(
                UnprotectError::DuplicateAttachmentId
            ))
        ));

        let xml = xml(
            r#"<Binary><Key>Current alias</Key><Value Ref="0"/></Binary><Binary><Key>Second alias</Key><Value Ref="0"/></Binary><History><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAg==</UUID><Binary><Key>Prior alias</Key><Value Ref="0"/></Binary></Entry></History>"#,
        );
        let mut cipher = crate::crypt::ciphers::PlainCipher::new(&[]).unwrap();
        let db = parse_xml(xml.as_bytes(), &pool, &mut cipher).unwrap();
        let live = db.iter_all_entries().next().unwrap();
        let prior = live.historical(0).unwrap();
        let shared = live.attachment_by_name("Current alias").unwrap();
        assert_eq!(
            prior.attachment_by_name("Prior alias").unwrap().id(),
            shared.id()
        );
        assert_eq!(
            live.attachment_by_name("Second alias").unwrap().id(),
            shared.id()
        );
        assert_eq!(shared.entries(false).count(), 1);
        assert_eq!(shared.entries(true).count(), 2);
    }

    #[cfg(feature = "save_kdbx4")]
    #[test]
    fn attachment_mutation_preserves_aliases_other_entries_and_history() {
        let xml = br#"<KeePassFile><Meta/><Root><Group>
          <UUID>AAAAAAAAAAAAAAAAAAAAAQ==</UUID><Name>Fixture</Name>
          <Entry>
            <UUID>AAAAAAAAAAAAAAAAAAAAAg==</UUID>
            <Binary><Key>Disposable</Key><Value Ref="0"/></Binary>
            <Binary><Key>Delete Alias</Key><Value Ref="1"/></Binary>
            <Binary><Key>Keep Alias</Key><Value Ref="1"/></Binary>
            <History><Entry><UUID>AAAAAAAAAAAAAAAAAAAAAg==</UUID>
              <Binary><Key>Historical</Key><Value Ref="1"/></Binary>
              <Binary><Key>Historical Alias</Key><Value Ref="1"/></Binary>
            </Entry></History>
          </Entry>
          <Entry><UUID>AAAAAAAAAAAAAAAAAAAAAw==</UUID>
            <Binary><Key>Sibling</Key><Value Ref="1"/></Binary>
          </Entry>
        </Group></Root></KeePassFile>"#;
        let mut cipher = crate::crypt::ciphers::PlainCipher::new(&[]).unwrap();
        let pool = [Value::unprotected(vec![7]), Value::protected(vec![0, 255])];
        let mut db = parse_xml(xml, &pool, &mut cipher).unwrap();
        db.config.kdf_config = crate::config::KdfConfig::Aes { rounds: 1_000 };
        let primary = crate::db::EntryId::from_uuid(Uuid::from_u128(2));
        let sibling_id = crate::db::EntryId::from_uuid(Uuid::from_u128(3));
        db.entry_mut(primary).unwrap().remove_attachment_by_name("Disposable");
        let normalized = db.checked_kdbx4_attachment_layout().unwrap();
        let key = || crate::DatabaseKey::new().with_password("Synthetic sparse aliases");
        let mut encrypted = Vec::new();
        db.save(&mut encrypted, key()).unwrap();
        let reopened = crate::Database::parse(&encrypted, key()).unwrap();
        assert_eq!(*normalized, reopened);
        let live = reopened.entry(primary).unwrap();
        let historical = live.historical(0).unwrap();
        let shared = live.attachment_by_name("Keep Alias").unwrap();
        assert_eq!(shared.id().id(), 0);
        assert_eq!(historical.attachment_by_name("Historical Alias").unwrap().id(), shared.id());
        assert_eq!(shared.entries(true).count(), 3);

        let mut entry = db.entry_mut(primary).unwrap();
        entry.remove_attachment_by_name("Delete Alias");
        let original = entry.as_ref().attachment_by_name("Keep Alias").unwrap().id();
        assert_eq!(entry.as_ref().attachment(original).unwrap().entries(false).count(), 2);
        assert_eq!(entry.as_ref().attachment(original).unwrap().entries(true).count(), 3);
        entry.add_attachment("Keep Alias", Value::unprotected(vec![3, 9]));
        let live = db.entry(primary).unwrap();
        let replaced = live.attachment_by_name("Keep Alias").unwrap();
        assert_ne!(replaced.id(), original);
        assert_eq!(replaced.data.get().as_slice(), &[3, 9]);
        assert!(!replaced.data.is_protected());
        let historic = live.historical(0).unwrap();
        assert_eq!(historic.attachment_by_name("Historical").unwrap().id(), original);
        assert_eq!(historic.attachment_by_name("Historical Alias").unwrap().id(), original);
        let sibling = db.entry(sibling_id).unwrap();
        let retained = sibling.attachment_by_name("Sibling").unwrap();
        assert_eq!(retained.data.get().as_slice(), &[0, 255]);
        assert!(retained.data.is_protected());
        assert_eq!(retained.entries(false).count(), 1);
        assert_eq!(retained.entries(true).count(), 2);

        let mut primary_entry = db.entry_mut(primary).unwrap();
        primary_entry.historical(0).unwrap().remove_attachment_by_id(original);
        let live = db.entry(primary).unwrap();
        assert!(live.historical(0).unwrap().attachments().next().is_none());
        assert_eq!(live.attachment_by_name("Keep Alias").unwrap().data.get().as_slice(), &[3, 9]);
        let sibling = db.entry(sibling_id).unwrap();
        assert_eq!(sibling.attachment_by_name("Sibling").unwrap().entries(true).count(), 1);
        assert!(db.checked_kdbx4_attachment_layout().is_some());
    }

    #[cfg(feature = "save_kdbx4")]
    #[test]
    fn attachment_layout_rejects_dangling_forward_and_stale_reverse_references() {
        let mut db = crate::db::Database::new();
        let mut root = db.root_mut();
        let mut entry = root.add_entry();
        let entry_id = entry.id();
        let attachment_id = entry.add_attachment("test", Value::unprotected(vec![1])).id();
        assert!(db.checked_kdbx4_attachment_layout().is_some());

        let mut stale = db.clone();
        stale.attachments.get_mut(&attachment_id).unwrap().entries.insert((entry_id, Some(4)));
        assert!(stale.checked_kdbx4_attachment_layout().is_none());

        let mut missing = db.clone();
        missing.attachments.get_mut(&attachment_id).unwrap().entries.clear();
        assert!(missing.checked_kdbx4_attachment_layout().is_none());

        db.attachments.remove(&attachment_id).unwrap();
        assert!(db.checked_kdbx4_attachment_layout().is_none());
    }

    #[test]
    fn test_deserialize_uuid() {
        let uuid_str = "AAECAwQFBgcICQoLDA0ODw==";
        let uuid: UUID = quick_xml::de::from_str(uuid_str).unwrap();
        assert_eq!(
            uuid.0.as_bytes(),
            &[0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f]
        );
    }

    #[test]
    fn test_serialize_uuid() {
        let uuid = UUID(Uuid::from_bytes([
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e, 0x0f,
        ]));
        let serialized = quick_xml::se::to_string(&Test(uuid)).unwrap();
        assert_eq!(serialized, "<Test>AAECAwQFBgcICQoLDA0ODw==</Test>");
    }

    #[test]
    fn test_serialize_deleted_object_deletion_time() {
        let deleted_object = DeletedObject {
            uuid: UUID(Uuid::nil()),
            deletion_time: Some(Timestamp::new_iso8601(
                chrono::NaiveDateTime::parse_from_str("2026-08-15T12:34:56", "%Y-%m-%dT%H:%M:%S").unwrap(),
            )),
        };

        let serialized = quick_xml::se::to_string_with_root("DeletedObject", &deleted_object).unwrap();

        assert!(serialized.contains("<DeletionTime>"));
        assert!(!serialized.contains("<deletion_time>"));
    }

    #[test]
    fn test_deserialize_legacy_deleted_object_deletion_time() {
        let deleted_object: DeletedObject = quick_xml::de::from_str(
            "<DeletedObject><UUID>AAAAAAAAAAAAAAAAAAAAAA==</UUID><deletion_time>2026-08-15T12:34:56Z</deletion_time></DeletedObject>",
        )
        .unwrap();

        assert!(deleted_object.deletion_time.is_some());
    }

    #[cfg(feature = "save_kdbx4")]
    #[test]
    fn test_serialize_deletion_time_mode() {
        let xml = r#"<KeePassFile>
            <Meta></Meta>
            <Root>
               <Group><UUID>tP/vJ/3uSHyomfPZ4dXVlg==</UUID><Name></Name></Group>
               <DeletedObjects>
                   <DeletedObject>
                       <UUID>30lsaI9KSYefuJb0PHSRiw==</UUID>
                       <DeletionTime>io8Y4g4AAAA=</DeletionTime>
                   </DeletedObject>
               </DeletedObjects>
            </Root>
        </KeePassFile>"#;
        let mut cipher = crate::config::InnerCipherConfig::Plain.get_cipher(&[]).unwrap();
        let db = parse_xml(xml.as_bytes(), &[], &mut *cipher).unwrap();
        let kdbx = KeePassFile::db_to_xml(&db, &mut *cipher).unwrap();
        let xml = quick_xml::se::to_string_with_root("DeletedObjects", &kdbx.root.deleted_objects).unwrap();
        assert!(xml.contains("<DeletionTime>io8Y4g4AAAA=</DeletionTime>"));
    }
}
