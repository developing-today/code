//! Property-based tests for `abuse_terms` and `fuel_budget` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-28T00:57:16Z / 2026-12-27T18:57:16-06:00
//! - Seed: Gemini|2026-12-28T00:57:16Z|2026-12-27T18:57:16-06:00
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn abuse_terms_validation_boundaries_and_bucket_projection(
        window in 1u32..=MAX_WINDOW_SECS,
        extra_burst in 0u32..=1_000u32,
    ) {
        let burst = window.saturating_add(extra_burst).min(MAX_BURST);
        let rate = RateTerms::new(burst, window);
        prop_assert!(rate.validate().is_ok());

        let limits = rate.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window));
        prop_assert!(limits.frames_per_sec >= 1);
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        let terms = AbuseTerms { chat: rate };
        prop_assert!(terms.validate().is_ok());
        let policy = terms.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);

        // Zero burst, zero window, over-bound, and burst < window all fail closed.
        prop_assert!(RateTerms::new(0, window).validate().is_err());
        prop_assert!(RateTerms::new(burst, 0).validate().is_err());
        prop_assert!(RateTerms::new(MAX_BURST + 1, window).validate().is_err());
        prop_assert!(RateTerms::new(burst, MAX_WINDOW_SECS + 1).validate().is_err());
        if window > 1 {
            prop_assert!(RateTerms::new(window - 1, window).validate().is_err());
        }
    }

    #[test]
    fn fuel_ledger_conservation_idempotence_and_over_reserve_refusal(
        initial_budget in 1_000u64..=100_000u64,
        max_guest in 1u64..=400u64,
        max_host in 0u64..=400u64,
        used_guest_pct in 0u64..=100u64,
        used_host_pct in 0u64..=100u64,
        outcome_idx in 0u8..=2u8,
        now_ms in 1_000u64..=1_000_000u64,
    ) {
        let mut ledger = FuelLedger::new();
        let classes = BTreeSet::from(["kv.read".to_owned()]);
        let grant = BudgetGrant {
            grant_id: "g-root".to_owned(),
            parent: None,
            payer: "acct-1".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: classes.clone(),
            expires_at_ms: now_ms + 60_000,
            revoked: false,
        };
        ledger
            .issue(grant.clone(), initial_budget)
            .map_err(|e| TestCaseError::fail(format!("issue failed: {e:?}")))?;
        prop_assert_eq!(
            ledger.issue(grant, initial_budget),
            Err(BudgetRefusal::DuplicateGrant("g-root".to_owned()))
        );

        let trap_charge = max_guest / 2;
        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "blake3:app".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "acct-1".to_owned(),
            effect_classes: classes,
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: trap_charge,
            schedule_version: 1,
            expires_at_ms: now_ms + 30_000,
        };

        // Reserve is idempotent for identical (invocation_id, grant_id, quote).
        ledger
            .reserve("inv-1", "g-root", &quote, now_ms)
            .map_err(|e| TestCaseError::fail(format!("reserve failed: {e:?}")))?;
        ledger
            .reserve("inv-1", "g-root", &quote, now_ms)
            .map_err(|e| TestCaseError::fail(format!("idempotent reserve failed: {e:?}")))?;
        prop_assert!(ledger.has_open_reservation("inv-1"));

        let mid = ledger
            .balance("g-root")
            .ok_or_else(|| TestCaseError::fail("missing balance after reserve"))?;
        prop_assert_eq!(mid.total(), u128::from(initial_budget));
        prop_assert_eq!(mid.reserved, max_guest + max_host);

        let outcome = match outcome_idx {
            0 => ExecutionOutcome::Succeeded,
            1 => ExecutionOutcome::Trapped,
            _ => ExecutionOutcome::NotStarted,
        };
        let used_guest = (max_guest * used_guest_pct) / 100;
        let used_host = (max_host * used_host_pct) / 100;

        // Over-reserve measurement fails closed without mutating ledger.
        let over_measurement = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: max_guest + 1,
            host_units: used_host,
            effect_receipts: Vec::new(),
        };
        prop_assert_eq!(
            ledger.settle("inv-1", &over_measurement),
            Err(BudgetRefusal::OverReserve)
        );

        let measurement = Measurement {
            outcome,
            guest_units: used_guest,
            host_units: used_host,
            effect_receipts: Vec::new(),
        };
        let receipt = ledger
            .settle("inv-1", &measurement)
            .map_err(|e| TestCaseError::fail(format!("settle failed: {e:?}")))?;
        // Repeat settle with identical measurement is idempotent.
        let receipt2 = ledger
            .settle("inv-1", &measurement)
            .map_err(|e| TestCaseError::fail(format!("idempotent settle failed: {e:?}")))?;
        prop_assert_eq!(&receipt, &receipt2);

        prop_assert_eq!(
            receipt.debited_total() + u128::from(receipt.released),
            receipt.reserved_total()
        );

        let after = ledger
            .balance("g-root")
            .ok_or_else(|| TestCaseError::fail("missing balance after settle"))?;
        prop_assert_eq!(after.reserved, 0);
        prop_assert_eq!(after.total(), u128::from(initial_budget));
        prop_assert_eq!(u128::from(after.consumed), receipt.debited_total());
    }
}
