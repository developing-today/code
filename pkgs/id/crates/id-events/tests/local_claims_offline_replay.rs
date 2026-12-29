#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Defensive offline-replay verification tests for `id_events::local_claims` (Refs #1793).

use std::io::ErrorKind;

use id_core::waiting::AuthorKey;
use id_events::local_claims::{FILE_NAME, LocalClaims, scope_prefix_error, split_scope_prefix};
use id_store::tag_claims::{LocalClaim, MAX_NAME_BYTES, MAX_VALUE_BYTES, TagError, TagScope};
use p2panda_core::Hash;

fn author(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn subject(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

#[test]
fn idempotent_set_and_deterministic_jsonl_replay_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = LocalClaims::open(dir.path()).unwrap();
    assert_eq!(store.path(), dir.path().join(FILE_NAME));

    let a1 = author(0x11);
    let s1 = subject(0xaa);
    let s2 = subject(0xbb);

    let id1 = store.set(&a1, s1, "pinned", Some("top")).unwrap();
    let id1_dup = store.set(&a1, s1, "pinned", Some("top")).unwrap();
    assert_eq!(id1, id1_dup);

    let id2 = store.set(&a1, s2, "pinned", None).unwrap();
    assert_ne!(id1, id2);
    assert_eq!(store.claims().len(), 2);

    // Persisted JSONL has exactly 2 non-empty lines and reopens identically in deterministic ID order.
    let raw = std::fs::read_to_string(store.path()).unwrap();
    assert_eq!(raw.lines().filter(|l| !l.trim().is_empty()).count(), 2);

    let reopened = LocalClaims::open(dir.path()).unwrap();
    assert_eq!(reopened.claims(), store.claims());
    assert_eq!(reopened.on_subject(&s1).len(), 1);
    assert_eq!(reopened.matching("pinned", None).len(), 2);
    assert_eq!(reopened.matching("pinned", Some("top")).len(), 1);
    assert_eq!(reopened.matching("pinned", Some("other")).len(), 0);
}

#[test]
fn tampered_jsonl_content_derived_id_mismatch_is_rejected_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = LocalClaims::open(dir.path()).unwrap();
    store
        .set(&author(0x22), subject(0x33), "label", Some("orig"))
        .unwrap();

    // Tamper with the persisted value while leaving the content-derived ID intact.
    let path = dir.path().join(FILE_NAME);
    let original = std::fs::read_to_string(&path).unwrap();
    let tampered = original.replace("\"orig\"", "\"forged\"");
    assert_ne!(original, tampered);
    std::fs::write(&path, tampered).unwrap();

    let err = LocalClaims::open(dir.path()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
}

#[test]
fn tampered_jsonl_unknown_fields_control_chars_and_nfd_fail_closed() {
    let a = author(0x44);
    let s = subject(0x55);

    // 1. Unknown field injected into an otherwise valid claim line.
    let dir_unknown = tempfile::tempdir().unwrap();
    let mut store = LocalClaims::open(dir_unknown.path()).unwrap();
    store.set(&a, s, "tag", Some("ok")).unwrap();
    let path = dir_unknown.path().join(FILE_NAME);
    let mut val: serde_json::Value =
        serde_json::from_str(std::fs::read_to_string(&path).unwrap().trim()).unwrap();
    val.as_object_mut().unwrap().insert(
        "scope".to_owned(),
        serde_json::Value::String("shared".to_owned()),
    );
    std::fs::write(&path, format!("{val}\n")).unwrap();
    assert_eq!(
        LocalClaims::open(dir_unknown.path()).unwrap_err().kind(),
        ErrorKind::InvalidData
    );

    // 2. Control character inside name or value (even with matching derived ID) must fail closed.
    let dir_ctrl = tempfile::tempdir().unwrap();
    let bad_name = "bad\x07name";
    let bad_id = LocalClaim::id_for(&a, &s, bad_name, None);
    let ctrl_line = serde_json::json!({
        "id": bad_id.to_hex(),
        "author": hex_bytes_32(&a),
        "subject": s.to_hex(),
        "name": bad_name,
    });
    std::fs::write(dir_ctrl.path().join(FILE_NAME), format!("{ctrl_line}\n")).unwrap();
    assert_eq!(
        LocalClaims::open(dir_ctrl.path()).unwrap_err().kind(),
        ErrorKind::InvalidData
    );

    // 3. Non-NFC decomposed string (NFD "e\u{0301}") must fail closed on open.
    let dir_nfd = tempfile::tempdir().unwrap();
    let nfd_name = "cafe\u{0301}";
    let nfd_id = LocalClaim::id_for(&a, &s, nfd_name, None);
    let nfd_line = serde_json::json!({
        "id": nfd_id.to_hex(),
        "author": hex_bytes_32(&a),
        "subject": s.to_hex(),
        "name": nfd_name,
    });
    std::fs::write(dir_nfd.path().join(FILE_NAME), format!("{nfd_line}\n")).unwrap();
    assert_eq!(
        LocalClaims::open(dir_nfd.path()).unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}

#[test]
fn tampered_jsonl_hex_rejects_leading_plus_odd_length_wrong_len_and_multibyte_utf8() {
    let a = author(0x01);
    let s = subject(0x02);
    let id = LocalClaim::id_for(&a, &s, "tag", None);

    let bad_authors = [
        // Leading '+' inside a 2-char hex pair (tests #7750/#2517 gate).
        format!("+a{}", "00".repeat(31)),
        // Odd number of hex digits.
        "abc".to_owned(),
        // Too short (31 bytes instead of 32).
        "01".repeat(31),
        // Multi-byte UTF-8 character in hex field (must return error, never panic).
        format!("éé{}", "00".repeat(30)),
    ];

    for bad_author in bad_authors {
        let dir = tempfile::tempdir().unwrap();
        let line = serde_json::json!({
            "id": id.to_hex(),
            "author": bad_author,
            "subject": s.to_hex(),
            "name": "tag",
        });
        std::fs::write(dir.path().join(FILE_NAME), format!("{line}\n")).unwrap();
        assert_eq!(
            LocalClaims::open(dir.path()).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }
}

#[test]
fn clear_enforces_author_isolation_and_set_rejects_limit_and_nfc_violations() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = LocalClaims::open(dir.path()).unwrap();

    let alice = author(0x0a);
    let bob = author(0x0b);
    let subj = subject(0x99);

    store.set(&alice, subj, "status", Some("draft")).unwrap();
    store.set(&alice, subj, "status", Some("review")).unwrap();
    store.set(&alice, subj, "other", None).unwrap();

    // Bob cannot clear Alice's local claims.
    assert_eq!(store.clear(&bob, subj, "status").unwrap(), 0);
    assert_eq!(store.claims().len(), 3);

    // Alice clearing "status" removes both values on that subject, leaving "other" intact.
    assert_eq!(store.clear(&alice, subj, "status").unwrap(), 2);
    assert_eq!(store.claims().len(), 1);
    assert_eq!(store.claims()[0].name, "other");

    // Validation gates on `set`: empty name, over-length name/value, and non-NFC text.
    assert_eq!(
        store.set(&alice, subj, "", None).unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    let long_name = "a".repeat(MAX_NAME_BYTES + 1);
    assert_eq!(
        store
            .set(&alice, subj, &long_name, None)
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    let long_value = "v".repeat(MAX_VALUE_BYTES + 1);
    assert_eq!(
        store
            .set(&alice, subj, "ok", Some(&long_value))
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        store
            .set(&alice, subj, "cafe\u{0301}", None)
            .unwrap_err()
            .kind(),
        ErrorKind::InvalidInput
    );
}

#[test]
fn scope_prefix_helpers_preserve_local_vs_shared_boundary() {
    assert_eq!(split_scope_prefix("local:pin"), (TagScope::Local, "pin"));
    assert_eq!(
        split_scope_prefix("local:local:nested"),
        (TagScope::Local, "local:nested")
    );
    assert_eq!(split_scope_prefix("pin"), (TagScope::Shared, "pin"));
    assert_eq!(
        split_scope_prefix("LOCAL:pin"),
        (TagScope::Shared, "LOCAL:pin")
    );
    assert_eq!(split_scope_prefix("local:"), (TagScope::Shared, "local:"));

    assert!(matches!(
        scope_prefix_error("local:"),
        Some(TagError::Field(_))
    ));
    assert_eq!(scope_prefix_error("local:pin"), None);
    assert_eq!(scope_prefix_error("pin"), None);
}

fn hex_bytes_32(bytes: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}
