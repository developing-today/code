//! Edge-case property-based tests for `id_worlds::world_memo_shared` (Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{ReconstructReason, TrustLedger, VerificationPosture};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value, value_result,
};
use proptest::prelude::*;

fn hex_key_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn builder_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pure_eligibility() -> MemoEligibility {
    MemoEligibility::new(true, Vec::<String>::new())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `admit_offer` enforces strict refusal precedence:
    /// `Ineligible` beats `BadKey` and `BadPosture`; `BadKey` beats `BadPosture`.
    /// Uppercase hex keys (64 chars with `A..=F`) are rejected as `BadKey`.
    #[test]
    fn prop_refusal_precedence_and_strict_lowercase_hex_keys(
        lower_hex in hex_key_strategy(),
        output in prop::collection::vec(any::<u8>(), 0..=32),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..=32),
        seed in any::<[u8; 32]>(),
    ) {
        let offer = SharedMemoOffer {
            value: MemoValue {
                output,
                next_snapshot,
            },
            receipts: Vec::new(),
        };
        let bad_posture = VerificationPosture::Quorum {
            k: 0,
            builders: BTreeSet::new(),
        };
        let ineligible_unpure = MemoEligibility::new(false, Vec::<String>::new());
        let ineligible_granted = MemoEligibility::new(true, vec!["net".to_owned()]);
        let ledger = TrustLedger::new();

        // Ineligible beats BadKey and BadPosture.
        prop_assert_eq!(
            admit_offer(&ineligible_unpure, &bad_posture, &ledger, &seed, "not-hex", &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );
        prop_assert_eq!(
            admit_offer(&ineligible_granted, &bad_posture, &ledger, &seed, "not-hex", &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );

        // Eligible + BadKey beats BadPosture.
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &bad_posture, &ledger, &seed, "short", &offer),
            SharedAdmission::Refuse(RefuseReason::BadKey)
        );

        // Eligible + valid lowercase hex reaches BadPosture.
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &bad_posture, &ledger, &seed, &lower_hex, &offer),
            SharedAdmission::Refuse(RefuseReason::BadPosture)
        );

        // Uppercase hex variant (when containing a-f) is rejected by parse_key everywhere.
        let upper_hex = lower_hex.to_ascii_uppercase();
        if upper_hex != lower_hex {
            prop_assert!(value_result(&upper_hex, &offer.value).is_none());
            prop_assert!(shared_key(&seed, "scope", &upper_hex).is_none());
            prop_assert!(sign_value(&builder_key(1), &upper_hex, &offer.value).is_none());
            let mut audit_ledger = TrustLedger::new();
            prop_assert!(audit_offer(&mut audit_ledger, &upper_hex, &offer.value, &offer).is_none());
            prop_assert_eq!(
                admit_offer(&pure_eligibility(), &bad_posture, &ledger, &seed, &upper_hex, &offer),
                SharedAdmission::Refuse(RefuseReason::BadKey)
            );
        }
    }

    /// Flipping either `output` or `next_snapshot` invalidates a trusted receipt
    /// so `admit_offer` returns `Reconstruct(NoTrustedReceipt)` instead of serving.
    #[test]
    fn prop_tampered_output_or_snapshot_forces_reconstruction(
        memo_key in hex_key_strategy(),
        output in prop::collection::vec(any::<u8>(), 1..=32),
        next_snapshot in prop::collection::vec(any::<u8>(), 1..=32),
        flip_idx_out in any::<usize>(),
        flip_idx_snap in any::<usize>(),
        seed in any::<[u8; 32]>(),
    ) {
        let builder = builder_key(7);
        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([builder.verifying_key().to_bytes()]),
            spot_check_per_mille: 0,
        };
        let original = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };
        let receipt = sign_value(&builder, &memo_key, &original)
            .ok_or_else(|| TestCaseError::fail("valid hex key should sign"))?;

        // Tampered output -> Reconstruct.
        let mut bad_output = output;
        let out_pos = flip_idx_out % bad_output.len();
        bad_output[out_pos] ^= 0x01;
        let offer_bad_out = SharedMemoOffer {
            value: MemoValue {
                output: bad_output,
                next_snapshot: next_snapshot.clone(),
            },
            receipts: vec![receipt.clone()],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &TrustLedger::new(),
                &seed,
                &memo_key,
                &offer_bad_out
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );

        // Tampered next_snapshot -> Reconstruct.
        let mut bad_snap = next_snapshot;
        let snap_pos = flip_idx_snap % bad_snap.len();
        bad_snap[snap_pos] ^= 0x01;
        let offer_bad_snap = SharedMemoOffer {
            value: MemoValue {
                output: original.output,
                next_snapshot: bad_snap,
            },
            receipts: vec![receipt],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &TrustLedger::new(),
                &seed,
                &memo_key,
                &offer_bad_snap
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    /// `shared_key` is deterministic, always emits valid 64-character lowercase hex,
    /// and separates distinct secrets, scopes, and memo keys.
    #[test]
    fn prop_shared_key_domain_separation_and_hex_validity(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        scope_a in "[a-z0-9_-]{1,16}",
        scope_b in "[a-z0-9_-]{1,16}",
        key_a in hex_key_strategy(),
        key_b in hex_key_strategy(),
    ) {
        let derived = shared_key(&secret_a, &scope_a, &key_a)
            .ok_or_else(|| TestCaseError::fail("valid hex key should partition"))?;
        prop_assert_eq!(derived.len(), 64);
        prop_assert!(derived.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(shared_key(&secret_a, &scope_a, &key_a), Some(derived.clone()));

        if secret_a != secret_b {
            prop_assert_ne!(shared_key(&secret_b, &scope_a, &key_a), Some(derived.clone()));
        }
        if scope_a != scope_b {
            prop_assert_ne!(shared_key(&secret_a, &scope_b, &key_a), Some(derived.clone()));
        }
        if key_a != key_b {
            prop_assert_ne!(shared_key(&secret_a, &scope_a, &key_b), Some(derived));
        }
    }

    /// Under a 2-of-2 `Quorum` posture, one receipt reconstructs, two distinct
    /// receipts serve, and `audit_offer` quarantines only the lying builder when
    /// one receipt matches truth and another disagrees.
    #[test]
    fn prop_quorum_admission_and_selective_quarantine(
        memo_key in hex_key_strategy(),
        truth_out in prop::collection::vec(any::<u8>(), 1..=24),
        lie_out in prop::collection::vec(any::<u8>(), 1..=24),
        snap in prop::collection::vec(any::<u8>(), 1..=24),
        seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(truth_out != lie_out);
        let b1 = builder_key(11);
        let b2 = builder_key(22);
        let vk1 = b1.verifying_key().to_bytes();
        let vk2 = b2.verifying_key().to_bytes();

        let quorum = VerificationPosture::Quorum {
            k: 2,
            builders: BTreeSet::from([vk1, vk2]),
        };

        let truth = MemoValue {
            output: truth_out,
            next_snapshot: snap.clone(),
        };
        let lie = MemoValue {
            output: lie_out,
            next_snapshot: snap,
        };

        let r1_truth = sign_value(&b1, &memo_key, &truth)
            .ok_or_else(|| TestCaseError::fail("b1 sign failed"))?;
        let r2_truth = sign_value(&b2, &memo_key, &truth)
            .ok_or_else(|| TestCaseError::fail("b2 sign failed"))?;
        let r2_lie = sign_value(&b2, &memo_key, &lie)
            .ok_or_else(|| TestCaseError::fail("b2 lie sign failed"))?;

        let ledger = TrustLedger::new();

        // Single receipt is insufficient for k=2 quorum.
        let one_receipt_offer = SharedMemoOffer {
            value: truth.clone(),
            receipts: vec![r1_truth.clone()],
        };
        prop_assert!(matches!(
            admit_offer(&pure_eligibility(), &quorum, &ledger, &seed, &memo_key, &one_receipt_offer),
            SharedAdmission::Reconstruct(_)
        ));

        // Two distinct honest receipts satisfy k=2 quorum.
        let two_receipt_offer = SharedMemoOffer {
            value: truth.clone(),
            receipts: vec![r1_truth.clone(), r2_truth],
        };
        match admit_offer(&pure_eligibility(), &quorum, &ledger, &seed, &memo_key, &two_receipt_offer) {
            SharedAdmission::Serve { vouched_by } => {
                let vouched_set: BTreeSet<[u8; 32]> = vouched_by.into_iter().collect();
                prop_assert_eq!(vouched_set, BTreeSet::from([vk1, vk2]));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Serve for 2-of-2 quorum, got {other:?}"
                )));
            }
        }

        // Auditing mixed receipts quarantines only b2 (the liar), leaving b1 trusted.
        let mut audit_ledger = TrustLedger::new();
        let mixed_offer = SharedMemoOffer {
            value: truth.clone(),
            receipts: vec![r1_truth, r2_lie],
        };
        let outcome = audit_offer(&mut audit_ledger, &memo_key, &truth, &mixed_offer)
            .ok_or_else(|| TestCaseError::fail("valid key should audit"))?;
        // Production: AuditOutcome.quarantined is Vec<FraudProof>
        // (crates/id-core/src/memo_trust.rs:292; FraudProof.receipt:256-262),
        // not Vec<BuilderKey> — compare the proofs' receipt builders.
        let quarantined_builders: Vec<[u8; 32]> = outcome
            .quarantined
            .iter()
            .map(|proof| proof.receipt.builder)
            .collect();
        prop_assert_eq!(quarantined_builders, vec![vk2]);
        prop_assert_eq!(outcome.confirmed, vec![vk1]);

        // After b2 is quarantined, 2-of-2 quorum can no longer serve even with two honest receipts.
        prop_assert!(matches!(
            admit_offer(&pure_eligibility(), &quorum, &audit_ledger, &seed, &memo_key, &two_receipt_offer),
            SharedAdmission::Reconstruct(_)
        ));
    }
}
