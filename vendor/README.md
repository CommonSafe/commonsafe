# Vendored KDBX reader

`keepass/` comes from the crates.io `keepass` 0.17.0 archive (MIT). The published archive SHA-256 is `8025344cf174f72cccbac2a99640a8d1e82cf46922d57e06a45a32e49edfed16`, as recorded by the previous Cargo.lock. The root manifest selects this local source so resource checks can run inside the reader before it performs the expensive operations. Future updates should start from a verified upstream archive, review local patches, and rerun the fixture corpus.

The local XML loader also validates binary references and reconstructs attachment links for both current entries and their historical versions. This keeps the strict app-owned save verification meaningful. Missing references and duplicate names or binary IDs are errors. No format or crypto dependencies changed.

Named binary changes now preserve other aliases and references to different entry versions. The app-owned save caller validates the full forward and reverse attachment graph before applying the existing dense binary ID remapping, then compares the complete reopened model with the verified result.

The experimental app-owned KDBX 4.1 write check inspects authenticated header fields and dictionary encodings in addition to the XML projection. It rejects source data the writer would discard, including comments, unknown KDF parameters and reserved attachment flags. The ordinary read-only parse keeps its existing profile.

The Twofish CBC decoder now returns only the length of the validated PKCS#7 plaintext slice, as the AES decoder already does. Previously it returned the entire padded allocation; the ordinary parser could ignore padding after the root XML, while strict write-profile verification correctly rejected it. A direct all-padding-length regression and ordinary separately encrypted copy tests exercise this correction without relaxing parsing or authentication.
