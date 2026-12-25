#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_groups::groups::log` (Refs #10192).

use id_groups::groups::log::{FILE_NAME, GroupLog, hash_from_hex, key_from_hex};

#[test]
fn hex_helpers_accept_valid_64_hex_and_reject_invalid() {
    let valid = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let key = key_from_hex(valid).expect("valid key hex");
    assert_eq!(key.len(), 32);
    let hash = hash_from_hex(&format!("  {valid}  ")).expect("trimmed hash hex");
    assert_eq!(hash.as_bytes(), &key);

    assert!(key_from_hex("not-hex").is_err());
    assert!(hash_from_hex("abcd").is_err());
}

#[test]
fn group_log_open_nonexistent_starts_empty_with_clean_projection() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join(FILE_NAME);
    let log = GroupLog::open(&path).expect("open nonexistent log");
    assert!(log.events().is_empty());
    let proj = log.projection().expect("empty projection folds");
    assert_eq!(proj.groups().count(), 0);
}

#[test]
fn group_log_file_name_constant_is_jsonl() {
    assert_eq!(FILE_NAME, "groups.jsonl");
}
