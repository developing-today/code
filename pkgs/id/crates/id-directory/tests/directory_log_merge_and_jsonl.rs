#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::directory::{Directory, DirectoryEntry};
use id_directory::directory_log::{Log, LogRecord, SkipReason, apply, load, merge, to_jsonl};

#[test]
fn log_sign_merge_jsonl_and_skip_corrupt_lines() {
    let key = SigningKey::from_bytes(&[95u8; 32]);
    let pk = hex_encode(&key.verifying_key().to_bytes());

    let mut log_a = Log::default();
    let rec1 = log_a
        .append(
            &key,
            DirectoryEntry::AccountCreated {
                id: pk.clone(),
                name: "Alice".to_owned(),
            },
        )
        .unwrap();
    rec1.verify().unwrap();

    let mut log_b = Log::default();
    let rec2 = LogRecord::sign(
        &key,
        2,
        DirectoryEntry::AccountVerified { id: pk.clone() },
    )
    .unwrap();
    assert!(log_b.insert(rec2).unwrap());

    let merged = merge(&log_a, &log_b);
    assert_eq!(merged.records().count(), 2);

    let jsonl = to_jsonl(&merged).unwrap();
    let with_noise = format!("{jsonl}{{not-json}}\n");
    let loaded = load(&with_noise);
    assert_eq!(loaded.log.records().count(), 2);
    assert_eq!(loaded.skipped.len(), 1);
    assert!(matches!(loaded.skipped[0].reason, SkipReason::Malformed(_)));

    let mut dir = Directory::new();
    let applied = apply(&mut dir, &loaded.log);
    assert_eq!(applied.applied, 2);
    assert!(applied.refused.is_empty());
    assert!(dir.is_verified(&pk));
}
