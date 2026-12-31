//! Fixture-only configurable generation. The ordinary generator is independent.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::*;
use crate::{with_session_state, CancelCheck};
use std::sync::atomic::Ordering;
use zeroize::Zeroizing;

const SYMBOLS: &[u8] = b"!@#$%^&*()-_=+[]{}:;,.?";
const SYMBOL_CLASS: u32 = 8;
const CLASSES: [&[u8]; 4] = [
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZ",
    b"abcdefghijklmnopqrstuvwxyz",
    b"0123456789",
    SYMBOLS,
];
const CLASS_MASK: u32 = 0b1111;
const OMIT_AMBIGUOUS: u32 = 0b1_0000;
const AMBIGUOUS: &[u8] = b"0O1lI";
const MAX_CANDIDATES: usize = 128;
const MAX_DRAW_BLOCKS: usize = 8;

struct Policy {
    length: usize,
    required: u32,
    alphabet: Vec<(u8, u32)>,
}

impl Policy {
    fn new(length: usize, flags: u32, permitted: Option<&[u8]>) -> Option<Self> {
        let required = flags & CLASS_MASK;
        if !(16..=128).contains(&length)
            || required == 0
            || flags & !(CLASS_MASK | OMIT_AMBIGUOUS) != 0
        {
            return None;
        }
        if let Some(symbols) = permitted {
            if required & SYMBOL_CLASS == 0
                || symbols.is_empty()
                || symbols.len() > SYMBOLS.len()
                || symbols.iter().enumerate().any(|(index, byte)| {
                    !SYMBOLS.contains(byte) || symbols.iter().take(index).any(|prior| prior == byte)
                })
            {
                return None;
            }
        }
        let mut alphabet = Vec::new();
        for (index, class) in CLASSES.iter().enumerate() {
            let bit = 1 << index;
            if required & bit == 0 {
                continue;
            }
            let class = if bit == SYMBOL_CLASS {
                permitted.unwrap_or(class)
            } else {
                class
            };
            let start = alphabet.len();
            alphabet.extend(
                class
                    .iter()
                    .copied()
                    .filter(|byte| flags & OMIT_AMBIGUOUS == 0 || !AMBIGUOUS.contains(byte))
                    .map(|byte| (byte, bit)),
            );
            if alphabet.len() == start {
                return None;
            }
        }
        // A single-symbol alphabet would make every password identical.
        if alphabet.len() < 2 {
            return None;
        }
        Some(Self {
            length,
            required,
            alphabet,
        })
    }

    fn generate(
        &self,
        mut fill: impl FnMut(&mut [u8]) -> Option<()>,
        cancelled: impl Fn() -> bool,
    ) -> Option<Zeroizing<[u8; 128]>> {
        let mut output = Zeroizing::new([0; 128]);
        let mut random = Zeroizing::new([0; 128]);
        let random = random.get_mut(..self.length)?;
        for _ in 0..MAX_CANDIDATES {
            let mut position = 0usize;
            let mut seen = 0;
            for _ in 0..MAX_DRAW_BLOCKS {
                if cancelled() {
                    return None;
                }
                fill(random)?;
                for &byte in random.iter() {
                    if let Some(index) = unbiased_index(byte, self.alphabet.len()) {
                        let &(character, class) = self.alphabet.get(index)?;
                        *output.get_mut(position)? = character;
                        seen |= class;
                        position = position.checked_add(1)?;
                        if position == self.length {
                            break;
                        }
                    }
                }
                if position == self.length {
                    // Each full candidate is initially uniform. Rejecting the
                    // whole candidate preserves uniformity among valid strings.
                    if seen == self.required && !cancelled() {
                        return Some(output);
                    }
                    break;
                }
            }
            // The byte-rejection bound must fail closed, not recycle partial draws.
            if position != self.length {
                return None;
            }
        }
        None
    }
}

fn unbiased_index(byte: u8, alphabet_len: usize) -> Option<usize> {
    let count = usize::from(byte);
    let remainder = 256usize.checked_rem(alphabet_len)?;
    let limit = 256usize.checked_sub(remainder)?;
    (count < limit).then_some(count)?.checked_rem(alphabet_len)
}

/// Generate and apply only to a selected editable synthetic entry's in-memory draft.
/// The entry UUID pointer addresses 16 readable bytes. Cancellation probes are synchronous
/// and cannot re-enter the ABI. Only a status code leaves Rust.
#[no_mangle]
/// # Safety
/// The editor remains live throughout the call; non-null entry spans 16 initialized immutable
/// bytes. A non-null symbols pointer spans symbols_len initialized immutable bytes in one
/// allocation even for zero length. A supplied cancel callback has a live context, returns
/// normally without reentry or waiting on the session, and retains no borrowed storage.
pub unsafe extern "C" fn commonsafe_synthetic_password_policy_apply(
    editor: &CreatedVault,
    session: u64,
    entry: *const u8,
    revision: u64,
    length: usize,
    flags: u32,
    symbols: *const u8,
    symbols_len: usize,
    context: *mut c_void,
    cancel: Option<CancelCheck>,
) -> i32 {
    if entry.is_null()
        || !editor.workspace.is_test_library()
        || !matches!(editor.access, Access::Editing(handle) if handle == session)
    {
        return 1;
    }
    if symbols_len > SYMBOLS.len() || (symbols.is_null() && symbols_len != 0) {
        return 1;
    }
    let permitted =
        // SAFETY: The pointer is non-null in this branch; length was bounded. Caller guarantees
        // readable immutable span, even if empty.
        (!symbols.is_null()).then(|| unsafe { std::slice::from_raw_parts(symbols, symbols_len) });
    let Some(policy) = Policy::new(length, flags, permitted) else {
        return 1;
    };
    // SAFETY: The entry pointer passed the null check; the caller provides 16 initialized bytes,
    // alignment one.
    let entry = EntryId::from_uuid(Uuid::from_bytes(unsafe { entry.cast::<[u8; 16]>().read() }));
    with_session_state(session, |vault, closing| {
        let cancelled =
            || closing.load(Ordering::Acquire) || cancel.is_some_and(|check| check(context) != 0);
        if vault.app_owned_revision != Some(revision) || cancelled() {
            return None;
        }
        vault.write_key()?;
        vault.live_entry(entry)?;
        let bytes = policy.generate(|dst| getrandom::fill(dst).ok(), cancelled)?;
        let password = std::str::from_utf8(bytes.get(..length)?).ok()?;
        if cancelled() {
            return None;
        }
        vault.change_password(entry, password).ok()
    })
    .map_or(1, |()| 0)
}

#[cfg(test)]
mod tests {
    #![deny(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn required<T>(value: Option<T>, context: &'static str) -> std::io::Result<T> {
        value.ok_or_else(|| std::io::Error::other(context))
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn password_policy_rejection_is_uniform_across_every_supported_alphabet() -> std::io::Result<()>
    {
        for flags in 1..=31 {
            if flags == OMIT_AMBIGUOUS {
                continue;
            }
            let policy = required(
                Policy::new(16, flags, None),
                "Supported fixture policy rejected",
            )?;
            let len = policy.alphabet.len();
            let mut counts = vec![0; len];
            for byte in 0..=255 {
                if let Some(index) = unbiased_index(byte, len) {
                    *required(counts.get_mut(index), "Fixture alphabet index out of range")? += 1;
                }
            }
            assert!(counts.iter().all(|&count| count == 256 / len));
            let distinct: std::collections::BTreeSet<_> = policy
                .alphabet
                .iter()
                .map(|&(character, _)| character)
                .collect();
            assert_eq!(distinct.len(), len);
        }
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn password_policy_all_flags_and_length_boundaries_using_os_entropy() -> std::io::Result<()> {
        for flags in 1..=31 {
            if flags == OMIT_AMBIGUOUS {
                continue;
            }
            for length in [16, 32, 128] {
                let policy = required(
                    Policy::new(length, flags, None),
                    "Fixture flag/length combination rejected",
                )?;
                let output = required(
                    policy.generate(|dst| getrandom::fill(dst).ok(), || false),
                    "Fixture entropy generation failed",
                )?;
                let mut seen = 0;
                for byte in required(output.get(..length), "Fixture length not produced")? {
                    let class = policy
                        .alphabet
                        .iter()
                        .find(|&&(ch, _)| ch == *byte)
                        .map(|(_, bit)| bit);
                    assert!(class.is_some());
                    seen |= required(class, "Fixture character has no class")?;
                    assert!(flags & OMIT_AMBIGUOUS == 0 || !AMBIGUOUS.contains(byte));
                }
                assert_eq!(seen, flags & CLASS_MASK);
            }
        }
        for length in [0, 15, 129, usize::MAX] {
            assert!(Policy::new(length, CLASS_MASK, None).is_none());
        }
        for flags in [0, OMIT_AMBIGUOUS, 32, u32::MAX] {
            assert!(Policy::new(16, flags, None).is_none());
        }
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn password_policy_whole_candidates_are_rejected_and_work_is_bounded() -> std::io::Result<()> {
        let policy = required(
            Policy::new(16, 5, None),
            "Fixture candidate policy rejected",
        )?;
        let mut fills = 0;
        let output = policy.generate(
            |bytes| {
                fills += 1;
                bytes.fill(0);
                if fills == 2 {
                    *bytes.first_mut()? = 255; // Byte outside the equally partitioned range.
                    *bytes.get_mut(1)? = 26; // First digit in the selected alphabet.
                }
                Some(())
            },
            || false,
        );
        assert!(output.is_some() && fills == 3);
        let mut failed = 0;
        assert!(policy
            .generate(
                |bytes| {
                    failed += 1;
                    bytes.fill(0);
                    Some(())
                },
                || false
            )
            .is_none());
        assert_eq!(failed, MAX_CANDIDATES);
        let mut rejected = 0;
        assert!(policy
            .generate(
                |bytes| {
                    rejected += 1;
                    bytes.fill(255);
                    Some(())
                },
                || false
            )
            .is_none());
        assert_eq!(rejected, MAX_DRAW_BLOCKS);
        assert!(policy.generate(|_| None, || false).is_none());
        assert!(policy
            .generate(|_| panic!("cancelled before entropy request"), || true)
            .is_none());
        Ok(())
    }

    #[test]
    #[deny(clippy::unwrap_used, clippy::indexing_slicing)]
    fn password_policy_restricts_symbols_without_changing_the_default() -> std::io::Result<()> {
        let all = required(
            Policy::new(16, SYMBOL_CLASS, None),
            "Fixture symbol defaults rejected",
        )?;
        assert!(all
            .alphabet
            .iter()
            .map(|pair| pair.0)
            .eq(SYMBOLS.iter().copied()));
        let mixed = required(
            Policy::new(16, SYMBOL_CLASS | 4, Some(b"!@#$")),
            "Fixture mixed symbols rejected",
        )?;
        let mut seen = [0; 14];
        for byte in 0..=255 {
            if let Some(index) = unbiased_index(byte, mixed.alphabet.len()) {
                *required(seen.get_mut(index), "Fixture symbol index out of range")? += 1;
            }
        }
        assert_eq!(seen, [18; 14]);
        assert!(Policy::new(16, SYMBOL_CLASS, Some(b"!")).is_none());
        let restricted = required(
            Policy::new(16, SYMBOL_CLASS | 4, Some(b"!")),
            "Fixture restricted symbols rejected",
        )?;
        let password = required(
            restricted.generate(
                |bytes| {
                    bytes.fill(0);
                    *bytes.first_mut()? = 10;
                    Some(())
                },
                || false,
            ),
            "Fixture restricted generation failed",
        )?;
        assert!(
            password.first() == Some(&b'!')
                && required(password.get(1..16), "Fixture expected range missing")?
                    .iter()
                    .all(|&byte| byte == b'0')
        );
        for symbols in [
            b"".as_slice(),
            b"!!",
            b"!a",
            b" /",
            "é".as_bytes(),
            &[0],
            &[b'!'; 32],
        ] {
            assert!(Policy::new(16, SYMBOL_CLASS, Some(symbols)).is_none());
        }
        assert!(Policy::new(16, 4, Some(b"!")).is_none());
        assert!(Policy::new(15, SYMBOL_CLASS, Some(b"!")).is_none());
        Ok(())
    }

    #[test]
    fn password_policy_abi_refuses_cancel_revision_and_read_only() -> std::io::Result<()> {
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                crate::report_fixture_cleanup(std::fs::remove_dir_all(&self.0), module_path!());
            }
        }

        extern "C" fn cancelled(_: *mut c_void) -> i32 {
            1
        }

        let library = Arc::new(CreatedLibrary::new_test()?);
        let _cleanup = Cleanup(std::path::PathBuf::from(format!(
            "/private/tmp/commonsafe-library-test.{}",
            required(library.test_id(), "fixture library ID missing")?
        )));
        let password = uuid::Uuid::new_v4().to_string();
        let mut editor = CreatedVault::new_with(
            || CreatedStore::initialize_in_library(library, "Fictional password policy"),
            &password,
        )?;
        assert_eq!(editor.add("Fictional password entry"), 0);
        editor.save()?;
        let saved = editor.workspace.load()?;
        let session = editor.session();
        let model = || {
            required(
                with_session_result(session, |vault| {
                    Some((
                        vault.db.iter_all_entries().next()?.id(),
                        vault.app_owned_revision?,
                        vault.db.clone(),
                    ))
                }),
                "fixture model unavailable",
            )
        };
        let (entry, revision, before) = model()?;
        // SAFETY: The editor and temporary UUID remain live through the synchronous call; null
        // optional symbol and context pointers use zero length and the test cancellation callback
        // ignores context.
        let call = |editor: &CreatedVault, session, revision, cancel| unsafe {
            commonsafe_synthetic_password_policy_apply(
                editor,
                session,
                entry.uuid().as_bytes().as_ptr(),
                revision,
                16,
                15,
                ptr::null(),
                0,
                ptr::null_mut(),
                cancel,
            )
        };
        assert_eq!(call(&editor, session, revision, Some(cancelled)), 1);
        assert_eq!(call(&editor, session, revision + 1, None), 1);
        assert_eq!(call(&editor, 0, revision, None), 1);
        assert!(model()?.2 == before);
        assert_eq!(call(&editor, session, revision, None), 0);
        assert!(model()?.2 != before);
        assert_eq!(editor.workspace.load()?, saved);
        editor.lock();
        assert_eq!(call(&editor, session, revision, None), 1);
        let read_only = editor.reopen_read_only(&password);
        assert_ne!(read_only, 0);
        assert_eq!(call(&editor, read_only, revision, None), 1);
        assert_eq!(editor.workspace.load()?, saved);
        Ok(())
    }
}
