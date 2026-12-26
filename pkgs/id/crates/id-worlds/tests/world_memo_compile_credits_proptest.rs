//! Property-based tests for `world_memo_shared` and `compile_credits` (#20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::memo_trust::{ReconstructReason, TrustLedger, VerificationPosture};
use id_worlds::compile_credits::{
    Admission, BucketLimits, CompileResult, CreditLedger, DAY_SECS,
};
use id_worlds::world_memo::{MemoEligibility, MemoValue};
use id_worlds::world_memo_shared::{
    RefuseReason, SharedAdmission, SharedMemoOffer, admit_offer, audit_offer, shared_key,
    sign_value, value_result,
};
use proptest::prelude::*;

fn builder_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_key_from_byte(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn pure_eligibility() -> MemoEligibility {
    MemoEligibility::new(true, Vec::<String>::new())
}

fn trusted_posture(builder: &SigningKey) -> VerificationPosture {
    VerificationPosture::TrustedBuilder {
        builders: BTreeSet::from([builder.verifying_key().to_bytes()]),
        spot_check_per_mille: 0,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_shared_key_determinism_and_scope_isolation(
        secret_a in any::<[u8; 32]>(),
        secret_b in any::<[u8; 32]>(),
        scope_a in "[a-z0-9-]{1,16}",
        scope_b in "[a-z0-9-]{1,16}",
        key_byte in any::<u8>(),
    ) {
        let memo_key = hex_key_from_byte(key_byte);
        let k1 = shared_key(&secret_a, &scope_a, &memo_key).expect("valid hex key partitions");
        let k2 = shared_key(&secret_a, &scope_a, &memo_key).expect("deterministic partition");
        prop_assert_eq!(&k1, &k2);
        prop_assert_eq!(k1.len(), 64);
        prop_assert!(k1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        if scope_a != scope_b {
            let k_other_scope = shared_key(&secret_a, &scope_b, &memo_key).expect("other scope");
            prop_assert_ne!(&k1, &k_other_scope);
        }
        if secret_a != secret_b {
            let k_other_secret = shared_key(&secret_b, &scope_a, &memo_key).expect("other secret");
            prop_assert_ne!(&k1, &k_other_secret);
        }

        // Invalid keys (wrong length or uppercase) must return None.
        prop_assert!(shared_key(&secret_a, &scope_a, "deadbeef").is_none());
        prop_assert!(shared_key(&secret_a, &scope_a, &memo_key.to_uppercase()).is_none() || memo_key.bytes().all(|b| b.is_ascii_digit()));
    }

    #[test]
    fn prop_admit_offer_serves_trusted_and_rejects_swapped_or_ineligible(
        output in prop::collection::vec(any::<u8>(), 1..=64),
        snapshot in prop::collection::vec(any::<u8>(), 0..=64),
        builder_seed in 1u8..=200,
        key_byte in any::<u8>(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let memo_key = hex_key_from_byte(key_byte);
        let builder = builder_key(builder_seed);
        let posture = trusted_posture(&builder);
        let ledger = TrustLedger::new();
        let val = MemoValue {
            output: output.clone(),
            next_snapshot: snapshot.clone(),
        };

        let receipt = sign_value(&builder, &memo_key, &val).expect("sign valid value");
        let offer = SharedMemoOffer {
            value: val.clone(),
            receipts: vec![receipt.clone()],
        };

        let admitted = admit_offer(&pure_eligibility(), &posture, &ledger, &audit_seed, &memo_key, &offer);
        prop_assert_eq!(
            admitted,
            SharedAdmission::Serve {
                vouched_by: vec![builder.verifying_key().to_bytes()],
            }
        );

        // Swapping a byte in offered output invalidates receipt match -> Reconstruct.
        let mut swapped_out = output;
        swapped_out[0] ^= 0xff;
        let swapped = SharedMemoOffer {
            value: MemoValue {
                output: swapped_out,
                next_snapshot: snapshot,
            },
            receipts: vec![receipt],
        };
        let swapped_decision = admit_offer(&pure_eligibility(), &posture, &ledger, &audit_seed, &memo_key, &swapped);
        prop_assert_eq!(
            swapped_decision,
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );

        // Ineligible function (impure or holding a grant) is refused outright.
        let impure = MemoEligibility::new(false, Vec::<String>::new());
        prop_assert_eq!(
            admit_offer(&impure, &posture, &ledger, &audit_seed, &memo_key, &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );
        let granted = MemoEligibility::new(true, vec!["net.fetch".to_owned()]);
        prop_assert_eq!(
            admit_offer(&granted, &posture, &ledger, &audit_seed, &memo_key, &offer),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );

        // Bad key is refused outright.
        prop_assert_eq!(
            admit_offer(&pure_eligibility(), &posture, &ledger, &audit_seed, "not-a-digest", &offer),
            SharedAdmission::Refuse(RefuseReason::BadKey)
        );
        prop_assert!(value_result("not-a-digest", &val).is_none());
    }

    #[test]
    fn prop_audit_offer_quarantines_builder_that_signed_wrong_result(
        output in prop::collection::vec(any::<u8>(), 1..=32),
        builder_seed in 1u8..=200,
        key_byte in any::<u8>(),
        audit_seed in any::<[u8; 32]>(),
    ) {
        let memo_key = hex_key_from_byte(key_byte);
        let builder = builder_key(builder_seed);
        let posture = trusted_posture(&builder);
        let mut ledger = TrustLedger::new();

        let offered_val = MemoValue {
            output: output.clone(),
            next_snapshot: b"snap-a".to_vec(),
        };
        let mut recomputed_out = output;
        recomputed_out[0] ^= 0x55;
        let recomputed_val = MemoValue {
            output: recomputed_out,
            next_snapshot: b"snap-a".to_vec(),
        };

        let receipt = sign_value(&builder, &memo_key, &offered_val).expect("sign offered");
        let offer = SharedMemoOffer {
            value: offered_val,
            receipts: vec![receipt],
        };

        let outcome = audit_offer(&mut ledger, &memo_key, &recomputed_val, &offer);
        prop_assert!(outcome.is_some());

        // After quarantine, the same builder's offer must no longer be served.
        let after = admit_offer(&pure_eligibility(), &posture, &ledger, &audit_seed, &memo_key, &offer);
        prop_assert!(matches!(after, SharedAdmission::Reconstruct(_)));
    }

    #[test]
    fn prop_compile_result_pricing_invariants(cpu_ms in 0u64..=10_000_000) {
        prop_assert_eq!(CompileResult::CacheHit.credits(), 0);
        let succ = CompileResult::Succeeded { cpu_ms }.credits();
        let fail = CompileResult::Failed { cpu_ms }.credits();
        prop_assert_eq!(succ, cpu_ms.div_ceil(1000));
        prop_assert_eq!(fail, cpu_ms.div_ceil(4000).max(1));
        prop_assert!(fail >= 1);
        prop_assert!(fail <= succ.max(1));
    }

    #[test]
    fn prop_bucket_admit_charge_and_refill_invariants(
        burst in 1u64..=500,
        refill_per_day in 1u64..=864_000,
        charge_cpu_ms in 0u64..=800_000,
        estimate in 0u64..=700,
        t0 in 0u64..=100_000,
    ) {
        let mut ledger = CreditLedger::new();
        let limits = BucketLimits {
            burst,
            refill_per_day,
        };
        ledger.set_limits("alice", limits, t0);
        prop_assert_eq!(ledger.balance_milli("alice", t0), Some(i128::from(burst) * 1000));

        // Charge measured compile cost.
        let result = CompileResult::Succeeded { cpu_ms: charge_cpu_ms };
        let charge = ledger.charge("alice", result, t0);
        prop_assert!(charge.debited);
        prop_assert_eq!(charge.credits, result.credits());
        prop_assert_eq!(
            charge.balance_milli,
            i128::from(burst) * 1000 - i128::from(result.credits()) * 1000
        );

        // Cache hit costs zero and never lowers balance.
        let hit = ledger.charge("alice", CompileResult::CacheHit, t0);
        prop_assert_eq!(hit.credits, 0);
        prop_assert_eq!(hit.balance_milli, charge.balance_milli);

        // Refill never exceeds burst capacity even after many days.
        let far_future = t0.saturating_add(DAY_SECS.saturating_mul(100));
        prop_assert!(
            ledger.balance_milli("alice", far_future).unwrap() <= i128::from(burst) * 1000
        );

        // Admission consistency check.
        match ledger.admit("alice", estimate, t0) {
            Admission::Now => {
                prop_assert!(estimate <= burst);
                prop_assert!(
                    ledger.balance_milli("alice", t0).unwrap() >= i128::from(estimate) * 1000
                );
            }
            Admission::At(at) => {
                prop_assert!(estimate <= burst);
                prop_assert!(at > t0);
                prop_assert_eq!(ledger.admit("alice", estimate, at), Admission::Now);
                prop_assert!(
                    ledger.balance_milli("alice", at - 1).unwrap() < i128::from(estimate) * 1000
                );
            }
            Admission::WhenFull(at_full) => {
                prop_assert!(estimate > burst);
                if at_full < u64::MAX {
                    prop_assert_eq!(
                        ledger.balance_milli("alice", at_full),
                        Some(i128::from(burst) * 1000)
                    );
                }
            }
        }
    }

    #[test]
    fn prop_admin_metered_never_debited_or_delayed(
        estimate in 0u64..=1_000_000,
        cpu_ms in 0u64..=1_000_000,
        now in 0u64..=1_000_000,
        failed in any::<bool>(),
    ) {
        let mut ledger = CreditLedger::new();
        ledger.set_admin("ops");
        prop_assert_eq!(ledger.admit("ops", estimate, now), Admission::Now);

        let result = if failed {
            CompileResult::Failed { cpu_ms }
        } else {
            CompileResult::Succeeded { cpu_ms }
        };
        let charge = ledger.charge("ops", result, now);
        prop_assert_eq!(charge.author, "ops");
        prop_assert_eq!(charge.credits, result.credits());
        prop_assert!(!charge.debited);
        prop_assert_eq!(charge.balance_milli, 0);
    }
}
