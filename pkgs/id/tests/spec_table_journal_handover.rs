//! Spec-derived test table for `id_core::graph::journal_handover` (#20793, #20785).
//!
//! Covers wire constants, disjoint NUL-terminated signing/digest domains,
//! error class taxonomy, torsion-free key validation, policy/anchor digest
//! determinism, dual-quorum `WitnessHandoverCheckpoint` validation/sign/verify,
//! and `PrefixPruneTombstone` validation/sign/verify round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::JournalCheckpointPolicy;
use id_core::graph::journal_handover::{
    HANDOVER_ANCHOR_DIGEST_DOMAIN, HANDOVER_ID_DIGEST_DOMAIN, HANDOVER_INCOMING_SIGNING_DOMAIN,
    HANDOVER_OUTGOING_SIGNING_DOMAIN, HANDOVER_POLICY_DIGEST_DOMAIN, HandoverError, HandoverId,
    JOURNAL_HANDOVER_WIRE_VERSION, MAX_HANDOVER_CHAIN_LEN, MAX_HANDOVER_REASON_BYTES,
    PRUNE_TOMBSTONE_ID_DIGEST_DOMAIN, PRUNE_TOMBSTONE_SIGNING_DOMAIN, PrefixPrunePayload,
    PrefixPruneTombstone, WitnessHandoverCheckpoint, WitnessHandoverPayload, compute_anchor_digest,
    policy_digest, verify_handover_public_key,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn env_id(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn policy_for(keys: &[&SigningKey], quorum_m: u16) -> JournalCheckpointPolicy {
    let witness_keys: BTreeSet<[u8; 32]> =
        keys.iter().map(|k| k.verifying_key().to_bytes()).collect();
    JournalCheckpointPolicy {
        max_entries: 16,
        quorum_m,
        witness_keys,
    }
}

#[test]
fn journal_handover_constants_domains_and_error_classes() {
    assert_eq!(JOURNAL_HANDOVER_WIRE_VERSION, 1);
    assert_eq!(MAX_HANDOVER_REASON_BYTES, 256);
    assert_eq!(MAX_HANDOVER_CHAIN_LEN, 4_096);

    let domains: [&[u8]; 7] = [
        HANDOVER_OUTGOING_SIGNING_DOMAIN,
        HANDOVER_INCOMING_SIGNING_DOMAIN,
        PRUNE_TOMBSTONE_SIGNING_DOMAIN,
        HANDOVER_ID_DIGEST_DOMAIN,
        PRUNE_TOMBSTONE_ID_DIGEST_DOMAIN,
        HANDOVER_POLICY_DIGEST_DOMAIN,
        HANDOVER_ANCHOR_DIGEST_DOMAIN,
    ];
    let unique: BTreeSet<&[u8]> = domains.iter().copied().collect();
    assert_eq!(unique.len(), 7);
    for d in domains {
        assert!(d.ends_with(b"\0"));
    }

    let err_cases: [(HandoverError, &str); 7] = [
        (
            HandoverError::UnsupportedVersion { found: 2 },
            "unsupported",
        ),
        (HandoverError::WeakKey { field: "k" }, "weak_key"),
        (HandoverError::DuplicateWitness, "bad_witness"),
        (
            HandoverError::InsufficientQuorum {
                required: 2,
                verified: 1,
            },
            "insufficient_quorum",
        ),
        (
            HandoverError::PolicyDigestMismatch { epoch: 0 },
            "policy_mismatch",
        ),
        (
            HandoverError::InvalidPruneBoundary {
                pruned_through_seq: 0,
                retained_from_seq: 1,
            },
            "malformed",
        ),
        (
            HandoverError::ChainTooLong {
                len: 5000,
                max: MAX_HANDOVER_CHAIN_LEN,
            },
            "limit_exceeded",
        ),
    ];
    for (err, expected) in err_cases {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn journal_handover_key_policy_and_anchor_digest_helpers() {
    let k1 = key(1);
    let k2 = key(2);
    let pk1 = k1.verifying_key().to_bytes();
    assert!(verify_handover_public_key(&pk1, "witness").is_ok());

    // Identity point [1, 0, ..., 0] is a small-order torsion key.
    let mut torsion = [0u8; 32];
    torsion[0] = 1;
    assert!(matches!(
        verify_handover_public_key(&torsion, "witness"),
        Err(HandoverError::WeakKey { .. })
    ));

    let p1 = policy_for(&[&k1], 1);
    let p2 = policy_for(&[&k2], 1);
    assert_eq!(policy_digest(&p1).unwrap(), policy_digest(&p1).unwrap());
    assert_ne!(policy_digest(&p1).unwrap(), policy_digest(&p2).unwrap());

    let j = env_id(10);
    let a1 = env_id(20);
    let a2 = env_id(21);
    let d1 = compute_anchor_digest(&j, 5, &a1, &[3u8; 32]).unwrap();
    let d2 = compute_anchor_digest(&j, 5, &a2, &[3u8; 32]).unwrap();
    assert_eq!(d1, compute_anchor_digest(&j, 5, &a1, &[3u8; 32]).unwrap());
    assert_ne!(d1, d2);
}

#[test]
fn witness_handover_validation_dual_quorum_sign_and_cbor_round_trip() {
    let old_k = key(11);
    let new_k = key(12);
    let outgoing = policy_for(&[&old_k], 1);
    let incoming = policy_for(&[&new_k], 1);
    let prev_digest = policy_digest(&outgoing).unwrap();
    let journal = env_id(1);
    let anchor = env_id(2);

    let valid_payload = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: journal,
        from_epoch: 0,
        to_epoch: 1,
        prev_handover_id: None,
        anchor_seq: 10,
        anchor_entry_id: anchor,
        anchor_chain_acc_hash: [0x55; 32],
        anchor_checkpoint_id: None,
        prev_policy_digest: prev_digest,
        next_policy: incoming.clone(),
        reason: "planned-rotation".to_owned(),
    };
    valid_payload.validate().unwrap();

    // Validation rejection table.
    let mut bad_ver = valid_payload.clone();
    bad_ver.v = 9;
    assert!(matches!(
        bad_ver.validate(),
        Err(HandoverError::UnsupportedVersion { found: 9 })
    ));

    let mut bad_epoch = valid_payload.clone();
    bad_epoch.to_epoch = 3;
    assert!(matches!(
        bad_epoch.validate(),
        Err(HandoverError::InvalidField {
            field: "to_epoch",
            ..
        })
    ));

    let mut epoch0_with_prev = valid_payload.clone();
    epoch0_with_prev.prev_handover_id = Some(HandoverId::new([1u8; 32]));
    assert!(matches!(
        epoch0_with_prev.validate(),
        Err(HandoverError::BrokenHandoverChain { epoch: 0, .. })
    ));

    let mut zero_seq = valid_payload.clone();
    zero_seq.anchor_seq = 0;
    assert!(matches!(
        zero_seq.validate(),
        Err(HandoverError::InvalidField {
            field: "anchor_seq",
            ..
        })
    ));

    let mut same_id = valid_payload.clone();
    same_id.anchor_entry_id = journal;
    assert!(matches!(
        same_id.validate(),
        Err(HandoverError::InvalidField {
            field: "anchor_entry_id",
            ..
        })
    ));

    // Dual-quorum sign, CBOR round-trip, verify, and wrong-policy rejection.
    let signed =
        WitnessHandoverCheckpoint::sign(valid_payload, &outgoing, &[&old_k], &[&new_k]).unwrap();
    let bytes = signed.to_canonical_cbor().unwrap();
    let decoded = WitnessHandoverCheckpoint::decode_canonical(&bytes).unwrap();
    assert_eq!(decoded, signed);
    decoded.verify_against_policy(&outgoing).unwrap();
    assert_eq!(
        decoded.handover_id().unwrap(),
        signed.handover_id().unwrap()
    );
    assert_eq!(
        decoded.verify_against_policy(&incoming).unwrap_err(),
        HandoverError::PolicyDigestMismatch { epoch: 0 }
    );
}

#[test]
fn prefix_prune_tombstone_validation_sign_verify_and_cbor_round_trip() {
    let w1 = key(31);
    let w2 = key(32);
    let pol = policy_for(&[&w1], 1);
    let other_pol = policy_for(&[&w2], 1);
    let pol_digest = policy_digest(&pol).unwrap();
    let journal = env_id(5);
    let anchor = env_id(6);

    let valid_payload = PrefixPrunePayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: journal,
        pruned_through_seq: 100,
        retained_from_seq: 101,
        anchor_entry_id: anchor,
        anchor_chain_acc_hash: [0x22; 32],
        anchor_checkpoint_digest: [0x33; 32],
        anchor_checkpoint_id: None,
        witness_epoch: 1,
        witness_policy_digest: pol_digest,
        prev_tombstone_id: None,
        cold_archive_digest: None,
        reason: "retention-window".to_owned(),
    };
    valid_payload.validate().unwrap();

    let mut zero_prune = valid_payload.clone();
    zero_prune.pruned_through_seq = 0;
    zero_prune.retained_from_seq = 1;
    assert!(matches!(
        zero_prune.validate(),
        Err(HandoverError::InvalidPruneBoundary { .. })
    ));

    let mut gap_boundary = valid_payload.clone();
    gap_boundary.retained_from_seq = 105;
    assert!(matches!(
        gap_boundary.validate(),
        Err(HandoverError::InvalidPruneBoundary { .. })
    ));

    let mut zero_cp_digest = valid_payload.clone();
    zero_cp_digest.anchor_checkpoint_digest = [0u8; 32];
    assert!(matches!(
        zero_cp_digest.validate(),
        Err(HandoverError::InvalidField {
            field: "anchor_checkpoint_digest",
            ..
        })
    ));

    let signed = PrefixPruneTombstone::sign(valid_payload, 1, &pol, &[&w1]).unwrap();
    let bytes = signed.to_canonical_cbor().unwrap();
    let decoded = PrefixPruneTombstone::decode_canonical(&bytes).unwrap();
    assert_eq!(decoded, signed);
    decoded.verify_against_policy(1, &pol).unwrap();
    assert_eq!(
        decoded.tombstone_id().unwrap(),
        signed.tombstone_id().unwrap()
    );
    assert!(matches!(
        decoded.verify_against_policy(2, &pol),
        Err(HandoverError::InvalidField {
            field: "witness_epoch",
            ..
        })
    ));
    assert_eq!(
        decoded.verify_against_policy(1, &other_pol).unwrap_err(),
        HandoverError::PolicyDigestMismatch { epoch: 1 }
    );
}
