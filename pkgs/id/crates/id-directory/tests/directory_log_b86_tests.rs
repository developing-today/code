#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::directory::DirectoryEntry;
use id_directory::directory_log::{Log, LogRecord, load, merge, to_jsonl};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn signed_log_record_verifies_and_rejects_tampering() {
    let k = key(1);
    let rec = LogRecord::sign(
        &k,
        1,
        DirectoryEntry::AccountKeyed {
            id: "acct-1".to_owned(),
            name: "Alice".to_owned(),
        },
    )
    .expect("sign record");
    assert!(rec.verify().is_ok());

    let mut tampered = rec.clone();
    tampered.lamport = 2;
    assert!(tampered.verify().is_err());
}

#[test]
fn log_insert_deduplicates_and_merge_is_commutative() {
    let k1 = key(2);
    let k2 = key(3);
    let r1 = LogRecord::sign(
        &k1,
        1,
        DirectoryEntry::AccountKeyed {
            id: "a1".to_owned(),
            name: "One".to_owned(),
        },
    )
    .unwrap();
    let r2 = LogRecord::sign(
        &k2,
        2,
        DirectoryEntry::AccountVerified {
            id: "a1".to_owned(),
        },
    )
    .unwrap();

    let mut log_a = Log::default();
    assert!(log_a.insert(r1.clone()).unwrap());
    assert!(!log_a.insert(r1).unwrap());

    let mut log_b = Log::default();
    assert!(log_b.insert(r2).unwrap());

    let ab = merge(&log_a, &log_b);
    let ba = merge(&log_b, &log_a);
    let ab_keys: Vec<_> = ab.records().map(LogRecord::key).collect();
    let ba_keys: Vec<_> = ba.records().map(LogRecord::key).collect();
    assert_eq!(ab_keys, ba_keys);
    assert_eq!(ab_keys.len(), 2);
}

#[test]
fn to_jsonl_and_load_round_trip_records() {
    let k = key(4);
    let rec = LogRecord::sign(
        &k,
        5,
        DirectoryEntry::AccountVerified {
            id: "acct-5".to_owned(),
        },
    )
    .unwrap();
    let mut log = Log::default();
    log.insert(rec).unwrap();

    let jsonl = to_jsonl(&log).expect("serialize jsonl");
    let loaded = load(&jsonl).expect("load jsonl");
    assert_eq!(loaded.log.records().count(), 1);
    assert!(loaded.skipped.is_empty());
}
