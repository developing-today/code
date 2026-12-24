#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::directory::DirectoryEntry;
use id_directory::directory_log::{Log, LogRecord, SkipReason, load, merge, to_jsonl};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn account_entry(signing: &SigningKey, name: &str) -> DirectoryEntry {
    DirectoryEntry::AccountKeyed {
        id: hex_encode(&signing.verifying_key().to_bytes()),
        name: name.to_owned(),
    }
}

#[test]
fn log_record_sign_verify_and_tamper_rejection() {
    let k = key(11);
    let mut rec = LogRecord::sign(&k, 1, account_entry(&k, "alice")).expect("sign");
    assert!(rec.verify().is_ok());

    rec.lamport = 2;
    assert!(rec.verify().is_err());
}

#[test]
fn log_merge_is_commutative_and_idempotent() {
    let k1 = key(12);
    let k2 = key(13);
    let mut left = Log::default();
    let mut right = Log::default();
    left.append(&k1, account_entry(&k1, "alice"))
        .expect("append left");
    right
        .append(&k2, account_entry(&k2, "bob"))
        .expect("append right");

    let ab = merge(&left, &right);
    let ba = merge(&right, &left);
    assert_eq!(ab, ba);
    assert_eq!(ab.records().count(), 2);
    assert_eq!(merge(&ab, &ab), ab);
}

#[test]
fn jsonl_round_trip_and_truncated_final_line_recovery() {
    let k = key(14);
    let mut log = Log::default();
    log.append(&k, account_entry(&k, "carol")).expect("append");
    let jsonl = to_jsonl(&log).expect("serialize");

    let reloaded = load(&jsonl);
    assert!(reloaded.skipped.is_empty());
    assert_eq!(reloaded.log, log);

    let with_partial = format!("{jsonl}{{\"incomplete\":");
    let partial = load(&with_partial);
    assert_eq!(partial.log, log);
    assert_eq!(partial.skipped.len(), 1);
    assert_eq!(partial.skipped[0].reason, SkipReason::Truncated);
}
