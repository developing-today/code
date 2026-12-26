//! Cross-module property-based tests for `fuel_budget` and `abuse_terms`
//! (`20261225-051302z`, Refs #4403, Refs #25105).
//!
//! Run telemetry:
//! - Active model: Gemini (the runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-25T05:13:02Z`
//! - Timestamp (`America/Chicago`): `2026-12-24T23:13:02-06:00`
//! - Randomization seed: `Gemini|2026-12-25T05:13:02Z|2026-12-24T23:13:02-06:00`

use std::collections::BTreeSet;

use id_caps::abuse_terms::{
    AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms,
};
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, GrantBalance, Measurement,
};
use proptest::prelude::*;

fn effects(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_fuel_budget_split_conservation_reserve_and_settle_accounting(
        root_budget in 200_u64..10_000_u64,
        split_frac in 1_u64..100_u64,
        max_guest in 1_u64..80_u64,
        max_host in 0_u64..40_u64,
        used_guest in 0_u64..80_u64,
        used_host in 0_u64..40_u64,
        outcome_idx in 0_u8..3_u8,
    ) {
        let split_amount = (root_budget * split_frac / 100).max(120).min(root_budget);
        let now_ms = 1_000_u64;

        let mut ledger = FuelLedger::new();
        let issue_res = ledger.issue(
                    BudgetGrant {
                        grant_id: "root".to_owned(),
                        parent: None,
                        payer: "acct:alice".to_owned(),
                        executor: None,
                        effect_classes: effects(&["kv.read", "kv.write"]),
                        expires_at_ms: 10_000,
                        revoked: false,
                    },
                    root_budget,
                );
        prop_assert!(issue_res.is_ok());

        let split_res = ledger.split(
                    BudgetGrant {
                        grant_id: "child".to_owned(),
                        parent: Some("root".to_owned()),
                        payer: "acct:alice".to_owned(),
                        executor: Some("exec:a".to_owned()),
                        effect_classes: effects(&["kv.read"]),
                        expires_at_ms: 8_000,
                        revoked: false,
                    },
                    split_amount,
                    now_ms,
                );
        prop_assert!(split_res.is_ok());

        // Conservation across root + child after split.
        let Some(root_bal) = ledger.balance("root") else {
            prop_assert!(false, "root balance must exist");
            return Ok(());
        };
        let Some(child_bal) = ledger.balance("child") else {
            prop_assert!(false, "child balance must exist");
            return Ok(());
        };
        prop_assert_eq!(root_bal.available + child_bal.available, root_budget);

        // Adding an effect class outside the parent grant on split fails
        // with EffectNotAllowed: `split` checks the effect-subset rule
        // before the executor/expiry widening rule (fuel_budget.rs), and
        // production's own split tests expect EffectNotAllowed there.
        let widen = ledger.split(
            BudgetGrant {
                grant_id: "widen".to_owned(),
                parent: Some("child".to_owned()),
                payer: "acct:alice".to_owned(),
                executor: Some("exec:a".to_owned()),
                effect_classes: effects(&["kv.read", "http.out"]),
                expires_at_ms: 7_000,
                revoked: false,
            },
            1,
            now_ms,
        );
        prop_assert_eq!(
            widen,
            Err(BudgetRefusal::EffectNotAllowed("http.out".to_owned()))
        );

        // A true widening — dropping the parent grant's executor while
        // keeping its effect classes — fails with Widening.
        let widen_executor = ledger.split(
            BudgetGrant {
                grant_id: "widen-executor".to_owned(),
                parent: Some("child".to_owned()),
                payer: "acct:alice".to_owned(),
                executor: None,
                effect_classes: effects(&["kv.read"]),
                expires_at_ms: 7_000,
                revoked: false,
            },
            1,
            now_ms,
        );
        prop_assert_eq!(widen_executor, Err(BudgetRefusal::Widening));

        let trap_charge = max_guest / 2;
        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "sha256:app".to_owned(),
            executor: "exec:a".to_owned(),
            payer: "acct:alice".to_owned(),
            effect_classes: effects(&["kv.read"]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: trap_charge,
            schedule_version: 1,
            expires_at_ms: 5_000,
        };
        prop_assert!(ledger.reserve("inv-1", "child", &quote, now_ms).is_ok());

        let total_reserved = max_guest + max_host;
        prop_assert_eq!(
            ledger.balance("child"),
            Some(GrantBalance {
                available: split_amount - total_reserved,
                reserved: total_reserved,
                consumed: 0,
            })
        );

        let actual_guest = used_guest.min(max_guest);
        let actual_host = used_host.min(max_host);
        let outcome = match outcome_idx {
            0 => ExecutionOutcome::Succeeded,
            1 => ExecutionOutcome::Trapped,
            _ => ExecutionOutcome::NotStarted,
        };
        let measurement = Measurement {
            guest_units: actual_guest,
            host_units: actual_host,
            outcome,
            effect_receipts: Vec::new(),
        };
        let Ok(receipt) = ledger.settle("inv-1", &measurement) else {
            prop_assert!(false, "bounded measurement must settle");
            return Ok(());
        };
        // Idempotent re-settlement returns identical receipt.
        prop_assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt.clone()));

        let expected_debit = match outcome {
            ExecutionOutcome::Succeeded => actual_guest + actual_host,
            ExecutionOutcome::Trapped => trap_charge + actual_host,
            ExecutionOutcome::NotStarted => 0,
        };
        prop_assert_eq!(
            ledger.balance("child"),
            Some(GrantBalance {
                available: split_amount - expected_debit,
                reserved: 0,
                consumed: expected_debit,
            })
        );
    }

    #[test]
    fn prop_abuse_terms_rate_bounds_and_policy_consistency(
        burst in 0_u32..=(MAX_BURST + 5),
        window_secs in 0_u32..=(MAX_WINDOW_SECS + 5),
    ) {
        let terms = RateTerms::new(burst, window_secs);
        let valid = burst >= 1 && burst <= MAX_BURST && window_secs >= 1 && window_secs <= MAX_WINDOW_SECS && burst >= window_secs;
        prop_assert_eq!(terms.validate().is_ok(), valid);

        let mut abuse = AbuseTerms::default();
        abuse.chat = terms;
        prop_assert_eq!(abuse.validate().is_ok(), valid);
        if valid {
            let limits = abuse.chat.bucket_limits();
            prop_assert_eq!(limits.frame_burst, u64::from(burst));
            let _policy = abuse.chat_policy();
        }
    }
}
