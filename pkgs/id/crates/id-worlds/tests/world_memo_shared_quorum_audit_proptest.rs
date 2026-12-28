//! Complementary property-based tests for `id_worlds::world_memo_shared`
//! covering Quorum builder-deduplication boundaries, selective quarantine of
//! lying builders during `audit_offer`, `BadKey` vs `BadPosture` refusal
//! precedence, and chained `shared_key` re-partitioning (Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{ReconstructReason, TrustLedger, VerificationPosture};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value, value_result,
};
use proptest::prelude::*;

fn to_lower_hex(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn builder_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pure_eligibility() -> MemoEligibility {
    MemoEligibility::new(true, Vec::<String>::new())
}

fn arb_memo_value() -> impl Strategy<Value = MemoValue> {
    (
        prop::collection::vec(any::<u8>(), 0..=64),
        prop::collection::vec(any::<u8>(), 0..=64),
    )
        .prop_map(|(output, next_snapshot)| MemoValue {
            output,
            next_snapshot,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A `Quorum { k: 2, .. }` posture refuses duplicate receipts from a single
    /// trusted builder and refuses a mix of 1 trusted + 1 untrusted builder,
    /// serving only once 2 distinct trusted builders vouch for the exact bytes.
    #[test]
    fn quorum_threshold_requires_distinct_trusted_builders(
        key_bytes in any::<[u8; 32]>(),
        value in arb_memo_value(),
        audit_seed in any::<[u8; 32]>(),
        dup_count in 1usize..=4usize,
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let b1 = builder_key(11);
        let b2 = builder_key(22);
        let b3 = builder_key(33);
        let untrusted = builder_key(99);

        let vk1 = b1.verifying_key().to_bytes();
        let vk2 = b2.verifying_key().to_bytes();
        let vk3 = b3.verifying_key().to_bytes();

        let posture = VerificationPosture::Quorum {
            k: 2,
            builders: BTreeSet::from([vk1, vk2, vk3]),
        };

        let r1 = sign_value(&b1, &key_hex, &value)
            .ok_or_else(|| TestCaseError::fail("valid key must sign r1"))?;
        let r2 = sign_value(&b2, &key_hex, &value)
            .ok_or_else(|| TestCaseError::fail("valid key must sign r2"))?;
        let r_untrusted = sign_value(&untrusted, &key_hex, &value)
            .ok_or_else(|| TestCaseError::fail("valid key must sign untrusted"))?;

        // Duplicate receipts from one builder never satisfy k = 2.
        let dup_offer = SharedMemoOffer {
            value: value.clone(),
            receipts: vec![r1.clone(); dup_count],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &TrustLedger::new(),
                &audit_seed,
                &key_hex,
                &dup_offer
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );

        // One trusted + one untrusted builder never satisfy k = 2.
        let mixed_untrusted = SharedMemoOffer {
            value: value.clone(),
            receipts: vec![r1.clone(), r_untrusted],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &TrustLedger::new(),
                &audit_seed,
                &key_hex,
                &mixed_untrusted
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );

        // Two distinct trusted builders satisfy k = 2 and return both keys.
        let quorum_offer = SharedMemoOffer {
            value,
            receipts: vec![r1, r2],
        };
        let decision = admit_offer(
            &pure_eligibility(),
            &posture,
            &TrustLedger::new(),
            &audit_seed,
            &key_hex,
            &quorum_offer,
        );
        match decision {
            SharedAdmission::Serve { vouched_by } => {
                prop_assert_eq!(vouched_by.len(), 2);
                prop_assert!(vouched_by.contains(&vk1));
                prop_assert!(vouched_by.contains(&vk2));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Serve for valid 2-of-3 quorum, got {other:?}"
                )));
            }
        }
    }

    /// `audit_offer` quarantines only the lying builder while leaving honest
    /// builders unquarantined and eligible to serve subsequent offers.
    #[test]
    fn audit_offer_quarantines_only_lying_builders(
        key_bytes in any::<[u8; 32]>(),
        truth in arb_memo_value(),
        extra in any::<u8>(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let mut lie = truth.clone();
        lie.output.push(extra);

        let honest_sk = builder_key(41);
        let liar_sk = builder_key(42);
        let honest_vk = honest_sk.verifying_key().to_bytes();
        let liar_vk = liar_sk.verifying_key().to_bytes();

        let honest_receipt = sign_value(&honest_sk, &key_hex, &truth)
            .ok_or_else(|| TestCaseError::fail("honest receipt must sign"))?;
        let liar_receipt = sign_value(&liar_sk, &key_hex, &lie)
            .ok_or_else(|| TestCaseError::fail("liar receipt must sign"))?;

        let mixed_offer = SharedMemoOffer {
            value: lie.clone(),
            receipts: vec![honest_receipt.clone(), liar_receipt.clone()],
        };
        let mut ledger = TrustLedger::new();
        let outcome = audit_offer(&mut ledger, &key_hex, &truth, &mixed_offer)
            .ok_or_else(|| TestCaseError::fail("valid key must audit"))?;

        prop_assert!(outcome
            .quarantined
            .iter()
            .any(|proof| proof.receipt.builder == liar_vk));
        prop_assert!(!outcome
            .quarantined
            .iter()
            .any(|proof| proof.receipt.builder == honest_vk));

        let posture = VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([honest_vk, liar_vk]),
            spot_check_per_mille: 0,
        };

        // Liar is now quarantined and cannot serve even for its own signed bytes.
        let liar_only = SharedMemoOffer {
            value: lie,
            receipts: vec![liar_receipt],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &ledger,
                &audit_seed,
                &key_hex,
                &liar_only
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );

        // Honest builder still serves cleanly.
        let honest_only = SharedMemoOffer {
            value: truth,
            receipts: vec![honest_receipt],
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &posture,
                &ledger,
                &audit_seed,
                &key_hex,
                &honest_only
            ),
            SharedAdmission::Serve {
                vouched_by: vec![honest_vk],
            }
        );
    }

    /// For an eligible function, `BadKey` refusal strictly precedes
    /// `BadPosture` refusal when both the memo key and posture are invalid.
    #[test]
    fn bad_key_refusal_precedes_bad_posture_for_eligible_function(
        bad_key in "[g-z]{1,20}",
        value in arb_memo_value(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let broken_posture = VerificationPosture::Quorum {
            k: 0,
            builders: BTreeSet::new(),
        };
        let offer = SharedMemoOffer {
            value,
            receipts: Vec::new(),
        };
        prop_assert_eq!(
            admit_offer(
                &pure_eligibility(),
                &broken_posture,
                &TrustLedger::new(),
                &audit_seed,
                &bad_key,
                &offer
            ),
            SharedAdmission::Refuse(RefuseReason::BadKey)
        );
    }

    /// Partitioned keys produced by `shared_key` are valid lowercase 64-hex
    /// digests that can be fed directly into `value_result` and nested
    /// `shared_key` calls without error.
    #[test]
    fn shared_key_output_is_valid_digest_for_value_result_and_repartition(
        key_bytes in any::<[u8; 32]>(),
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        scope_a in "[a-z0-9_-]{1,16}",
        scope_b in "[a-z0-9_-]{1,16}",
        value in arb_memo_value(),
    ) {
        let key_hex = to_lower_hex(&key_bytes);
        let derived = shared_key(&secret_a, &scope_a, &key_hex)
            .ok_or_else(|| TestCaseError::fail("shared_key must succeed on valid hex"))?;
        prop_assert!(value_result(&derived, &value).is_some());
        let nested = shared_key(&secret_b, &scope_b, &derived)
            .ok_or_else(|| TestCaseError::fail("nested shared_key must succeed"))?;
        prop_assert_eq!(nested.len(), 64);
        prop_assert_ne!(&nested, &derived);
    }
}
