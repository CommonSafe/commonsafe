//! Generate the KDBX 4.1 matrix. All data and the master password are synthetic.
use keepass::{
    config::{CompressionConfig, DatabaseConfig, KdfConfig, OuterCipherConfig},
    db::{fields, CustomDataItem, CustomDataValue, EntryId, GroupId, Value},
    Database, DatabaseKey,
};
use std::{error::Error, fs, path::PathBuf};
use uuid::Uuid;

const MASTER: &str = "commonsafe-corpus";

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let directory = PathBuf::from(args.next().ok_or("expected a new output directory")?);
    if args.next().is_some() {
        return Err("expected exactly one output directory".into());
    }
    fs::create_dir(&directory)?;

    let mut db = synthetic_database()?;
    let default = DatabaseConfig::default();
    let KdfConfig::Argon2 { version, .. } = default.kdf_config else {
        return Err("expected the pinned library's Argon2d default".into());
    };
    let kdfs = [
        ("aes", KdfConfig::Aes { rounds: 1000 }),
        (
            "argon2d",
            KdfConfig::Argon2 {
                iterations: 2,
                memory: 1024 * 1024,
                parallelism: 1,
                version,
            },
        ),
        (
            "argon2id",
            KdfConfig::Argon2id {
                iterations: 2,
                memory: 1024 * 1024,
                parallelism: 1,
                version,
            },
        ),
    ];

    for (cipher_name, cipher) in [
        ("aes", OuterCipherConfig::AES256),
        ("chacha20", OuterCipherConfig::ChaCha20),
        ("twofish", OuterCipherConfig::Twofish),
    ] {
        db.config.outer_cipher_config = cipher;
        for (kdf_name, kdf) in &kdfs {
            db.config.kdf_config = kdf.clone();
            db.config.compression_config = if cipher_name == "twofish" && *kdf_name == "aes" {
                CompressionConfig::None
            } else {
                CompressionConfig::GZip
            };
            let mut output =
                fs::File::create_new(directory.join(format!("4.1-{cipher_name}-{kdf_name}.kdbx")))?;
            db.save(&mut output, DatabaseKey::new().with_password(MASTER))?;
        }
    }

    Ok(())
}

fn synthetic_database() -> Result<Database, Box<dyn Error>> {
    let mut db = Database::new_with_root_id(GroupId::from_uuid(Uuid::from_u128(1)));
    db.meta.custom_data.insert(
        "org.example.fixture".into(),
        CustomDataItem {
            value: Some(CustomDataValue::String("opaque metadata & 雪".into())),
            last_modification_time: None,
        },
    );

    let mut root = db.root_mut();
    root.name = "Compatibility".into();
    let mut outer = root.add_group_with_id(GroupId::from_uuid(Uuid::from_u128(2)))?;
    outer.name = "Équipe".into();
    let mut inner = outer.add_group_with_id(GroupId::from_uuid(Uuid::from_u128(3)))?;
    inner.name = "深い".into();

    let mut first = inner.add_entry_with_id(EntryId::from_uuid(Uuid::from_u128(11)))?;
    first.set_unprotected(fields::TITLE, "Café & 雪");
    first.set_unprotected(fields::USERNAME, " first <user> ");
    first.set_unprotected(fields::URL, "https://fixture.example/?a=1&b=2");
    first.set_protected("Protected extra", " private 東京 🔒 ");
    first.set_protected(fields::PASSWORD, "historical 🔑");
    let prior = (*first).clone();
    first
        .history
        .get_or_insert_with(Default::default)
        .add_entry(prior);
    first.set_protected(fields::PASSWORD, " original 🔑 ");

    let mut second = inner.add_entry_with_id(EntryId::from_uuid(Uuid::from_u128(12)))?;
    second.set_unprotected(fields::TITLE, "Café & 雪");
    second.set_unprotected(fields::USERNAME, "");
    second.set_unprotected(fields::URL, "");
    second.set_protected(fields::PASSWORD, "界".repeat(2048));

    let mut third = inner.add_entry_with_id(EntryId::from_uuid(Uuid::from_u128(13)))?;
    third.set_unprotected(fields::TITLE, "Binary sample");
    third.set_protected(fields::PASSWORD, "");
    third.add_attachment(
        "sample.bin",
        Value::unprotected(vec![0, 255, 10, 128, 0, 65, 13]),
    );
    Ok(db)
}
