#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write;

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog, hash_from_hex, key_from_hex};

#[test]
fn file_name_constant_is_groups_jsonl() {
    assert_eq!(FILE_NAME, "groups.jsonl");
}

#[test]
fn open_nonexistent_path_returns_empty_log() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);
    let log = GroupLog::open(&path).expect("open empty");
    assert!(log.events().is_empty());
}

#[test]
fn open_truncates_torn_final_line_and_preserves_valid_events() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);
    let mut log = GroupLog::open(&path).expect("open");
    let alice = [1u8; 32];
    let created = log
        .create(
            alice,
            NewGroup::Normal {
                max: None,
                admins_on_create: false,
            },
        )
        .expect("create");
    let valid_len = std::fs::metadata(&path).expect("meta").len();

    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("append");
    file.write_all(br#"{"partial": true"#).expect("write torn");
    file.sync_all().expect("sync");

    let reopened = GroupLog::open(&path).expect("reopen after torn tail");
    assert_eq!(reopened.events().len(), 1);
    assert_eq!(reopened.events()[0].id, created.event);
    assert_eq!(
        std::fs::metadata(&path).expect("meta after").len(),
        valid_len
    );
}

#[test]
fn open_rejects_newline_terminated_corrupt_line() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);
    std::fs::write(
        &path,
        b"{not valid json}
",
    )
    .expect("write corrupt");
    assert!(GroupLog::open(&path).is_err());
}

#[test]
fn hex_parsers_accept_valid_64_hex_and_reject_invalid() {
    let hex = "ab".repeat(32);
    let key = key_from_hex(&format!(
        "  {hex}
"
    ))
    .expect("key_from_hex");
    assert_eq!(key, [0xabu8; 32]);
    let hash = hash_from_hex(&hex).expect("hash_from_hex");
    assert_eq!(hash.as_bytes(), &[0xabu8; 32]);

    assert!(key_from_hex("abcd").is_err());
    assert!(hash_from_hex("zzzz").is_err());
}
