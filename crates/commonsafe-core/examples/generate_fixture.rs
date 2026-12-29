//! Writes a fresh synthetic interoperability fixture to a new file.
use keepass::{
    db::{fields, CustomDataItem, CustomDataValue, Value},
    Database, DatabaseKey,
};
use std::{error::Error, fs::File};

fn main() -> Result<(), Box<dyn Error>> {
    let mut db = Database::new();
    db.meta.custom_data.insert(
        "org.example.unknown".into(),
        CustomDataItem {
            value: Some(CustomDataValue::String("opaque synthetic metadata".into())),
            last_modification_time: None,
        },
    );
    let mut root = db.root_mut();
    let mut outer = root.add_group();
    outer.name = "Synthetic".into();
    let mut inner = outer.add_group();
    inner.name = "Nested".into();
    let mut entry = inner.add_entry();
    entry.set_unprotected(fields::TITLE, "Interop");
    entry.set_protected(fields::PASSWORD, "synthetic-history");
    entry.set_protected("Protected custom", "synthetic-custom");
    entry.add_attachment(
        "sample.txt",
        Value::unprotected(b"Synthetic attachment".to_vec()),
    );
    let prior = (*entry).clone();
    entry
        .history
        .get_or_insert_with(Default::default)
        .add_entry(prior);
    entry.set_protected(fields::PASSWORD, "synthetic-before");
    let mut output = File::create_new(
        std::env::args_os()
            .nth(1)
            .ok_or("expected new output path")?,
    )?;
    db.save(
        &mut output,
        DatabaseKey::new().with_password("commonsafe-test"),
    )?;
    Ok(())
}
