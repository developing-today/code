//! Defensive offline-replay verification tests for `id_store::setup_journal` (#20411).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};

const DAY_ONE: u64 = 1_796_601_600;
const DAY_TWO: u64 = DAY_ONE + 86_400;

fn build_genesis(seed: u8, variant: CustodyVariant, day: u64) -> GenesisArtefacts {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let identity = key.verifying_key().to_bytes();
    let codes = GeneratedRecoveryCodes::from_entropy(&identity, |slot| [seed ^ slot.index(); 13]);
    GenesisArtefacts::sign(&key, variant, &codes, AdvisoryDay::containing(day))
        .expect("sign valid genesis")
}

#[test]
fn publish_and_read_back_leaves_only_canonical_genesis_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target_dir = dir.path().join("setup-genesis");
    let mut publisher = DirGenesisPublisher::new(&target_dir);
    let genesis = build_genesis(1, CustodyVariant::B, DAY_ONE);
    let id = genesis.setup.statement.identity;

    assert_eq!(publisher.published(&id).expect("read absent"), None);
    publisher.publish(&genesis).expect("publish genesis");

    let expected_path = publisher.record_path(&id);
    assert_eq!(
        expected_path.extension().and_then(|e| e.to_str()),
        Some(GENESIS_RECORD_EXTENSION)
    );
    assert_eq!(
        publisher.published(&id).expect("read published"),
        Some(genesis.clone())
    );
    assert_eq!(
        std::fs::read(&expected_path).expect("read raw bytes"),
        genesis.to_record_bytes().expect("encode record bytes")
    );
    assert_eq!(
        std::fs::read_dir(publisher.dir())
            .expect("read dir")
            .count(),
        1
    );
}

#[test]
fn republish_identical_is_idempotent_while_conflicting_genesis_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut publisher = DirGenesisPublisher::new(dir.path());
    let first = build_genesis(2, CustodyVariant::B, DAY_ONE);
    let conflicting = build_genesis(2, CustodyVariant::B, DAY_TWO);
    let id = first.setup.statement.identity;
    assert_eq!(id, conflicting.setup.statement.identity);

    publisher.publish(&first).expect("initial publish");
    publisher.publish(&first).expect("idempotent republish");

    let err = publisher
        .publish(&conflicting)
        .expect_err("second genesis for same identity must be refused");
    assert!(
        err.to_string().contains("already has a different genesis"),
        "unexpected error: {err}"
    );
    // Original genesis bytes on disk must remain intact.
    assert_eq!(
        publisher.published(&id).expect("read original"),
        Some(first)
    );
}

#[test]
fn corrupted_or_truncated_on_disk_genesis_fails_closed_never_absent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut publisher = DirGenesisPublisher::new(dir.path());
    let genesis = build_genesis(3, CustodyVariant::B, DAY_ONE);
    let id = genesis.setup.statement.identity;

    publisher.publish(&genesis).expect("publish");
    let path = publisher.record_path(&id);
    let orig = std::fs::read(&path).expect("read orig");

    // Single-bit tamper must report an error, never Ok(None).
    let mut tampered = orig.clone();
    let mid = tampered.len() / 2;
    tampered[mid] ^= 0x01;
    std::fs::write(&path, &tampered).expect("write tampered");
    assert!(publisher.published(&id).is_err());

    // Truncated file must also fail closed.
    std::fs::write(&path, &orig[..orig.len() / 3]).expect("write truncated");
    assert!(publisher.published(&id).is_err());
}

#[test]
fn wrong_identity_genesis_swapped_at_target_path_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let publisher = DirGenesisPublisher::new(dir.path());
    let alice = build_genesis(4, CustodyVariant::B, DAY_ONE);
    let bob = build_genesis(5, CustodyVariant::B, DAY_ONE);
    let alice_id = alice.setup.statement.identity;
    assert_ne!(alice_id, bob.setup.statement.identity);

    // Place Bob's otherwise-valid genesis bytes at Alice's expected path.
    let alice_path = publisher.record_path(&alice_id);
    std::fs::write(
        &alice_path,
        bob.to_record_bytes().expect("encode bob genesis"),
    )
    .expect("write swapped file");

    let err = publisher
        .published(&alice_id)
        .expect_err("wrong-identity genesis must fail verification");
    assert!(
        err.to_string().contains("names another identity"),
        "unexpected error: {err}"
    );
}

#[test]
fn invalid_in_memory_genesis_is_refused_before_creating_directory_or_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let nested = dir.path().join("never-created");
    let mut publisher = DirGenesisPublisher::new(&nested);
    let mut bad = build_genesis(6, CustodyVariant::B, DAY_ONE);
    bad.setup.signature[0] ^= 0xFF;

    let err = publisher
        .publish(&bad)
        .expect_err("invalid genesis signature must be refused");
    assert!(
        err.to_string().contains("refusing an invalid genesis"),
        "unexpected error: {err}"
    );
    assert!(!nested.exists());
}

#[test]
fn independent_identities_coexist_without_cross_contamination() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut publisher = DirGenesisPublisher::new(dir.path());
    let g1 = build_genesis(7, CustodyVariant::B, DAY_ONE);
    let g2 = build_genesis(8, CustodyVariant::B, DAY_TWO);
    let id1 = g1.setup.statement.identity;
    let id2 = g2.setup.statement.identity;

    publisher.publish(&g1).expect("publish g1");
    publisher.publish(&g2).expect("publish g2");

    assert_eq!(publisher.published(&id1).expect("read g1"), Some(g1));
    assert_eq!(publisher.published(&id2).expect("read g2"), Some(g2));
    assert_eq!(std::fs::read_dir(dir.path()).expect("read dir").count(), 2);
}
