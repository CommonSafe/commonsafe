//! Writes a synthetic TOTP fixture to a new file.
use keepass::{db::fields, Database, DatabaseKey};
use std::{error::Error, fs::File};

fn main() -> Result<(), Box<dyn Error>> {
    let mut db = Database::new();
    let mut root = db.root_mut();
    root.name = "Synthetic".into();
    let mut configured = root.add_entry();
    configured.set_unprotected(fields::TITLE, "Authenticator");
    configured.set_protected(
        fields::OTP,
        "otpauth://totp/Synthetic?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=8",
    );

    let mut plain = root.add_entry();
    plain.set_unprotected(fields::TITLE, "Without authenticator");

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
