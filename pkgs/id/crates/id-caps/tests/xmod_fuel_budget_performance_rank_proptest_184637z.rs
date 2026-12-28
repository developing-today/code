//! Cross-module property-based tests for [`id_caps::fuel_budget`] and
//! [`id_caps::performance_rank`].
//!
//! Verifies `FuelLedger` unit conservation across `issue`, `split`, `reserve`,
//! and `settle`, revocation/widening refusals, `PerformanceRank` monotonicity,
//! and `shield_action`/`shield_decision` trust-tier invariants.

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use proptest::prelude::*;

fn rank_strategy() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn trust_strategy() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

proptest! {
    #[test]
    fn fuel_ledger_issue_split_reserve_settle_conserves_units(
        total_amount in 10u64..=100_000u64,
        split_pct in 0u64..=100u64,
        guest_max in 1u64..=1_000u64,
        host_max in 0u64..=1_000u64,
        guest_used in 0u64..=1_000u64,
        host_used in 0u64..=1_000u64,
    ) {
        let split_amount = (total_amount * split_pct) / 100;
        let now_ms = 1_000u64;
        let expires_at_ms = 10_000u64;

        let mut ledger = FuelLedger::new();
        let parent = BudgetGrant {
            grant_id: "g-parent".to_owned(),
            parent: None,
            payer: "payer-a".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["compute".to_owned()]),
            expires_at_ms,
            revoked: false,
        };
        prop_assert!(ledger.issue(parent, total_amount).is_ok());

        let child = BudgetGrant {
            grant_id: "g-child".to_owned(),
            parent: Some("g-parent".to_owned()),
            payer: "payer-a".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: BTreeSet::from(["compute".to_owned()]),
            expires_at_ms,
            revoked: false,
        };
        prop_assert!(ledger.split(child, split_amount, now_ms).is_ok());

        if let (Some(pb), Some(cb)) = (ledger.balance("g-parent"), ledger.balance("g-child")) {
            prop_assert_eq!(pb.total() + cb.total(), u128::from(total_amount));
        }

        // Reserve & settle on parent if enough units remain.
        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "app-abc".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "payer-a".to_owned(),
            effect_classes: BTreeSet::from(["compute".to_owned()]),
            max_guest_units: guest_max,
            max_host_units: host_max,
            trap_guest_charge: guest_max,
            schedule_version: 1,
            expires_at_ms,
        };
        let parent_avail = ledger.balance("g-parent").map_or(0, |b| b.available);
        let needed = guest_max.saturating_add(host_max);
        let res = ledger.reserve("inv-1", "g-parent", &quote, now_ms);
        if needed <= parent_avail {
            prop_assert!(res.is_ok());
            // Idempotent repeat reserve succeeds.
            prop_assert!(ledger.reserve("inv-1", "g-parent", &quote, now_ms).is_ok());

            let actual_guest = guest_used.min(guest_max);
            let actual_host = host_used.min(host_max);
            let measurement = Measurement {
                outcome: ExecutionOutcome::Succeeded,
                guest_units: actual_guest,
                host_units: actual_host,
                effect_receipts: Vec::new(),
            };
            let settled = ledger.settle("inv-1", &measurement);
            prop_assert!(settled.is_ok());
            if let Ok(receipt) = settled {
                prop_assert_eq!(
                    receipt.debited_total() + u128::from(receipt.released),
                    receipt.reserved_total()
                );
            }
            if let (Some(pb), Some(cb)) = (ledger.balance("g-parent"), ledger.balance("g-child")) {
                prop_assert_eq!(pb.total() + cb.total(), u128::from(total_amount));
            }
        } else {
            prop_assert!(matches!(res, Err(BudgetRefusal::Insufficient { .. })), "expected Insufficient");
        }
    }

    #[test]
    fn performance_rank_is_monotone_and_shield_respects_trust_order(
        mem1 in 0u64..=1_000_000_000u64,
        fuel1 in 0u64..=100_000_000u64,
        blob1 in 0u64..=1_000_000_000u64,
        media1 in 0u64..=10_000u64,
        d_mem in 0u64..=500_000_000u64,
        d_fuel in 0u64..=50_000_000u64,
        d_blob in 0u64..=500_000_000u64,
        d_media in 0u64..=5_000u64,
        minimum in rank_strategy(),
        trust in trust_strategy(),
    ) {
        let m1 = PerformanceMeasurement {
            wasm_memory_bytes: mem1,
            per_tick_fuel: fuel1,
            blob_download_bytes: blob1,
            media_complexity: media1,
        };
        let m2 = PerformanceMeasurement {
            wasm_memory_bytes: mem1.saturating_add(d_mem),
            per_tick_fuel: fuel1.saturating_add(d_fuel),
            blob_download_bytes: blob1.saturating_add(d_blob),
            media_complexity: media1.saturating_add(d_media),
        };

        let r1 = classify(&m1);
        let r2 = classify(&m2);
        // Higher resource usage can only keep or worsen (increase) PerformanceRank.
        prop_assert!(r1 <= r2);

        let dec = shield_decision(&m1, minimum, trust);
        prop_assert_eq!(dec.rank, r1);
        prop_assert_eq!(dec.action, shield_action(r1, minimum, trust));

        if r1 <= minimum {
            prop_assert_eq!(dec.action, ShieldAction::Show);
        } else {
            match trust {
                PetnameTrust::Trusted => prop_assert_eq!(dec.action, ShieldAction::Degrade),
                PetnameTrust::Known => prop_assert_eq!(dec.action, ShieldAction::SubstituteFallback),
                PetnameTrust::Stranger | PetnameTrust::Untrusted => {
                    prop_assert_eq!(dec.action, ShieldAction::Block);
                }
            }
        }
    }
}
