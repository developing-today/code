#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_directory::directory::DirectoryEntry;
use id_directory::directory_log::{Log, LogRecord, merge};

#[test]
fn log_record_sign_and_verify_detects_tampering() {
    let key = SigningKey::from_bytes(&[21u8; 32]);
    let entry = DirectoryEntry::AccountVerified {
        id: "acct-alpha".to_owned(),
    };
    let mut record = LogRecord::sign(&key, 1, entry).expect("sign log record");
    assert!(record.verify().is_ok());

    record.lamport = 2;
    assert!(record.verify().is_err());
}

#[test]
fn log_insert_is_idempotent_and_append_advances_lamport() {
    let key = SigningKey::from_bytes(&[22u8; 32]);
    let mut log = Log::default();
    let r1 = log
        .append(
            &key,
            DirectoryEntry::AccountVerified {
                id: "acct-1".to_owned(),
            },
        )
        .expect("append first record");
    let r2 = log
        .append(
            &key,
            DirectoryEntry::AccountVerified {
                id: "acct-2".to_owned(),
            },
        )
        .expect("append second record");
    assert!(r2.lamport > r1.lamport);
    assert!(!log.insert(r1).expect("duplicate insert ok"));
    assert_eq!(log.records().count(), 2);
}

#[test]
fn log_merge_is_commutative_and_idempotent() {
    let key_a = SigningKey::from_bytes(&[23u8; 32]);
    let key_b = SigningKey::from_bytes(&[24u8; 32]);
    let mut log_a = Log::default();
    let mut log_b = Log::default();

    log_a
        .append(
            &key_a,
            DirectoryEntry::AccountVerified {
                id: "acct-a".to_owned(),
            },
        )
        .expect("append a");
    log_b
        .append(
            &key_b,
            DirectoryEntry::AccountVerified {
                id: "acct-b".to_owned(),
            },
        )
        .expect("append b");

    let ab = merge(&log_a, &log_b);
    let ba = merge(&log_b, &log_a);
    assert_eq!(ab, ba);
    assert_eq!(merge(&ab, &ab), ab);
    assert_eq!(ab.records().count(), 2);
}
