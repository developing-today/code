//! ABI boundary note: pure Rust unit tests for `id_directory::directory_log`
//! merge commutativity, JSONL round-tripping, and signature verification.
//! Exports no FFI symbols or Roc host shims; host ABI contracts live in
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::directory::{Directory, DirectoryEntry};
use id_directory::directory_log::{Log, LogRecord, SkipReason, apply, load, merge, to_jsonl};

fn hex_key(key: &SigningKey) -> String {
    key.verifying_key()
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn merge_is_commutative_and_jsonl_round_trips() {
    let k1 = SigningKey::from_bytes(&[90; 32]);
    let k2 = SigningKey::from_bytes(&[91; 32]);

    let mut a = Log::default();
    a.append(
        &k1,
        DirectoryEntry::AccountKeyed {
            id: hex_key(&k1),
            name: "Alice".to_owned(),
        },
    )
    .unwrap();

    let mut b = Log::default();
    b.append(
        &k2,
        DirectoryEntry::AccountKeyed {
            id: hex_key(&k2),
            name: "Bob".to_owned(),
        },
    )
    .unwrap();

    let ab = merge(&a, &b);
    let ba = merge(&b, &a);
    assert_eq!(ab, ba);
    assert_eq!(ab.records().count(), 2);

    let jsonl = to_jsonl(&ab).unwrap();
    let loaded = load(&jsonl);
    assert!(loaded.skipped.is_empty());
    assert_eq!(loaded.log, ab);
}

#[test]
fn load_skips_truncated_trailing_line_without_losing_valid_records() {
    let k = SigningKey::from_bytes(&[92; 32]);
    let mut log = Log::default();
    log.append(
        &k,
        DirectoryEntry::AccountKeyed {
            id: hex_key(&k),
            name: "Carol".to_owned(),
        },
    )
    .unwrap();
    let mut jsonl = to_jsonl(&log).unwrap();
    jsonl.push_str("{\"truncated\":");

    let loaded = load(&jsonl);
    assert_eq!(loaded.log.records().count(), 1);
    assert_eq!(loaded.skipped.len(), 1);
    assert_eq!(loaded.skipped[0].reason, SkipReason::Truncated);
}

#[test]
fn apply_populates_directory_and_forged_record_fails_verify() {
    let k = SigningKey::from_bytes(&[93; 32]);
    let rec = LogRecord::sign(
        &k,
        1,
        DirectoryEntry::AccountKeyed {
            id: hex_key(&k),
            name: "Dave".to_owned(),
        },
    )
    .unwrap();
    let mut bad = rec.clone();
    bad.signature = "0".repeat(128);
    assert!(bad.verify().is_err());

    let mut log = Log::default();
    assert!(log.insert(rec).unwrap());
    let mut dir = Directory::default();
    let applied = apply(&mut dir, &log);
    assert_eq!(applied.applied, 1);
    assert!(applied.refused.is_empty());
}
