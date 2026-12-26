//! Defensive offline-replay, clock-skew, and tamper-rejection guards for
//! [`id_store::setup_journal::DirGenesisPublisher`] (#20411; design #5884).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use id_store::setup_journal::DirGenesisPublisher;

const BASE_DAY_SECS: u64 = 1_796_601_600; // 2026-12-07T00:00:00Z
const ONE_DAY_SECS: u64 = 86_400;

fn signed_genesis(seed: u8, variant: CustodyVariant, day_secs: u64) -> GenesisArtefacts {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let identity = key.verifying_key().to_bytes();
    let codes = GeneratedRecoveryCodes::from_entropy(&identity, |slot| [seed ^ slot.index(); 13]);
    GenesisArtefacts::sign(&key, variant, &codes, AdvisoryDay::containing(day_secs)).unwrap()
}

fn identity_of(artefacts: &GenesisArtefacts) -> [u8; 32] {
    artefacts.setup.statement.identity
}

#[test]
fn skewed_advisory_day_replay_for_same_identity_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut publisher = DirGenesisPublisher::new(dir.path());
    let original = signed_genesis(11, CustodyVariant::B, BASE_DAY_SECS);
    let id = identity_of(&original);
    publisher.publish(&original).unwrap();

    // Forward-skewed and backward-skewed AdvisoryDay replays produce distinct
    // genesis records for the same identity and must never overwrite the first.
    for skewed_day in [BASE_DAY_SECS + ONE_DAY_SECS, BASE_DAY_SECS - ONE_DAY_SECS] {
        let skewed = signed_genesis(11, CustodyVariant::B, skewed_day);
        let err = publisher.publish(&skewed).unwrap_err();
        assert!(
            err.0.contains("already has a different genesis"),
            "expected conflicting-genesis refusal for skewed day {skewed_day}, got: {err}"
        );
    }

    assert_eq!(publisher.published(&id).unwrap(), Some(original));
}

#[test]
fn tampered_recovery_set_signature_is_refused_before_disk_write() {
    let dir = tempfile::tempdir().unwrap();
    let mut publisher = DirGenesisPublisher::new(dir.path().join("genesis"));
    let mut tampered = signed_genesis(12, CustodyVariant::B, BASE_DAY_SECS);
    tampered.recovery_set.signature[0] ^= 0x80;

    let err = publisher.publish(&tampered).unwrap_err();
    assert!(err.0.contains("invalid genesis"), "{err}");
    assert!(
        !publisher.dir().exists(),
        "invalid genesis must fail before creating the journal directory"
    );
}

#[test]
fn corrupt_or_empty_on_disk_record_blocks_silent_overwrite_and_never_reads_as_absent() {
    let dir = tempfile::tempdir().unwrap();
    let mut publisher = DirGenesisPublisher::new(dir.path());
    let artefacts = signed_genesis(13, CustodyVariant::B, BASE_DAY_SECS);
    let id = identity_of(&artefacts);
    let path = publisher.record_path(&id);
    let valid_bytes = artefacts.to_record_bytes().unwrap();

    // Empty 0-byte record on disk: publish must refuse to overwrite and published must error.
    std::fs::write(&path, []).unwrap();
    let pub_err = publisher.publish(&artefacts).unwrap_err();
    assert!(
        pub_err.0.contains("already has a different genesis"),
        "{pub_err}"
    );
    let read_err = publisher.published(&id).unwrap_err();
    assert!(read_err.0.contains("damaged"), "{read_err}");

    // Trailing-garbage record on disk: must refuse overwrite and report damaged/failed read.
    let mut with_trailing = valid_bytes.clone();
    with_trailing.push(0x00);
    std::fs::write(&path, &with_trailing).unwrap();
    let pub_err = publisher.publish(&artefacts).unwrap_err();
    assert!(
        pub_err.0.contains("already has a different genesis"),
        "{pub_err}"
    );
    assert!(
        publisher.published(&id).is_err(),
        "trailing garbage on a genesis record must fail verification/decode"
    );
}

#[test]
fn cross_identity_substitution_on_disk_blocks_both_read_and_publish() {
    let dir = tempfile::tempdir().unwrap();
    let mut publisher = DirGenesisPublisher::new(dir.path());
    let alice = signed_genesis(21, CustodyVariant::B, BASE_DAY_SECS);
    let bob = signed_genesis(22, CustodyVariant::B, BASE_DAY_SECS);
    let alice_id = identity_of(&alice);
    let alice_path = publisher.record_path(&alice_id);

    // Plant Bob's valid genesis bytes at Alice's path.
    std::fs::write(&alice_path, bob.to_record_bytes().unwrap()).unwrap();

    let read_err = publisher.published(&alice_id).unwrap_err();
    assert!(read_err.0.contains("another identity"), "{read_err}");

    let pub_err = publisher.publish(&alice).unwrap_err();
    assert!(
        pub_err.0.contains("already has a different genesis"),
        "{pub_err}"
    );
}

#[test]
fn repeated_idempotent_publish_leaves_no_temporary_file_residue() {
    let dir = tempfile::tempdir().unwrap();
    let mut publisher = DirGenesisPublisher::new(dir.path());
    let artefacts = signed_genesis(31, CustodyVariant::C, BASE_DAY_SECS);
    let id = identity_of(&artefacts);

    for _ in 0..3 {
        publisher.publish(&artefacts).unwrap();
    }

    let entries: Vec<_> = std::fs::read_dir(publisher.dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries.len(), 1);
    assert!(
        entries[0].ends_with(".genesis"),
        "expected only canonical .genesis file, found: {entries:?}"
    );
    assert_eq!(publisher.published(&id).unwrap(), Some(artefacts));
}
