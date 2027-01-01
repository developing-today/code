//! Property-based tests for `id_worlds::world_memo_shared` hex key
//! validation, scope partitioning, admission posture enforcement, and
//! lying-builder quarantine.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{ReconstructReason, TrustLedger, VerificationPosture};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value, value_result,
};
use proptest::prelude::*;

fn hex64_lower() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn bad_hex_key() -> impl Strategy<Value = String> {
    prop_oneof![
        "[0-9a-f]{0,63}",
        "[0-9a-f]{65,80}",
        "[0-9A-F]{64}".prop_filter("must contain uppercase", |s| s
            .bytes()
            .any(|b| b.is_ascii_uppercase())),
        "[g-z]{64}",
    ]
}

fn pure_eligibility() -> MemoEligibility {
    MemoEligibility::new(true, Vec::<String>::new())
}

proptest! {
    #[test]
    fn shared_key_is_deterministic_and_rejects_bad_keys(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        scope_a in "[a-z0-9_/-]{1,24}",
        scope_b in "[a-z0-9_/-]{1,24}",
        key in hex64_lower(),
        bad_key in bad_hex_key(),
    ) {
        let Some(part_1) = shared_key(&secret_a, &scope_a, &key) else {
            return Err(TestCaseError::fail("valid hex64 key rejected by shared_key"));
        };
        let Some(part_2) = shared_key(&secret_a, &scope_a, &key) else {
            return Err(TestCaseError::fail("second shared_key call failed"));
        };
        prop_assert_eq!(&part_1, &part_2);
        prop_assert_eq!(part_1.len(), 64);
        prop_assert!(part_1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        if secret_a != secret_b || scope_a != scope_b {
            let Some(other) = shared_key(&secret_b, &scope_b, &key) else {
                return Err(TestCaseError::fail("other shared_key call failed"));
            };
            prop_assert_ne!(part_1, other);
        }

        let dummy_val = MemoValue {
            output: vec![1, 2, 3],
            next_snapshot: vec![4, 5, 6],
        };
        let builder = SigningKey::from_bytes(&secret_a);
        prop_assert!(shared_key(&secret_a, &scope_a, &bad_key).is_none());
        prop_assert!(value_result(&bad_key, &dummy_val).is_none());
        prop_assert!(sign_value(&builder, &bad_key, &dummy_val).is_none());

        let mut ledger = TrustLedger::default();
        let offer = SharedMemoOffer {
            value: dummy_val.clone(),
            receipts: Vec::new(),
        };
        prop_assert!(audit_offer(&mut ledger, &bad_key, &dummy_val, &offer).is_none());
    }

    #[test]
    fn admit_offer_refuses_ineligible_and_bad_keys(
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        key in hex64_lower(),
        bad_key in bad_hex_key(),
        grant_name in "[a-z]{2,12}",
    ) {
        let builder = SigningKey::from_bytes(&builder_seed);
        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([builder.verifying_key().to_bytes()]),
            spot_check_per_mille: 0,
        };
        let ledger = TrustLedger::default();
        let offer = SharedMemoOffer {
            value: MemoValue {
                output: b"out".to_vec(),
                next_snapshot: b"snap".to_vec(),
            },
            receipts: Vec::new(),
        };

        let impure = MemoEligibility::new(false, Vec::<String>::new());
        prop_assert_eq!(
            admit_offer(&impure, &posture, &ledger, &audit_seed, &key, &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );

        let granted = MemoEligibility::new(true, vec![grant_name]);
        prop_assert_eq!(
            admit_offer(&granted, &posture, &ledger, &audit_seed, &key, &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );

        let eligible = pure_eligibility();
        prop_assert_eq!(
            admit_offer(&eligible, &posture, &ledger, &audit_seed, &bad_key, &offer),
            SharedAdmission::Refuse(RefuseReason::BadKey)
        );
    }

    #[test]
    fn admit_offer_serves_signed_trusted_value_and_rejects_tampered_bytes(
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        key in hex64_lower(),
        output in prop::collection::vec(any::<u8>(), 1..64),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let builder = SigningKey::from_bytes(&builder_seed);
        let builder_pk = builder.verifying_key().to_bytes();
        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([builder_pk]),
            spot_check_per_mille: 0,
        };
        let ledger = TrustLedger::default();
        let eligible = pure_eligibility();
        let val = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };

        let Some(receipt) = sign_value(&builder, &key, &val) else {
            return Err(TestCaseError::fail("sign_value returned None on valid key"));
        };
        let valid_offer = SharedMemoOffer {
            value: val,
            receipts: vec![receipt.clone()],
        };

        match admit_offer(&eligible, &posture, &ledger, &audit_seed, &key, &valid_offer) {
            SharedAdmission::Serve { vouched_by } => {
                prop_assert!(vouched_by.contains(&builder_pk));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Serve for trusted signed offer, got {other:?}"
                )));
            }
        }

        // Flipping first byte of output invalidates the receipt match
        let mut tampered_output = output;
        if let Some(first) = tampered_output.first_mut() {
            *first ^= 0xff;
        }
        let tampered_offer = SharedMemoOffer {
            value: MemoValue {
                output: tampered_output,
                next_snapshot,
            },
            receipts: vec![receipt],
        };
        prop_assert_eq!(
            admit_offer(&eligible, &posture, &ledger, &audit_seed, &key, &tampered_offer),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    #[test]
    fn audit_offer_quarantines_builder_after_mismatched_recomputation(
        builder_seed in any::<[u8; 32]>(),
        audit_seed in any::<[u8; 32]>(),
        key in hex64_lower(),
        claimed_out in prop::collection::vec(any::<u8>(), 1..32),
        snap in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let builder = SigningKey::from_bytes(&builder_seed);
        let builder_pk = builder.verifying_key().to_bytes();
        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([builder_pk]),
            spot_check_per_mille: 0,
        };
        let mut ledger = TrustLedger::default();
        let eligible = pure_eligibility();

        let claimed_val = MemoValue {
            output: claimed_out.clone(),
            next_snapshot: snap.clone(),
        };
        let Some(bad_receipt) = sign_value(&builder, &key, &claimed_val) else {
            return Err(TestCaseError::fail("sign_value returned None"));
        };
        let bad_offer = SharedMemoOffer {
            value: claimed_val,
            receipts: vec![bad_receipt],
        };

        let mut true_out = claimed_out;
        if let Some(first) = true_out.first_mut() {
            *first ^= 0x55;
        }
        let recomputed = MemoValue {
            output: true_out,
            next_snapshot: snap,
        };

        let Some(_outcome) = audit_offer(&mut ledger, &key, &recomputed, &bad_offer) else {
            return Err(TestCaseError::fail("audit_offer returned None on valid key"));
        };

        // Even if the quarantined builder now signs the true value, it must not be served
        let Some(new_receipt) = sign_value(&builder, &key, &recomputed) else {
            return Err(TestCaseError::fail("second sign_value returned None"));
        };
        let follow_up_offer = SharedMemoOffer {
            value: recomputed,
            receipts: vec![new_receipt],
        };
        prop_assert!(matches!(
            admit_offer(&eligible, &posture, &ledger, &audit_seed, &key, &follow_up_offer),
            SharedAdmission::Reconstruct(_)
        ));
    }
}
