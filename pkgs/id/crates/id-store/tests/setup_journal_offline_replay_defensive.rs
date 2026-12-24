//! Defensive offline-replay verification tests for `id_store::setup_journal`
//! (Refs #20411, Refs #5884, Refs #4405, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts, SECONDS_PER_DAY};
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};

const BASE_DAY: u64 = 1_796_601_600; // 2026-12-07T00:00:00Z

fn make_genesis(seed: u8, variant: CustodyVariant, day: u64, code_xor: u8) -> GenesisArtefacts {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let identity = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&identity, |slot| [code_xor ^ slot.index(); 13]);
    GenesisArtefacts::sign(&key, variant, &codes, AdvisoryDay::containing(day)).unwrap()
}

#[test]
fn clock_skew_advisory_day_equivocation_is_refused_and_original_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let mut publisher = DirGenesisPublisher::new(dir.path().join("genesis"));

    let original = make_genesis(11, CustodyVariant::B, BASE_DAY, 11);
    let id = original.setup.statement.identity;
    publisher.publish(&original).unwrap();

    // Same identity and recovery codes, but skewed across midnight UTC to the next advisory day.
    let skewed = make_genesis(11, CustodyVariant::B, BASE_DAY + SECONDS_PER_DAY, 11);
    let err = publisher.publish(&skewed).unwrap_err();
    assert!(
        err.0.contains("already has a different genesis"),
        "expected conflicting-genesis refusal, got: {err}"
    );

    // Original durable record must remain intact and verifiable.
    assert_eq!(publisher.published(&id).unwrap(), Some(original));
}

#[test]
fn tamper_matrix_returns_error_never_absence() {
    let dir = tempfile::tempdir().unwrap();
    let mut publisher = DirGenesisPublisher::new(dir.path());
    let valid = make_genesis(22, CustodyVariant::B, BASE_DAY, 22);
    let id = valid.setup.statement.identity;
    publisher.publish(&valid).unwrap();
    let path = publisher.record_path(&id);
    assert_eq!(
        path.extension().and_then(|e| e.to_str()),
        Some(GENESIS_RECORD_EXTENSION)
    );
    let canonical_bytes = std::fs::read(&path).unwrap();

    // 1. Zero-byte empty file on disk must fail closed, never look absent.
    std::fs::write(&path, []).unwrap();
    let err = publisher.published(&id).unwrap_err();
    assert!(err.0.contains("damaged"), "empty file must error: {err}");

    // 2. Trailing garbage byte after canonical CBOR record must fail closed.
    let mut with_trailing = canonical_bytes.clone();
    with_trailing.push(0x00);
    std::fs::write(&path, &with_trailing).unwrap();
    let err = publisher.published(&id).unwrap_err();
    assert!(err.0.contains("damaged"), "trailing byte must error: {err}");

    // 3. Flipped setup signature bit must fail verification.
    let mut bad_setup_sig = valid.clone();
    bad_setup_sig.setup.signature[0] ^= 0x80;
    std::fs::write(&path, bad_setup_sig.to_record_bytes().unwrap()).unwrap();
    let err = publisher.published(&id).unwrap_err();
    assert!(
        err.0.contains("fails verification"),
        "flipped setup signature must error: {err}"
    );

    // 4. Non-canonical Ed25519 scalar s >= L (all 0xff bytes in upper 32 bytes of signature).
    let mut malleable = valid.clone();
    malleable.setup.signature[32..64].fill(0xff);
    std::fs::write(&path, malleable.to_record_bytes().unwrap()).unwrap();
    let err = publisher.published(&id).unwrap_err();
    assert!(
        err.0.contains("fails verification"),
        "non-canonical Ed25519 scalar must error: {err}"
    );

    // 5. Cross-identity substitution: a valid genesis for another identity placed under id's filename.
    let other = make_genesis(23, CustodyVariant::B, BASE_DAY, 23);
    std::fs::write(&path, other.to_record_bytes().unwrap()).unwrap();
    let err = publisher.published(&id).unwrap_err();
    assert!(
        err.0.contains("another identity"),
        "cross-identity substitution must error: {err}"
    );

    // 6. Re-publishing the original valid genesis must NOT silently overwrite a tampered record.
    let err = publisher.publish(&valid).unwrap_err();
    assert!(
        err.0.contains("already has a different genesis"),
        "publish must refuse to overwrite mismatched on-disk bytes: {err}"
    );
}

#[test]
fn stale_temp_file_does_not_block_or_corrupt_atomic_publish() {
    let dir = tempfile::tempdir().unwrap();
    let genesis_dir = dir.path().join("genesis");
    std::fs::create_dir_all(&genesis_dir).unwrap();

    // Pre-populate a stale temp file matching the pid naming pattern.
    let stale_tmp = genesis_dir.join(format!(".genesis.{}.0.tmp", std::process::id()));
    std::fs::write(&stale_tmp, b"stale-partial-write").unwrap();

    let mut publisher = DirGenesisPublisher::new(&genesis_dir);
    let first = make_genesis(31, CustodyVariant::B, BASE_DAY, 31);
    let second = make_genesis(32, CustodyVariant::C, BASE_DAY, 32);

    publisher.publish(&first).unwrap();
    publisher.publish(&first).unwrap(); // idempotent replay
    publisher.publish(&second).unwrap(); // multi-identity isolation

    assert_eq!(
        publisher
            .published(&first.setup.statement.identity)
            .unwrap(),
        Some(first)
    );
    assert_eq!(
        publisher
            .published(&second.setup.statement.identity)
            .unwrap(),
        Some(second)
    );
    // Stale pre-existing temp file was skipped, not clobbered.
    assert_eq!(std::fs::read(&stale_tmp).unwrap(), b"stale-partial-write");
}
