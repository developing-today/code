//! Property-based tests for `world::spill_controller`
//! (`SignedCursorAuthenticator`, `AuthenticatedReplayCursor`, `sign_cursor_proof`)
//! and `compile_credits` (`CompileResult`, `CreditLedger`).
//!
//! Refs #20785.

use ed25519_dalek::SigningKey;
use id_worlds::compile_credits::{
    Admission, BucketLimits, CompileResult, CreditLedger, DAY_SECS,
};
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SignedCursorAuthenticator, SpillDispatchRefusal, sign_cursor_proof,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn signed_cursor_authenticates_exact_triple_and_rejects_mismatches(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        epoch in 1_u64..100_000,
        pos in 0_u64..100_000,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let mut auth = SignedCursorAuthenticator::new();
        prop_assert!(auth.is_empty());
        prop_assert_eq!(auth.pinned_count(), 0);

        let proof = sign_cursor_proof(&key_a, "spill-eu", epoch, pos);
        prop_assert_eq!(proof.len(), 64);

        // Unpinned holder must refuse.
        let unpinned = AuthenticatedReplayCursor::authenticate(&auth, "spill-eu", epoch, pos, &proof);
        prop_assert!(matches!(unpinned, Err(SpillDispatchRefusal::UnauthenticatedCursor { .. })), "expected SpillDispatchRefusal::UnauthenticatedCursor");

        // Pin key_a -> exact triple authenticates.
        auth.pin("spill-eu", key_a.verifying_key());
        prop_assert!(auth.is_pinned("spill-eu"));
        prop_assert_eq!(auth.pinned_count(), 1);

        let Ok(cursor) = AuthenticatedReplayCursor::authenticate(&auth, "spill-eu", epoch, pos, &proof) else {
            return Err(TestCaseError::fail("exact pinned cursor triple must authenticate"));
        };
        prop_assert_eq!(cursor.holder(), "spill-eu");
        prop_assert_eq!(cursor.epoch(), epoch);
        prop_assert_eq!(cursor.replayed_position(), pos);

        // Proof must not transfer to another epoch, position, holder, or signer.
        prop_assert!(AuthenticatedReplayCursor::authenticate(&auth, "spill-eu", epoch + 1, pos, &proof).is_err());
        prop_assert!(AuthenticatedReplayCursor::authenticate(&auth, "spill-eu", epoch, pos + 1, &proof).is_err());
        prop_assert!(AuthenticatedReplayCursor::authenticate(&auth, "spill-us", epoch, pos, &proof).is_err());

        let wrong_sig = sign_cursor_proof(&key_b, "spill-eu", epoch, pos);
        prop_assert!(AuthenticatedReplayCursor::authenticate(&auth, "spill-eu", epoch, pos, &wrong_sig).is_err());

        // Truncated proof must refuse.
        prop_assert!(AuthenticatedReplayCursor::authenticate(&auth, "spill-eu", epoch, pos, &proof[..32]).is_err());

        // Unpinning revokes future authentication.
        let removed = auth.unpin("spill-eu");
        prop_assert_eq!(removed, Some(key_a.verifying_key()));
        prop_assert!(auth.is_empty());
        prop_assert!(AuthenticatedReplayCursor::authenticate(&auth, "spill-eu", epoch, pos, &proof).is_err());
    }

    #[test]
    fn compile_result_credits_pricing_invariants(cpu_ms in 0_u64..10_000_000) {
        prop_assert_eq!(CompileResult::CacheHit.credits(), 0);
        let succ = CompileResult::Succeeded { cpu_ms }.credits();
        let fail = CompileResult::Failed { cpu_ms }.credits();
        prop_assert_eq!(succ, cpu_ms.div_ceil(1000));
        prop_assert!(fail >= 1);
        if cpu_ms > 0 {
            prop_assert!(fail <= succ);
        }
    }

    #[test]
    fn credit_ledger_enforces_bucket_refill_overrun_debt_and_admin_exemption(
        burst in 10_u64..500,
        refill_per_day in 10_u64..1_000,
        now in 100_000_u64..1_000_000,
        cpu_ms in 1_000_u64..600_000,
    ) {
        let mut ledger = CreditLedger::new();
        // Unconfigured non-admin author waits indefinitely.
        prop_assert_eq!(ledger.balance_milli("alice", now), None);
        prop_assert_eq!(ledger.admit("alice", 1, now), Admission::WhenFull(u64::MAX));

        // Admin is always admitted immediately and never debited.
        ledger.set_admin("ops");
        prop_assert_eq!(ledger.admit("ops", burst + 100, now), Admission::Now);
        let admin_charge = ledger.charge("ops", CompileResult::Succeeded { cpu_ms }, now);
        prop_assert!(!admin_charge.debited);
        prop_assert_eq!(admin_charge.credits, cpu_ms.div_ceil(1000));

        // Regular author starts full at `burst * 1000` milli-credits.
        let limits = BucketLimits { burst, refill_per_day };
        ledger.set_limits("alice", limits, now);
        prop_assert_eq!(ledger.balance_milli("alice", now), Some(i128::from(burst) * 1000));
        prop_assert_eq!(ledger.admit("alice", burst, now), Admission::Now);
        prop_assert_eq!(ledger.admit("alice", burst + 1, now), Admission::WhenFull(now));

        // Charging debits exact credits * 1000 milli-credits; overruns go negative.
        let charge = ledger.charge("alice", CompileResult::Succeeded { cpu_ms }, now);
        prop_assert!(charge.debited);
        let expected_bal = i128::from(burst) * 1000 - i128::from(charge.credits) * 1000;
        prop_assert_eq!(charge.balance_milli, expected_bal);
        prop_assert_eq!(ledger.balance_milli("alice", now), Some(expected_bal));

        // Whenever admit returns At(t), balance at t must cover the estimate.
        let est = burst.min(5);
        match ledger.admit("alice", est, now) {
            Admission::Now => {
                let Some(bal) = ledger.balance_milli("alice", now) else {
                    return Err(TestCaseError::fail("bucket missing"));
                };
                prop_assert!(bal >= i128::from(est) * 1000);
            }
            Admission::At(at) => {
                prop_assert!(at > now);
                let Some(bal_at) = ledger.balance_milli("alice", at) else {
                    return Err(TestCaseError::fail("bucket missing at refill time"));
                };
                prop_assert!(bal_at >= i128::from(est) * 1000);
                // One second earlier must be strictly below the estimate (unless saturated).
                let Some(bal_prev) = ledger.balance_milli("alice", at - 1) else {
                    return Err(TestCaseError::fail("bucket missing before refill time"));
                };
                prop_assert!(bal_prev < i128::from(est) * 1000);
            }
            Admission::WhenFull(_) => {
                return Err(TestCaseError::fail("estimate <= burst with positive refill should not return WhenFull"));
            }
        }

        // Balance never exceeds burst * 1000 even after many days.
        let far_future = now.saturating_add(DAY_SECS.saturating_mul(100));
        prop_assert_eq!(
            ledger.balance_milli("alice", far_future),
            Some(i128::from(burst) * 1000)
        );
    }
}
