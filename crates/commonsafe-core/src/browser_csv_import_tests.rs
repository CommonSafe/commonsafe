use super::*;

#[test]
#[deny(clippy::unwrap_used)]
fn browser_csv_presets_recognize_only_closed_header_signatures() -> Result<(), PresetError> {
    for (bytes, expected) in [
        (
            include_bytes!("../../../fixtures/browser-csv-import/chrome.csv").as_slice(),
            Source::Chrome,
        ),
        (
            include_bytes!("../../../fixtures/browser-csv-import/firefox.csv").as_slice(),
            Source::Firefox,
        ),
        (
            include_bytes!("../../../fixtures/browser-csv-import/apple.csv").as_slice(),
            Source::Apple,
        ),
        (
            b"url,name,password,username\nhttps://fixture.invalid,Fixture,p,u\n".as_slice(),
            Source::Chrome,
        ),
        (
            b"Title,URL,Username,Password\nFixture,https://fixture.invalid,u,p\n".as_slice(),
            Source::Apple,
        ),
    ] {
        assert_eq!(BrowserCsv::parse(bytes, None)?.source, expected);
        assert_eq!(BrowserCsv::parse(bytes, Some(expected))?.source, expected);
        assert!(
            matches!(
                BrowserCsv::parse(bytes, Some(Source::Firefox)),
                Err(PresetError::HeaderMismatch)
            ) || expected == Source::Firefox
        );
    }
    let extra = b"name,url,username,password,note,other\nF,https://fixture.invalid,u,p,,unknown\n";
    assert!(matches!(
        BrowserCsv::parse(extra, None),
        Err(PresetError::ChooseSourceOrMapping)
    ));
    assert!(matches!(
        BrowserCsv::parse(extra, Some(Source::Chrome)),
        Err(PresetError::HeaderMismatch)
    ));
    for (input, failure) in [
        (
            b"Title,URL,Url,Username,Password\na,b,c,d,e\n".as_slice(),
            Failure::Header,
        ),
        (
            b"name,url,username,password\na,b,c\n".as_slice(),
            Failure::Width,
        ),
        (
            b"name,url,username,password\na,b,c,\"d\n".as_slice(),
            Failure::Syntax,
        ),
    ] {
        assert!(
            matches!(BrowserCsv::parse(input, None), Err(PresetError::Csv(error)) if error == failure)
        );
    }
    Ok(())
}

#[test]
fn browser_csv_scope_and_firefox_metadata_are_conservative() {
    for url in [
        "http://fixture.invalid:0/",
        "https://user@fixture.invalid/",
        "https://fixture.invalid:4430/%xz",
        "https://fixture.invalid\\another.invalid",
        "file:///fictional",
        "HTTPS://fixture.invalid:65536",
        "https://fixture.invalid/%",
        "https://fixture.invalid?x=%2",
        "https://fixture.invalid?x=é",
    ] {
        assert!(address(url, false, true).is_none());
    }
    assert_eq!(
        web_origin("https://fixture.invalid"),
        Some(("https", "fixture.invalid", 443))
    );
    assert_eq!(
        web_origin("http://fixture.invalid:65535?q=%2F#x"),
        Some(("http", "fixture.invalid", 65535))
    );
    let facet = "android://AbC-12_9@invalid.example.fixture/";
    assert_eq!(address(facet, false, true), Some(Address::AndroidMetadata));
    assert!(address(facet, false, false).is_none());
    assert!(address("android://AbC@invalid.example/extra", false, true).is_none());
    assert_eq!(
        address("HTTPS://fixture.invalid:443/path", true, false),
        Some(Address::FirefoxMetadata)
    );
    assert_eq!(millis(""), Ok(None));
    assert_eq!(millis("000"), Ok(None));
    assert_eq!(millis("0001"), Ok(Some(1)));
    assert_eq!(millis("9223372036854775807"), Ok(Some(i64::MAX)));
    assert!(millis("9223372036854775808").is_err());
    assert!(millis("-5").is_err());
    assert!(millis("1.5").is_err());
    assert!(millis(" 5").is_err());
    let metadata = [
        (FIREFOX_GUID, "not-a-guid", Issue::SourceId),
        (FIREFOX_USED, "9223372036854775808", Issue::SourceTime),
        (FIREFOX_FORM, "javascript:fictional", Issue::UnsafeScope),
    ];
    for (key, text, issue) in metadata {
        let columns = [
            custom(FIREFOX_REALM),
            custom(FIREFOX_FORM),
            custom(FIREFOX_GUID),
            custom(FIREFOX_USED),
        ];
        let cells = columns
            .iter()
            .map(|column| {
                Text::new(if *column == custom(key) {
                    text.to_owned()
                } else {
                    String::new()
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(
            row_issue(&cells, &columns, Some(Address::FirefoxMetadata)).0,
            Some(issue)
        );
    }
}

const CHROME: &[u8] = include_bytes!("../../../fixtures/browser-csv-import/chrome.csv");
const FIREFOX: &[u8] = include_bytes!("../../../fixtures/browser-csv-import/firefox.csv");
const APPLE: &[u8] = include_bytes!("../../../fixtures/browser-csv-import/apple.csv");
const PASSWORD: &str = "Private fictional browser staging fixture";
const ADD: RowDecision = RowDecision::Add {
    literal: false,
    separate: false,
};
const CONFIRMED: RowDecision = RowDecision::Add {
    literal: true,
    separate: true,
};

struct Cleanup(std::path::PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> (CreatedVault, Cleanup, GroupId) {
    let mut editor = CreatedVault::new(PASSWORD).unwrap();
    let cleanup = Cleanup(editor.workspace.path().to_owned());
    let group = with_session_result(editor.session(), |vault| {
        let mut root = vault.db.root_mut();
        let mut group = root.add_group();
        group.name = "Fictional exact destination".into();
        let mut entry = group.add_entry();
        entry.set_unprotected(fields::TITLE, "Committed fixture account");
        entry.set_unprotected(fields::URL, "https://chrome.example.invalid/committed");
        entry.set_unprotected(fields::USERNAME, "0007");
        entry.set_protected(fields::PASSWORD, "unchanged fictional value");
        Some(group.id())
    })
    .unwrap();
    editor.save().unwrap();
    (editor, cleanup, group)
}

fn assert_exact(entry: &keepass::db::Entry, fields: &[(&str, &str, bool)]) {
    for &(key, expected, protected) in fields {
        let value = &entry.fields[key];
        assert!(
            value.as_str() == expected && value.is_protected() == protected,
            "{key}"
        );
    }
}

fn independent(source: &str, stage: &Stage, opening: &crate::Vault, original: &[u8]) {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let Some(python) = std::env::var_os("COMMONSAFE_BROWSER_FIXTURE_PYTHON") else {
        return;
    };
    let program = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/browser-csv-import/check_staging.py");
    assert!(opening.write_key().is_none());
    let mut child = Command::new(python)
        .arg(program)
        .arg(source)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for bytes in [original, &stage.bytes] {
        input
            .write_all(&(bytes.len() as u32).to_le_bytes())
            .unwrap();
        input.write_all(bytes).unwrap();
    }
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[test]
fn browser_csv_all_presets_stage_exact_selected_rows_as_separate_encrypted_candidates() {
    let (editor, _cleanup, group) = fixture();
    let saved = editor.verified_latest().unwrap();
    let original = crate::Vault::open(&saved.bytes, PASSWORD).unwrap();
    let old = original.db.iter_all_entries().next().unwrap();

    for (source, input, decisions) in [
        (
            "chrome",
            CHROME,
            &[CONFIRMED, ADD, RowDecision::Skip, RowDecision::Skip][..],
        ),
        ("firefox", FIREFOX, &[ADD, ADD, RowDecision::Skip][..]),
        ("apple", APPLE, &[ADD, RowDecision::Skip, ADD][..]),
    ] {
        let bound = BrowserCsv::parse(input, None)
            .unwrap()
            .bind(&editor, group)
            .unwrap();
        let preview = bound.preview(&editor).unwrap();
        let redacted = format!("{preview:?}");
        assert!(![
            "0007",
            "fictional realm",
            "第一行",
            "JBSWY3DPEHPK3PXP",
            "fixture.invalid"
        ]
        .iter()
        .any(|text| redacted.contains(text)));
        match source {
            "chrome" => {
                assert_eq!(preview[0].address, Some(Address::Web));
                assert!(
                    preview[0].review.cells[3].formula_like && preview[0].review.cells[3].protected
                );
                assert!(!preview[0].review.cells[1].protected && preview[0].competing_account);
                assert_eq!(preview[1].address, Some(Address::AndroidMetadata));
                assert_eq!(preview[3].issue, Some(Issue::UnsafeAddress));
            }
            "firefox" => {
                assert_eq!(preview[0].address, Some(Address::FirefoxMetadata));
                assert_eq!(preview[0].unknown_source_times, 2);
                assert_eq!(preview[2].issue, Some(Issue::UnsafeScope));
            }
            "apple" => {
                assert!(preview[0].review.cells[5].protected);
                assert_eq!(preview[1].issue, Some(Issue::UnsupportedOtp));
            }
            _ => unreachable!(),
        }
        let staged = bound.stage(&editor, decisions, || false).unwrap();
        assert_eq!((staged.added, staged.skipped), (2, decisions.len() - 2));
        assert_eq!(staged.candidate.vault, editor.workspace.id());
        let reopened = crate::Vault::open(&staged.candidate.bytes, PASSWORD).unwrap();
        assert!(
            crate::Vault::open(&staged.candidate.bytes, "Incorrect fictional password").is_err()
        );
        assert!(reopened.write_key().is_none());
        assert!(reopened.db.entry(old.id()).as_deref() == Some(&*old));
        let group = reopened.db.group(group).unwrap();
        let entries: Vec<_> = group
            .entries()
            .filter(|entry| entry.id() != old.id())
            .collect();
        assert_eq!(entries.len(), 2);
        match source {
            "chrome" => {
                assert_exact(
                    &entries[0],
                    &[
                        (fields::TITLE, "Fictional Café", false),
                        (fields::URL, "https://chrome.example.invalid/login", false),
                        (fields::USERNAME, "0007", false),
                        (fields::PASSWORD, " =0007 ", true),
                        (fields::NOTES, "First, line\r\n第二行 \"quoted\"", true),
                    ],
                );
                assert_exact(
                    &entries[1],
                    &[
                        (fields::USERNAME, " app fixture ", false),
                        (fields::PASSWORD, "0091", true),
                        (
                            ANDROID_FACET,
                            "android://AbCdEf_12-34==@invalid.example.fixture/",
                            true,
                        ),
                    ],
                );
                assert!(entries[1].get_url().is_none());
            }
            "firefox" => {
                assert_exact(
                    &entries[0],
                    &[
                        (fields::PASSWORD, "0015", true),
                        (FIREFOX_ADDRESS, "https://realm.example.invalid/", true),
                        (FIREFOX_GUID, "{0f1f1234-0000-4000-8000-000000000001}", true),
                        (FIREFOX_REALM, "Fictional private realm", true),
                        (FIREFOX_FORM, "", true),
                        (FIREFOX_CREATED, "1700000000123", true),
                        (FIREFOX_USED, "0", true),
                        (FIREFOX_CHANGED, "", true),
                    ],
                );
                assert_exact(
                    &entries[1],
                    &[
                        (FIREFOX_FORM, "https://submit.example.invalid", true),
                        (FIREFOX_CREATED, "0000", true),
                        (FIREFOX_USED, "1700000000456", true),
                    ],
                );
                assert!(entries.iter().all(|entry| entry.get_url().is_none()));
                assert!(entries.iter().all(|entry| entry.id().uuid().to_string()
                    != entry.get(FIREFOX_GUID).unwrap().trim_matches(['{', '}'])));
            }
            "apple" => {
                let uri = "otpauth://totp/Fictional?secret=JBSWY3DPEHPK3PXP";
                assert_exact(
                    &entries[0],
                    &[
                        (fields::USERNAME, "0003", false),
                        (fields::PASSWORD, "  leading  ", true),
                        (fields::NOTES, "Ligne 1\r\n行 2", true),
                        (fields::OTP, uri, true),
                    ],
                );
                assert!(crate::totp::generate(&entries[0], 60).is_ok());
                assert!(entries[1].get_raw_otp_value().is_none());
            }
            _ => unreachable!(),
        }
        independent(source, &staged.candidate, &reopened, &saved.bytes);
        let last = editor.latest.as_ref().unwrap();
        let original_path = editor.workspace.path().join(last.name.to_str().unwrap());
        assert!(std::fs::read(original_path).unwrap() == saved.bytes);
        assert!(editor.verified_latest().unwrap() == saved);
    }
}

#[test]
fn browser_csv_refuses_unsafe_unreviewed_cancelled_or_changed_routing() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (mut editor, _cleanup, group) = fixture();
    let (other, _other_cleanup, _) = fixture();
    let csv = || BrowserCsv::parse(CHROME, None).unwrap();
    let bound = csv().bind(&editor, group).unwrap();
    let single = b"name,url,username,password\nFictional,https://chrome.example.invalid:443/other,0007,0444\n";
    let matching = BrowserCsv::parse(single, None)
        .unwrap()
        .bind(&editor, group)
        .unwrap();
    assert!(matching.preview(&editor).unwrap()[0].competing_account);
    assert!(matches!(
        matching.stage(&editor, &[ADD], || false),
        Err(StagingError::Review)
    ));

    let original = editor.verified_latest().unwrap();
    let other_snapshot = other.verified_latest().unwrap();
    assert!(csv()
        .bind(&editor, GroupId::from_uuid(Uuid::new_v4()))
        .is_err());
    let accepted = [CONFIRMED, ADD, RowDecision::Skip, RowDecision::Skip];
    for choices in [
        [ADD, ADD, RowDecision::Skip, RowDecision::Skip],
        [
            RowDecision::Add {
                separate: true,
                literal: false,
            },
            ADD,
            RowDecision::Skip,
            RowDecision::Skip,
        ],
        [
            RowDecision::Add {
                separate: false,
                literal: true,
            },
            ADD,
            RowDecision::Skip,
            RowDecision::Skip,
        ],
        [CONFIRMED, ADD, RowDecision::Skip, CONFIRMED],
    ] {
        assert!(matches!(
            bound.stage(&editor, &choices, || false),
            Err(StagingError::Review)
        ));
    }
    let apple = BrowserCsv::parse(APPLE, None)
        .unwrap()
        .bind(&editor, group)
        .unwrap();
    assert!(matches!(
        apple.stage(&editor, &[ADD, CONFIRMED, ADD], || false),
        Err(StagingError::Review)
    ));
    assert!(matches!(
        bound.stage(&other, &accepted, || false),
        Err(StagingError::Destination)
    ));
    assert!(matches!(
        bound.stage(&editor, &accepted, || true),
        Err(StagingError::Destination)
    ));
    let checks = AtomicUsize::new(0);
    assert!(matches!(
        bound.stage(&editor, &accepted, || checks
            .fetch_add(1, Ordering::Relaxed)
            >= 2),
        Err(StagingError::Destination)
    ));
    assert!(checks.load(Ordering::Relaxed) >= 3);
    assert!(editor.verified_latest().unwrap() == original);
    assert!(other.verified_latest().unwrap() == other_snapshot);
    assert_eq!(editor.add("Fictional uncommitted change"), 0);
    assert!(matches!(
        bound.stage(&editor, &accepted, || false),
        Err(StagingError::Destination)
    ));
    editor.lock();
    assert!(bound.preview(&editor).is_err());
    assert_ne!(editor.reopen_read_only(PASSWORD), 0);
    assert!(csv().bind(&editor, group).is_err());
    editor.lock();
    assert_ne!(editor.resume_editing(PASSWORD), 0);
    assert!(bound.preview(&editor).is_err());
    assert!(editor.verified_latest().unwrap() == original);
}
