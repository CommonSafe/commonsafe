//! Local advisory findings for a committed, app-owned synthetic vault.

#![deny(clippy::undocumented_unsafe_blocks, clippy::missing_safety_doc)]

use super::*;
use crate::{group_is_live, with_session_state, CancelCheck, Vault, MAX_EDIT_BYTES};
use std::{collections::BTreeMap, sync::atomic::Ordering};

#[cfg(test)]
#[path = "vault_checkup_tests.rs"]
mod tests;

const MAX_EXPIRY_WINDOW: i64 = 30 * 24 * 60 * 60;
const MAX_PATTERN_BYTES: usize = 1024;
const SHORT: u32 = 1;
const SINGLE_REPEAT: u32 = 2;
const BLOCK_REPEAT: u32 = 4;
const URL_UNAVAILABLE: u32 = 1;
const PATTERN_UNAVAILABLE: u32 = 2;

const MAX_ENTRIES: usize = crate::created_model::MAX_CREATED_ENTRIES;

#[derive(Debug, PartialEq, Eq)]
struct Missing {
    entry: Uuid,
    username: bool,
    password: bool,
    url: bool,
    ambiguous_identity: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Findings {
    duplicates: Vec<Vec<Uuid>>,
    reuse: Vec<Vec<Uuid>>,
    missing: Vec<Missing>,
    expired: Vec<Uuid>,
    advisory: Vec<(u32, Uuid, u32)>,
}

// Keep credentials borrowed while grouping. The returned findings contain
// only entry IDs and flags, with no account keys, digests, or field values.
#[derive(Clone, Copy)]
struct WebAddress<'a> {
    secure: bool,
    host: &'a str,
    port: u16,
    suffix: &'a str,
}

impl<'a> WebAddress<'a> {
    #[deny(clippy::string_slice)]
    fn parse(url: &'a str) -> Option<Self> {
        if url.len() > MAX_EDIT_BYTES || !url.is_ascii() {
            return None;
        }
        let (scheme, rest) = url.split_once("://")?;
        let (secure, default_port) = if scheme.eq_ignore_ascii_case("https") {
            (true, 443)
        } else if scheme.eq_ignore_ascii_case("http") {
            (false, 80)
        } else {
            return None;
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, suffix) = rest.split_at_checked(end)?;
        let (host, port) = if let Some((host, port)) = authority.split_once(':') {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            (host, port.parse().ok()?)
        } else {
            (authority, default_port)
        };
        if port == 0
            || host.len() > 253
            || !host.split('.').all(|label| {
                (1..=63).contains(&label.len())
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return None;
        }
        let last = host.rsplit('.').next()?;
        let numeric = last.bytes().all(|b| b.is_ascii_digit())
            || last
                .strip_prefix("0x")
                .or_else(|| last.strip_prefix("0X"))
                .is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()));
        if numeric && host.parse::<std::net::Ipv4Addr>().is_err() {
            return None;
        }
        let mut rest = suffix.bytes();
        let mut fragment = false;
        while let Some(byte) = rest.next() {
            match byte {
                b'%' if rest.next().is_some_and(|b| b.is_ascii_hexdigit())
                    && rest.next().is_some_and(|b| b.is_ascii_hexdigit()) => {}
                b'#' if !fragment => fragment = true,
                b'/' | b'?' | b':' | b'@' | b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*'
                | b'+' | b',' | b';' | b'=' | b'-' | b'.' | b'_' | b'~' => {}
                b if b.is_ascii_alphanumeric() => {}
                _ => return None,
            }
        }
        Some(Self {
            secure,
            host,
            port,
            suffix: if suffix.is_empty() { "/" } else { suffix },
        })
    }
}

#[derive(Clone, Copy)]
struct Account<'a> {
    site: WebAddress<'a>,
    username: &'a str,
}

impl<'a> Account<'a> {
    #[cfg(test)]
    fn qualify(url: &'a str, username: &'a str) -> Option<Self> {
        Self::from_site(WebAddress::parse(url)?, username)
    }

    fn from_site(site: WebAddress<'a>, username: &'a str) -> Option<Self> {
        if username.len() > MAX_EDIT_BYTES
            || username.is_empty()
            || username.trim() != username
            || username.chars().any(char::is_control)
            || !site.suffix.starts_with('/')
        {
            return None;
        }
        Some(Self { site, username })
    }
}

impl Ord for Account<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let a = self.site;
        let b = other.site;
        a.secure
            .cmp(&b.secure)
            .then_with(|| {
                a.host
                    .bytes()
                    .map(|v| v.to_ascii_lowercase())
                    .cmp(b.host.bytes().map(|v| v.to_ascii_lowercase()))
            })
            .then_with(|| {
                (a.port, a.suffix, self.username).cmp(&(b.port, b.suffix, other.username))
            })
    }
}
impl PartialOrd for Account<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Account<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Account<'_> {}

#[deny(clippy::arithmetic_side_effects, clippy::indexing_slicing)]
fn password_observations(value: &str) -> (u32, bool) {
    if value.is_empty() {
        return (0, false);
    }
    if value.len() > MAX_PATTERN_BYTES {
        return (0, true);
    }
    let mut reasons = if value.chars().count() < 8 { SHORT } else { 0 };
    let bytes = value.as_bytes();
    if !bytes.iter().all(u8::is_ascii_graphic) {
        return (reasons, true);
    }
    if bytes.len() >= 4
        && bytes
            .first()
            .is_some_and(|first| bytes.iter().all(|byte| byte == first))
    {
        reasons |= SINGLE_REPEAT;
    } else if (2..=4).any(|size| {
        let mut chunks = bytes.chunks_exact(size);
        chunks.remainder().is_empty()
            && chunks
                .next()
                .is_some_and(|first| chunks.len() >= 2 && chunks.all(|chunk| chunk == first))
    }) {
        reasons |= BLOCK_REPEAT;
    }
    (reasons, false)
}

fn group(mut entries: Vec<Uuid>) -> Vec<Uuid> {
    entries.sort_unstable();
    entries
}

fn scan(vault: &Vault, now: i64, window: i64, cancelled: impl Fn() -> bool) -> Option<Findings> {
    if !(0..=MAX_EXPIRY_WINDOW).contains(&window) {
        return None;
    }
    let through = now.checked_add(window)?;
    // Keep the bounded entry references alive so grouping can borrow field data.
    let entries: Vec<_> = vault.db.iter_all_entries().take(MAX_ENTRIES + 1).collect();
    if entries.len() > MAX_ENTRIES {
        return None;
    }
    let mut result = Findings::default();
    let mut accounts = BTreeMap::<Account<'_>, Vec<Uuid>>::new();
    let mut passwords = BTreeMap::<&str, BTreeMap<Account<'_>, Vec<Uuid>>>::new();

    for entry in &entries {
        if cancelled() {
            return None;
        }
        if !group_is_live(&vault.db, entry.parent_id()) {
            continue;
        }
        let username = entry.get_username().unwrap_or_default();
        let password = entry.get_password().unwrap_or_default();
        let url = entry.get_url().unwrap_or_default();
        // A URL without any login marker can be an ordinary bookmark.
        if username.trim().is_empty() && password.is_empty() {
            continue;
        }
        let id = entry.id().uuid();
        let site = WebAddress::parse(url);
        let qualified = site.and_then(|site| Account::from_site(site, username));
        let missing = Missing {
            entry: id,
            username: username.trim().is_empty(),
            password: password.is_empty(),
            url: url.trim().is_empty(),
            ambiguous_identity: qualified.is_none()
                && !username.trim().is_empty()
                && !url.trim().is_empty(),
        };
        if missing.username || missing.password || missing.url || missing.ambiguous_identity {
            result.missing.push(missing);
        }
        if entry.times.expires == Some(true) {
            let expiry = entry.times.expiry_unix_seconds();
            if expiry <= now {
                result.expired.push(id);
            } else if expiry <= through {
                result.advisory.push((6, id, 0));
            }
        }
        if site.is_some_and(|site| !site.secure) {
            result.advisory.push((5, id, 0));
        }
        let (password_reasons, pattern_unavailable) = password_observations(password);
        if password_reasons != 0 {
            result.advisory.push((7, id, password_reasons));
        }
        let unavailable = (if !url.is_empty() && site.is_none() {
            URL_UNAVAILABLE
        } else {
            0
        }) | (if pattern_unavailable {
            PATTERN_UNAVAILABLE
        } else {
            0
        });
        if unavailable != 0 {
            result.advisory.push((8, id, unavailable));
        }
        if let Some(account) = qualified {
            if !password.is_empty() && password.len() <= MAX_EDIT_BYTES {
                let bucket = passwords.entry(password).or_default();
                bucket.entry(account).or_default().push(id);
            }
            accounts.entry(account).or_default().push(id);
        }
    }
    result.duplicates = accounts
        .into_values()
        .filter(|ids| ids.len() > 1)
        .map(group)
        .collect();
    result.reuse = passwords
        .into_values()
        .filter(|ids| ids.len() > 1)
        .map(|ids| group(ids.into_values().flatten().collect()))
        .collect();
    result.duplicates.sort_unstable();
    result.reuse.sort_unstable();
    result.expired.sort_unstable();
    result.advisory.sort_unstable();
    result.missing.sort_unstable_by_key(|missing| missing.entry);
    (!cancelled()).then_some(result)
}

struct Scope {
    workspace: Uuid,
    handle: u64,
    revision: u64,
    base: Committed,
}

impl Scope {
    fn bind(editor: &CreatedVault) -> Option<Self> {
        let Access::Editing(handle) = editor.access else {
            return None;
        };
        let base = editor.workspace.load().ok()?;
        if editor.latest.as_ref() != Some(&base) {
            return None;
        }
        let revision = with_session_result(handle, |vault| {
            vault.write_key()?;
            vault.app_owned_revision
        })?;
        Some(Self {
            workspace: editor.workspace.id(),
            handle,
            revision,
            base,
        })
    }

    fn run(
        &self,
        editor: &CreatedVault,
        now: i64,
        window: i64,
        cancel: impl Fn() -> bool + std::panic::RefUnwindSafe,
    ) -> Option<Findings> {
        if editor.workspace.id() != self.workspace
            || !matches!(editor.access, Access::Editing(handle) if handle == self.handle)
            || editor.latest.as_ref() != Some(&self.base)
            || cancel()
        {
            return None;
        }
        with_session_state(self.handle, |vault, closing| {
            let cancelled = || closing.load(Ordering::Acquire) || cancel();
            if vault.app_owned_revision? != self.revision {
                return None;
            }
            let saved = Vault {
                db: Vault::parse_bounded(
                    &self.base.snapshot.bytes,
                    vault.write_key()?.clone(),
                    cancelled,
                    true,
                )
                .ok()?,
                save_key: None,
                app_owned_revision: None,
            };
            if vault.db != saved.db {
                return None;
            }
            let result = scan(vault, now, window, cancelled)?;
            (!cancelled() && editor.workspace.load().ok()? == self.base).then_some(result)
        })
    }
}

type Visitor = extern "C" fn(*mut c_void, u32, u32, *const u8, u32);

/// # Safety
/// The non-null revision output must be aligned and exclusively writable for the
/// full call, disjoint from the editor and callback context. The visitor and
/// cancellation context stay live synchronously; the visitor borrows one UUID
/// only during its call, and neither callback may reenter or wait on the vault ABI.
/// Visitor output is provisional until a zero return.
#[deny(clippy::cast_possible_truncation)]
#[no_mangle]
pub unsafe extern "C" fn commonsafe_synthetic_checkup_visit(
    editor: &CreatedVault,
    session: u64,
    now: i64,
    window: i64,
    revision: *mut u64,
    context: *mut c_void,
    visit: Option<Visitor>,
    cancel: Option<CancelCheck>,
) -> i32 {
    let Some(visit) = visit else { return 1 };
    if revision.is_null() || !editor.workspace.is_test_library() || editor.session() != session {
        return 1;
    }
    let Some(scope) = Scope::bind(editor) else {
        return 1;
    };
    let cancelled = || cancel.is_some_and(|probe| probe(context) != 0);
    let Some(result) = scope.run(editor, now, window, cancelled) else {
        return 1;
    };
    with_session_state(session, |live, closing| {
        if live.app_owned_revision != Some(scope.revision)
            || editor.workspace.load().ok()? != scope.base
        {
            return None;
        }
        let emit = |kind, group, id: Uuid, flags| {
            if closing.load(Ordering::Acquire) || cancelled() {
                return None;
            }
            visit(context, kind, group, id.as_bytes().as_ptr(), flags);
            Some(())
        };
        for (kind, groups) in [(1, result.duplicates), (2, result.reuse)] {
            for (index, ids) in groups.iter().enumerate() {
                let group = u32::try_from(index).ok()?;
                for id in ids {
                    emit(kind, group, *id, 0)?;
                }
            }
        }
        for item in result.missing {
            let flags = u32::from(item.username)
                | (u32::from(item.password) << 1)
                | (u32::from(item.url) << 2)
                | (u32::from(item.ambiguous_identity) << 3);
            emit(3, 0, item.entry, flags)?;
        }
        for id in result.expired {
            emit(4, 0, id, 0)?;
        }
        for (kind, id, flags) in result.advisory {
            emit(kind, 0, id, flags)?;
        }
        if cancelled()
            || closing.load(Ordering::Acquire)
            || editor.workspace.load().ok()? != scope.base
        {
            return None;
        }
        // SAFETY: The revision pointer was checked non-null at entry; caller guarantees aligned
        // exclusive storage through successful final validation.
        unsafe { revision.write(scope.revision) };
        Some(())
    })
    .map_or(1, |()| 0)
}

#[no_mangle]
pub extern "C" fn commonsafe_synthetic_checkup_is_current(
    editor: &CreatedVault,
    session: u64,
    revision: u64,
) -> i32 {
    i32::from(
        editor.workspace.is_test_library()
            && matches!(editor.access, Access::Editing(handle) if handle == session)
            && with_session_result(session, |vault| vault.app_owned_revision) == Some(revision)
            && editor.verified_latest().is_some(),
    )
}
