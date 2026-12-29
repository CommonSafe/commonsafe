pub const MASTER: &str = "commonsafe-corpus";
pub const EDITED: &str = " updated 🔑 ";
pub const TARGET: u128 = 11;
pub const TITLE: &str = "Café & 雪";
pub const GROUP_PATH: &str = "Compatibility / Équipe / 深い";
pub const ATTACHMENT: &[u8] = &[0, 255, 10, 128, 0, 65, 13];

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/compatibility-v1/",
            $name,
            ".kdbx"
        ))
    };
}

pub const MATRIX: &[(&str, &[u8])] = &[
    ("4.1-aes-aes", fixture!("4.1-aes-aes")),
    ("4.1-aes-argon2d", fixture!("4.1-aes-argon2d")),
    ("4.1-aes-argon2id", fixture!("4.1-aes-argon2id")),
    ("4.1-chacha20-aes", fixture!("4.1-chacha20-aes")),
    ("4.1-chacha20-argon2d", fixture!("4.1-chacha20-argon2d")),
    ("4.1-chacha20-argon2id", fixture!("4.1-chacha20-argon2id")),
    ("4.1-twofish-aes", fixture!("4.1-twofish-aes")),
    ("4.1-twofish-argon2d", fixture!("4.1-twofish-argon2d")),
    ("4.1-twofish-argon2id", fixture!("4.1-twofish-argon2id")),
];
pub const LEGACY: &[u8] = fixture!("3.1-aes-aes");
pub const V4_0: &[u8] = fixture!("4.0-aes-aes");
pub const UNKNOWN: &[u8] = fixture!("4.1-unknown-xml");
pub const NAMESPACED: &[u8] = fixture!("4.1-namespaced-xml");
pub const UNKNOWN_GROUP_CHILD: &[u8] = fixture!("4.1-unknown-group-child");
pub const DUPLICATE_UUID: &[u8] = fixture!("4.1-duplicate-uuid");
