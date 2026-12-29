//! Defensive offline-replay verification tests for `id_core::memo_trust`.
//!
//! Threat model (Refs #22911):
//! - Tampered or cross-key `MemoReceipt` values and weak Ed25519 keys must
//!   fail `MemoReceipt::verify`.
//! - Replaying duplicate receipts from the same builder must never inflate
//!   quorum counts in `decide`.
//! - Quarantined builders must count for nothing under any posture, while
//!   invalid `FraudProof` submissions must be rejected without quarantining.
//! - Disagreeing trusted builders must force deterministic reconstruction,
//!   and `partition_key` must isolate memo keys across secrets and scopes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{
    FraudProof, MAX_POSTURE_BUILDERS, MemoDecision, MemoReceipt, MemoResult, MemoTrustError,
    ReconstructReason, TrustLedger, VerificationPosture, decide, partition_key,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_result(key_byte: u8, out_byte: u8, snap_byte: u8) -> MemoResult {
    MemoResult {
        memo_key: [key_byte; 32],
        output_hash: [out_byte; 32],
        next_snapshot_hash: [snap_byte; 32],
    }
}

#[test]
fn receipt_tampering_and_weak_keys_fail_strict_verification() {
    let builder = signing_key(1);
    let result = sample_result(0x10, 0x20, 0x30);
    let valid = MemoReceipt::sign(&builder, result);
    assert!(valid.verify().is_ok());

    let mut bad_key_field = valid.clone();
    bad_key_field.result.memo_key[0] ^= 0x01;
    assert_eq!(bad_key_field.verify(), Err(MemoTrustError::BadSignature));

    let mut bad_out = valid.clone();
    bad_out.result.output_hash[0] ^= 0x01;
    assert_eq!(bad_out.verify(), Err(MemoTrustError::BadSignature));

    let mut bad_snap = valid.clone();
    bad_snap.result.next_snapshot_hash[0] ^= 0x01;
    assert_eq!(bad_snap.verify(), Err(MemoTrustError::BadSignature));

    let mut bad_sig = valid.clone();
    bad_sig.signature[63] ^= 0x01;
    assert_eq!(bad_sig.verify(), Err(MemoTrustError::BadSignature));

    // All-zero key is a small-order/weak point and must fail with BadKey.
    let mut weak_key = valid;
    weak_key.builder = [0u8; 32];
    assert_eq!(weak_key.verify(), Err(MemoTrustError::BadKey));
}

#[test]
fn duplicate_receipts_from_same_builder_cannot_inflate_quorum() {
    let b1 = signing_key(10);
    let b2 = signing_key(11);
    let result = sample_result(0x41, 0x42, 0x43);
    let r1 = MemoReceipt::sign(&b1, result);

    let posture = VerificationPosture::Quorum {
        k: 2,
        builders: BTreeSet::from([b1.verifying_key().to_bytes(), b2.verifying_key().to_bytes()]),
    };
    let ledger = TrustLedger::new();
    let seed = [0xAA; 32];

    // Supplying 3 identical valid receipts from b1 still counts as 1 builder.
    let decision = decide(
        &posture,
        &ledger,
        &seed,
        &result.memo_key,
        &[r1.clone(), r1.clone(), r1],
    )
    .unwrap();
    assert_eq!(
        decision,
        MemoDecision::Reconstruct {
            reason: ReconstructReason::NoQuorum,
            expected: Some(result),
        }
    );

    // Adding a second distinct builder meets k = 2.
    let r2 = MemoReceipt::sign(&b2, result);
    let decision2 = decide(
        &posture,
        &ledger,
        &seed,
        &result.memo_key,
        &[r2, MemoReceipt::sign(&b1, result)],
    )
    .unwrap();
    assert!(
        matches!(decision2, MemoDecision::Serve { result: served, vouched_by } if served == result && vouched_by.len() == 2)
    );
}

#[test]
fn quarantined_builder_counts_for_nothing_under_any_posture() {
    let dishonest = signing_key(20);
    let honest = signing_key(21);
    let dishonest_pk = dishonest.verifying_key().to_bytes();
    let honest_pk = honest.verifying_key().to_bytes();

    let true_res = sample_result(0x50, 0x01, 0x02);
    let lie_res = sample_result(0x50, 0xFF, 0x02);

    let lie_receipt = MemoReceipt::sign(&dishonest, lie_res);
    let honest_receipt = MemoReceipt::sign(&honest, true_res);

    let mut ledger = TrustLedger::new();
    let outcome = ledger.audit(true_res, &[lie_receipt, honest_receipt]);
    assert_eq!(outcome.confirmed, vec![honest_pk]);
    assert_eq!(outcome.quarantined.len(), 1);
    assert!(ledger.is_quarantined(&dishonest_pk));
    assert!(ledger.proof(&dishonest_pk).is_some());

    // Even a fresh, honestly signed receipt from the quarantined builder is ignored.
    let later_res = sample_result(0x51, 0x07, 0x08);
    let later_from_quarantined = MemoReceipt::sign(&dishonest, later_res);

    let trusted = VerificationPosture::TrustedBuilder {
        builders: BTreeSet::from([dishonest_pk]),
        spot_check_per_mille: 0,
    };
    let decision = decide(
        &trusted,
        &ledger,
        &[0xBB; 32],
        &later_res.memo_key,
        &[later_from_quarantined.clone()],
    )
    .unwrap();
    assert_eq!(
        decision,
        MemoDecision::Reconstruct {
            reason: ReconstructReason::NoTrustedReceipt,
            expected: None,
        }
    );

    let quorum = VerificationPosture::Quorum {
        k: 2,
        builders: BTreeSet::from([dishonest_pk, honest_pk]),
    };
    let later_from_honest = MemoReceipt::sign(&honest, later_res);
    let q_decision = decide(
        &quorum,
        &ledger,
        &[0xBB; 32],
        &later_res.memo_key,
        &[later_from_quarantined, later_from_honest],
    )
    .unwrap();
    assert_eq!(
        q_decision,
        MemoDecision::Reconstruct {
            reason: ReconstructReason::NoQuorum,
            expected: Some(later_res),
        }
    );
}

#[test]
fn fraud_proof_rejects_wrong_key_no_disagreement_and_bad_signature() {
    let b = signing_key(30);
    let b_pk = b.verifying_key().to_bytes();
    let res = sample_result(0x60, 0x11, 0x22);
    let receipt = MemoReceipt::sign(&b, res);

    let mut ledger = TrustLedger::new();

    // Wrong memo key in recomputed result.
    let wrong_key = FraudProof {
        receipt: receipt.clone(),
        recomputed: sample_result(0x61, 0x99, 0x22),
    };
    assert_eq!(
        ledger.accept_proof(wrong_key),
        Err(MemoTrustError::WrongKey)
    );
    assert!(!ledger.is_quarantined(&b_pk));

    // No disagreement (identical result).
    let no_diff = FraudProof {
        receipt: receipt.clone(),
        recomputed: res,
    };
    assert_eq!(
        ledger.accept_proof(no_diff),
        Err(MemoTrustError::NoDisagreement)
    );
    assert!(!ledger.is_quarantined(&b_pk));

    // Forged signature.
    let mut forged = receipt;
    forged.signature[0] ^= 0xFF;
    let bad_sig = FraudProof {
        receipt: forged,
        recomputed: sample_result(0x60, 0x99, 0x22),
    };
    assert_eq!(
        ledger.accept_proof(bad_sig),
        Err(MemoTrustError::BadSignature)
    );
    assert!(!ledger.is_quarantined(&b_pk));
}

#[test]
fn disagreeing_trusted_builders_force_spot_check_with_deterministic_tie_break() {
    let b1 = signing_key(40);
    let b2 = signing_key(41);
    let low = sample_result(0x70, 0x01, 0x01);
    let high = sample_result(0x70, 0x02, 0x01);

    let r_low = MemoReceipt::sign(&b1, low);
    let r_high = MemoReceipt::sign(&b2, high);

    let posture = VerificationPosture::TrustedBuilder {
        builders: BTreeSet::from([b1.verifying_key().to_bytes(), b2.verifying_key().to_bytes()]),
        spot_check_per_mille: 0,
    };
    let ledger = TrustLedger::new();
    let seed = [0xCC; 32];

    let d1 = decide(
        &posture,
        &ledger,
        &seed,
        &low.memo_key,
        &[r_high.clone(), r_low.clone()],
    )
    .unwrap();
    let d2 = decide(&posture, &ledger, &seed, &low.memo_key, &[r_low, r_high]).unwrap();

    // Order-independent tie-break selects the smaller MemoResult and forces SpotCheck.
    let expected = MemoDecision::Reconstruct {
        reason: ReconstructReason::SpotCheck,
        expected: Some(low),
    };
    assert_eq!(d1, expected);
    assert_eq!(d2, expected);
}

#[test]
fn posture_validation_rejects_malformed_configurations() {
    assert!(VerificationPosture::AlwaysReconstruct.validate().is_ok());

    let empty_trusted = VerificationPosture::TrustedBuilder {
        builders: BTreeSet::new(),
        spot_check_per_mille: 10,
    };
    assert!(matches!(
        empty_trusted.validate(),
        Err(MemoTrustError::BadPosture(_))
    ));

    let bad_rate = VerificationPosture::TrustedBuilder {
        builders: BTreeSet::from([signing_key(50).verifying_key().to_bytes()]),
        spot_check_per_mille: 1001,
    };
    assert!(matches!(
        bad_rate.validate(),
        Err(MemoTrustError::BadPosture(_))
    ));

    let zero_k = VerificationPosture::Quorum {
        k: 0,
        builders: BTreeSet::from([signing_key(50).verifying_key().to_bytes()]),
    };
    assert!(matches!(
        zero_k.validate(),
        Err(MemoTrustError::BadPosture(_))
    ));

    let high_k = VerificationPosture::Quorum {
        k: 2,
        builders: BTreeSet::from([signing_key(50).verifying_key().to_bytes()]),
    };
    assert!(matches!(
        high_k.validate(),
        Err(MemoTrustError::BadPosture(_))
    ));

    let mut too_many = BTreeSet::new();
    for i in 0..=MAX_POSTURE_BUILDERS {
        let mut seed = [0u8; 32];
        seed[0] = u8::try_from(i & 0xFF).unwrap();
        seed[1] = u8::try_from((i >> 8) & 0xFF).unwrap();
        too_many.insert(SigningKey::from_bytes(&seed).verifying_key().to_bytes());
    }
    let oversized = VerificationPosture::TrustedBuilder {
        builders: too_many,
        spot_check_per_mille: 0,
    };
    assert!(matches!(
        oversized.validate(),
        Err(MemoTrustError::BadPosture(_))
    ));
}

#[test]
fn partition_key_isolates_secrets_and_scopes_deterministically() {
    let secret_a = [0x11; 32];
    let secret_b = [0x22; 32];
    let memo_key = [0x33; 32];

    let k1 = partition_key(&secret_a, "tenant-a", &memo_key);
    let k2 = partition_key(&secret_a, "tenant-a", &memo_key);
    assert_eq!(k1, k2);

    assert_ne!(k1, partition_key(&secret_b, "tenant-a", &memo_key));
    assert_ne!(k1, partition_key(&secret_a, "tenant-b", &memo_key));
    assert_ne!(k1, memo_key);
}
