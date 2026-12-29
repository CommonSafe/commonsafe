//! Writes the synthetic duplicate-title fixture to a new file.
use keepass::{db::fields, Database, DatabaseKey};
use std::{error::Error, fs::File};

fn main() -> Result<(), Box<dyn Error>> {
    let mut db = Database::new();
    let mut root = db.root_mut();
    root.name = "Synthetic".into();
    let mut group = root.add_group();
    group.name = "Duplicates".into();
    for (username, url, password) in [
        ("first-user", "https://first.example", "synthetic-first"),
        ("second-user", "https://second.example", "synthetic-second"),
    ] {
        let mut entry = group.add_entry();
        entry.set_unprotected(fields::TITLE, "Shared login");
        entry.set_unprotected(fields::USERNAME, username);
        entry.set_unprotected(fields::URL, url);
        entry.set_protected(fields::PASSWORD, password);
    }
    let path = std::env::args_os()
        .nth(1)
        .ok_or("expected new output path")?;
    let mut output = File::create_new(path)?;
    db.save(
        &mut output,
        DatabaseKey::new().with_password("commonsafe-test"),
    )?;
    Ok(())
}
