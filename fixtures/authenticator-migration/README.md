# Fictional Authenticator migration fixtures

The two text files contain fictional version-1 migration URIs, with no image or real Authenticator export. The seed strings are the public RFC 6238 test vectors. Part zero omits the protobuf batch index and decodes as index zero. The tests accept reverse delivery and equivalent repeats of one part, then require a complete batch before preview or staging.

The wire layout follows the [Aegis interoperability schema](https://github.com/beemdevelopment/Aegis/blob/master/app/src/main/proto/google_auth.proto). The positive fixtures exercise SHA-1, SHA-256 and SHA-512, six and eight digits, Unicode names, URI delimiters, and two distinct records with the same label. The independent readback uses PyKeePass 4.1.1.post1 and Python's standard HMAC over the public test time.

To run the Rust fixture tests, use `cargo test --locked --offline --lib --all-features auth_migration` on macOS. If the qualified PyKeePass installation is available, set `COMMONSAFE_AUTH_MIGRATION_FIXTURE_PYTHON` to its Python executable. The independent checker receives only disposable encrypted KDBX bytes over stdin.
