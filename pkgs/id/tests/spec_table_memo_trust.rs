#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::memo_trust`.
//!
//! Covers `partition_key` tenant isolation, `MemoReceipt` signing/tamper checks,
//! `VerificationPosture` validation, `decide` across AlwaysReconstruct /
//! TrustedBuilder / Quorum, and `FraudProof` + `TrustLedger` quarantine.

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{
    FraudProof, MAX_POSTURE_BUILDERS, MEMO_RECEIPT_VERSION, MemoDecision, MemoReceipt, MemoResult,
    MemoTrustError, ReconstructReason, TrustLedger, VerificationPosture, decide, partition_key,
};
use std::collections::BTreeSet;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn result(memo_key: u8, out: u8, snap: u8) -> MemoResult {
    MemoResult {
        memo_key: [memo_key; 32],
        output_hash: [out; 32],
        next_snapshot_hash: [snap; 32],
    }
}

#[test]
fn constants_partition_key_and_receipt_verification() {
    assert_eq!(MEMO_RECEIPT_VERSION, 1);
    assert_eq!(MAX_POSTURE_BUILDERS, 64);

    let secret_a = [0x11; 32];
    let secret_b = [0x22; 32];
    let raw_key = [0x33; 32];

    let p1 = partition_key(&secret_a, "tenant-a", &raw_key);
    let p2 = partition_key(&secret_a, "tenant-a", &raw_key);
    let p_diff_scope = partition_key(&secret_a, "tenant-b", &raw_key);
    let p_diff_secret = partition_key(&secret_b, "tenant-a", &raw_key);

    assert_eq!(p1, p2);
    assert_ne!(p1, p_diff_scope);
    assert_ne!(p1, p_diff_secret);

    let builder = key(1);
    let mut receipt = MemoReceipt::sign(&builder, result(1, 2, 3));
    assert_eq!(receipt.verify(), Ok(()));

    receipt.result.output_hash[0] ^= 0xff;
    assert_eq!(receipt.verify(), Err(MemoTrustError::BadSignature));
}

#[test]
fn posture_validation_table() {
    let b1 = key(1).verifying_key().to_bytes();
    let b2 = key(2).verifying_key().to_bytes();

    assert_eq!(VerificationPosture::AlwaysReconstruct.validate(), Ok(()));
    assert_eq!(
        VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([b1]),
            spot_check_per_mille: 1000,
        }
        .validate(),
        Ok(())
    );
    assert!(matches!(
        VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([b1]),
            spot_check_per_mille: 1001,
        }
        .validate(),
        Err(MemoTrustError::BadPosture(_))
    ));
    assert!(matches!(
        VerificationPosture::TrustedBuilder {
            builders: BTreeSet::new(),
            spot_check_per_mille: 0,
        }
        .validate(),
        Err(MemoTrustError::BadPosture(_))
    ));
    assert_eq!(
        VerificationPosture::Quorum {
            k: 2,
            builders: BTreeSet::from([b1, b2]),
        }
        .validate(),
        Ok(())
    );
    assert!(matches!(
        VerificationPosture::Quorum {
            k: 0,
            builders: BTreeSet::from([b1]),
        }
        .validate(),
        Err(MemoTrustError::BadPosture(_))
    ));
    assert!(matches!(
        VerificationPosture::Quorum {
            k: 3,
            builders: BTreeSet::from([b1, b2]),
        }
        .validate(),
        Err(MemoTrustError::BadPosture(_))
    ));
}

#[test]
fn decide_and_trust_ledger_quarantine_matrix() {
    let b1 = key(10);
    let b2 = key(11);
    let b3 = key(12);
    let b1_pub = b1.verifying_key().to_bytes();
    let b2_pub = b2.verifying_key().to_bytes();
    let b3_pub = b3.verifying_key().to_bytes();

    let good = result(7, 1, 1);
    let forged = result(7, 9, 9);
    let r1 = MemoReceipt::sign(&b1, good);
    let r2 = MemoReceipt::sign(&b2, good);
    let r_bad = MemoReceipt::sign(&b3, forged);

    let seed = [0x55; 32];
    let mut ledger = TrustLedger::new();

    // AlwaysReconstruct never serves receipts.
    assert_eq!(
        decide(
            &VerificationPosture::AlwaysReconstruct,
            &ledger,
            &seed,
            &good.memo_key,
            std::slice::from_ref(&r1),
        ),
        Ok(MemoDecision::Reconstruct {
            reason: ReconstructReason::PostureRequiresIt,
            expected: None,
        })
    );

    // TrustedBuilder with 0 per-mille serves listed builder; 1000 per-mille always spot-checks.
    let serve_posture = VerificationPosture::TrustedBuilder {
        builders: BTreeSet::from([b1_pub]),
        spot_check_per_mille: 0,
    };
    assert_eq!(
        decide(
            &serve_posture,
            &ledger,
            &seed,
            &good.memo_key,
            std::slice::from_ref(&r1)
        ),
        Ok(MemoDecision::Serve {
            result: good,
            vouched_by: vec![b1_pub],
        })
    );

    let spot_posture = VerificationPosture::TrustedBuilder {
        builders: BTreeSet::from([b1_pub]),
        spot_check_per_mille: 1000,
    };
    assert_eq!(
        decide(
            &spot_posture,
            &ledger,
            &seed,
            &good.memo_key,
            std::slice::from_ref(&r1)
        ),
        Ok(MemoDecision::Reconstruct {
            reason: ReconstructReason::SpotCheck,
            expected: Some(good),
        })
    );

    // Quorum k=2 requires two distinct builders agreeing.
    let quorum = VerificationPosture::Quorum {
        k: 2,
        builders: BTreeSet::from([b1_pub, b2_pub, b3_pub]),
    };
    assert_eq!(
        decide(
            &quorum,
            &ledger,
            &seed,
            &good.memo_key,
            &[r1.clone(), r1.clone()]
        ),
        Ok(MemoDecision::Reconstruct {
            reason: ReconstructReason::NoQuorum,
            expected: Some(good),
        })
    );
    assert_eq!(
        decide(
            &quorum,
            &ledger,
            &seed,
            &good.memo_key,
            &[r1.clone(), r2.clone()]
        ),
        Ok(MemoDecision::Serve {
            result: good,
            vouched_by: vec![b1_pub, b2_pub],
        })
    );

    // FraudProof validation rejects agreeing results and wrong keys.
    assert_eq!(
        FraudProof {
            receipt: r1.clone(),
            recomputed: good,
        }
        .verify(),
        Err(MemoTrustError::NoDisagreement)
    );
    assert_eq!(
        FraudProof {
            receipt: r1.clone(),
            recomputed: result(8, 2, 2),
        }
        .verify(),
        Err(MemoTrustError::WrongKey)
    );

    // Audit confirms honest builders and quarantines dishonest builder b3.
    let outcome = ledger.audit(good, &[r1, r_bad]);
    assert_eq!(outcome.confirmed, vec![b1_pub]);
    assert_eq!(outcome.quarantined.len(), 1);
    assert!(ledger.is_quarantined(&b3_pub));
    assert!(ledger.proof(&b3_pub).is_some());
    assert!(!ledger.is_quarantined(&b1_pub));
}
