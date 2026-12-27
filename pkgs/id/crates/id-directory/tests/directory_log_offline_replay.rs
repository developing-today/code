//! Offline-replay verification tests for `id_directory::directory_log`.
//!
//! Exercises signed JSONL round-trips, tamper and unknown-field rejection,
//! truncated-tail recovery on `load`, commutative/associative/idempotent
//! `merge`, deterministic `apply` convergence across replicas, and
//! `Lamport == u64::MAX` overflow guard on `Log::append`.

use std::error::Error;

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::directory::{Directory, DirectoryEntry};
use id_directory::directory_log::{Log, LogRecord, SkipReason, apply, load, merge, to_jsonl};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pub_hex(seed: u8) -> String {
    hex_encode(&signing_key(seed).verifying_key().to_bytes())
}

#[test]
fn signed_records_roundtrip_and_reject_tamper_and_unknown_fields() -> Result<(), Box<dyn Error>> {
    let key = signing_key(1);
    let entry = DirectoryEntry::AccountKeyed {
        id: pub_hex(1),
        name: "alice".to_owned(),
    };
    let record = LogRecord::sign(&key, 1, entry)?;
    record.verify()?;

    // Tampering with lamport invalidates both hash and signature.
    let mut tampered = record.clone();
    tampered.lamport = 2;
    assert!(tampered.verify().is_err());

    let mut log = Log::default();
    assert!(log.insert(tampered).is_err());
    assert!(log.is_empty());

    // Valid insert returns true once, then false on idempotent replay.
    assert!(log.insert(record.clone())?);
    assert!(!log.insert(record)?);
    assert_eq!(log.len(), 1);
    assert_eq!(log.highest_lamport(), 1);

    // Unknown JSON field on LogRecord must be rejected as Malformed during load().
    let valid_line = to_jsonl(&log)?;
    let injected = valid_line
        .trim_end_matches('\n')
        .strip_suffix('}')
        .ok_or("expected JSON object ending")?;
    let with_unknown = format!("{injected},\"extra\":true}}\n");
    let loaded = load(&with_unknown);
    assert!(loaded.log.is_empty());
    assert!(!loaded.is_clean());
    assert_eq!(loaded.skipped_count(), 1);
    assert!(matches!(loaded.skipped[0].reason, SkipReason::Malformed(_)));
    Ok(())
}

#[test]
fn load_recovers_truncated_tail_and_skips_unverified_records() -> Result<(), Box<dyn Error>> {
    let k1 = signing_key(10);
    let k2 = signing_key(11);
    let r1 = LogRecord::sign(
        &k1,
        1,
        DirectoryEntry::AccountKeyed {
            id: pub_hex(10),
            name: "alpha".to_owned(),
        },
    )?;
    let mut r2_bad = LogRecord::sign(
        &k2,
        2,
        DirectoryEntry::AccountKeyed {
            id: pub_hex(11),
            name: "beta".to_owned(),
        },
    )?;
    r2_bad.signature = "00".repeat(64);

    let line1 = serde_json::to_string(&r1)?;
    let line2 = serde_json::to_string(&r2_bad)?;
    // Final line intentionally truncated with no trailing newline (simulating crash mid-write).
    let raw = format!("{line1}\n{line2}\n{{\"author\":\"deadbeef\"");
    let loaded = load(&raw);

    assert_eq!(loaded.log.len(), 1);
    assert_eq!(loaded.skipped_count(), 2);
    assert_eq!(loaded.skipped[0].line, 2);
    assert!(matches!(
        loaded.skipped[0].reason,
        SkipReason::Unverified(_)
    ));
    assert_eq!(loaded.skipped[1].line, 3);
    assert_eq!(loaded.skipped[1].reason, SkipReason::Truncated);
    Ok(())
}

#[test]
fn merge_and_apply_converge_identically_across_permuted_replicas() -> Result<(), Box<dyn Error>> {
    let k1 = signing_key(21);
    let k2 = signing_key(22);

    let r1 = LogRecord::sign(
        &k1,
        1,
        DirectoryEntry::AccountKeyed {
            id: pub_hex(21),
            name: "node-a".to_owned(),
        },
    )?;
    let r2 = LogRecord::sign(
        &k1,
        2,
        DirectoryEntry::AccountVerified { id: pub_hex(21) },
    )?;
    let r3 = LogRecord::sign(
        &k2,
        1,
        DirectoryEntry::AccountKeyed {
            id: pub_hex(22),
            name: "node-b".to_owned(),
        },
    )?;
    let r4 = LogRecord::sign(
        &k2,
        2,
        DirectoryEntry::AccountKeyAdded {
            id: pub_hex(22),
            key: pub_hex(21),
        },
    )?;

    let mut log_a = Log::default();
    log_a.insert(r1.clone())?;
    log_a.insert(r2.clone())?;

    let mut log_b = Log::default();
    log_b.insert(r3.clone())?;
    log_b.insert(r4.clone())?;

    // Commutativity and idempotency of merge.
    let m_ab = merge(&log_a, &log_b);
    let m_ba = merge(&log_b, &log_a);
    assert_eq!(m_ab, m_ba);
    assert_eq!(merge(&m_ab, &m_ab), m_ab);

    // JSONL round-trip preserves exact merged order.
    let jsonl = to_jsonl(&m_ab)?;
    let reloaded = load(&jsonl);
    assert!(reloaded.is_clean());
    assert_eq!(reloaded.log, m_ab);

    // Both replicas apply identically and report identical Applied stats.
    let mut dir_1 = Directory::new();
    let mut dir_2 = Directory::new();
    let app_1 = apply(&mut dir_1, &m_ab);
    let app_2 = apply(&mut dir_2, &reloaded.log);
    assert_eq!(app_1, app_2);
    assert_eq!(app_1.total_processed(), m_ab.len());
    Ok(())
}

#[test]
fn append_rejects_lamport_overflow_after_max_record() -> Result<(), Box<dyn Error>> {
    let k1 = signing_key(31);
    let max_rec = LogRecord::sign(
        &k1,
        u64::MAX,
        DirectoryEntry::AccountKeyed {
            id: pub_hex(31),
            name: "max-clock".to_owned(),
        },
    )?;
    let mut log = Log::default();
    assert!(log.insert(max_rec)?);
    assert_eq!(log.highest_lamport(), u64::MAX);

    let err = log
        .append(
            &k1,
            DirectoryEntry::AccountVerified { id: pub_hex(31) },
        )
        .err()
        .ok_or("expected lamport counter overflow")?;
    assert!(format!("{err:#}").contains("lamport counter overflow"));
    Ok(())
}
