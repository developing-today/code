//! Replicated home-server `directory_log` CRDT convergence, JSONL crash recovery,
//! and deterministic replay tests (`id-directory`, Lane C 20261231-2259z; Refs #4409, #3447).

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_directory::directory::{Directory, DirectoryEntry};
use id_directory::directory_log::{Log, LogRecord, SkipReason, apply, load, merge, to_jsonl};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn public_hex(seed: u8) -> String {
    hex_encode(&signing_key(seed).verifying_key().to_bytes())
}

#[test]
fn log_merge_is_commutative_associative_and_idempotent_with_convergent_apply()
-> Result<(), String> {
    let k1 = signing_key(11);
    let k2 = signing_key(22);
    let k3 = signing_key(33);

    let mut log_a = Log::default();
    assert!(log_a.is_empty());
    assert_eq!(log_a.highest_lamport(), 0);
    let r1 = log_a
        .append(
            &k1,
            DirectoryEntry::AccountKeyed {
                id: public_hex(11),
                name: "alpha".to_owned(),
            },
        )
        .map_err(|err| err.to_string())?;
    let r2 = log_a
        .append(
            &k1,
            DirectoryEntry::AccountVerified { id: public_hex(11) },
        )
        .map_err(|err| err.to_string())?;
    assert_eq!(log_a.len(), 2);
    assert_eq!(log_a.highest_lamport(), 2);
    // Duplicate insert is a no-op returning Ok(false).
    assert!(!log_a.insert(r1.clone()).map_err(|err| err.to_string())?);
    assert_eq!(r2.lamport, 2);

    let mut log_b = Log::default();
    log_b
        .append(
            &k2,
            DirectoryEntry::AccountKeyed {
                id: public_hex(22),
                name: "beta".to_owned(),
            },
        )
        .map_err(|err| err.to_string())?;
    log_b
        .append(
            &k2,
            DirectoryEntry::AccountKeyAdded {
                id: public_hex(22),
                key: public_hex(33),
            },
        )
        .map_err(|err| err.to_string())?;

    let mut log_c = Log::default();
    log_c
        .append(
            &k3,
            DirectoryEntry::AccountKeyed {
                id: public_hex(33),
                name: "gamma".to_owned(),
            },
        )
        .map_err(|err| err.to_string())?;

    // Commutativity, idempotence, and associativity.
    let ab = merge(&log_a, &log_b);
    let ba = merge(&log_b, &log_a);
    assert_eq!(ab, ba);
    assert_eq!(merge(&ab, &ab), ab);
    let ab_c = merge(&ab, &log_c);
    let a_bc = merge(&log_a, &merge(&log_b, &log_c));
    assert_eq!(ab_c, a_bc);
    assert_eq!(ab_c.len(), 5);

    // Deterministic replay across independent replicas yields identical outcomes.
    let mut dir_1 = Directory::new();
    let mut dir_2 = Directory::new();
    let app_1 = apply(&mut dir_1, &ab_c);
    let app_2 = apply(&mut dir_2, &a_bc);
    assert_eq!(app_1, app_2);
    assert_eq!(app_1.total_processed(), 5);
    assert_eq!(app_1.applied + app_1.refused_count(), 5);
    Ok(())
}

#[test]
fn jsonl_roundtrip_and_crash_truncated_or_modified_lines_are_classified() -> Result<(), String> {
    let k1 = signing_key(44);
    let mut log = Log::default();
    let rec1 = log
        .append(
            &k1,
            DirectoryEntry::AccountKeyed {
                id: public_hex(44),
                name: "delta".to_owned(),
            },
        )
        .map_err(|err| err.to_string())?;
    let rec2 = log
        .append(
            &k1,
            DirectoryEntry::AccountVerified { id: public_hex(44) },
        )
        .map_err(|err| err.to_string())?;

    let encoded = to_jsonl(&log).map_err(|err| err.to_string())?;
    let clean = load(&encoded);
    assert!(clean.is_clean());
    assert_eq!(clean.skipped_count(), 0);
    assert_eq!(clean.log, log);

    // Build an unverified record by altering lamport after signing.
    let mut altered = rec2.clone();
    altered.lamport += 1;
    assert!(altered.verify().is_err());
    let altered_line = serde_json::to_string(&altered).map_err(|err| err.to_string())?;
    let valid_line = serde_json::to_string(&rec1).map_err(|err| err.to_string())?;

    // Combine: valid line, malformed middle line, unverified line, and truncated final line (no trailing '\n').
    let mixed = format!("{valid_line}\n{{not-json\n{altered_line}\n{{\"author\":\"partial\"");
    let loaded = load(&mixed);
    assert!(!loaded.is_clean());
    assert_eq!(loaded.log.len(), 1);
    assert_eq!(loaded.skipped_count(), 3);
    assert_eq!(loaded.skipped[0].line, 2);
    assert!(matches!(loaded.skipped[0].reason, SkipReason::Malformed(_)));
    assert_eq!(loaded.skipped[1].line, 3);
    assert!(matches!(loaded.skipped[1].reason, SkipReason::Unverified(_)));
    assert_eq!(loaded.skipped[2].line, 4);
    assert_eq!(loaded.skipped[2].reason, SkipReason::Truncated);

    // Direct LogRecord::sign + verify roundtrip check.
    let standalone = LogRecord::sign(
        &k1,
        9,
        DirectoryEntry::AccountKeyed {
            id: public_hex(44),
            name: "delta-v2".to_owned(),
        },
    )
    .map_err(|err| err.to_string())?;
    assert!(standalone.verify().is_ok());
    Ok(())
}
