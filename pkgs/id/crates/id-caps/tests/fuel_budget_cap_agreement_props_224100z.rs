//! Property-based tests for `fuel_budget` and `cap_agreement` invariants.
//!
//! Run tag: `224100z` | Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use id_caps::cap_agreement::{ParamChangeDirection, compare_param};
use id_caps::cap_expr::ParamVal;
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn fuel_budget_issue_split_reserve_settle_conservation(
        payer in arb_id(),
        executor in arb_id(),
        total_amount in 200u64..10_000u64,
        split_frac in 10u64..90u64,
        guest_max in 10u64..50u64,
        host_max in 10u64..50u64,
        now_ms in 1_000u64..100_000u64,
    ) {
        let mut ledger = FuelLedger::new();
        let expires_at_ms = now_ms.saturating_add(60_000);
        let classes = BTreeSet::from(["http.fetch".to_owned(), "kv.get".to_owned()]);

        let parent = BudgetGrant {
            grant_id: "grant-parent".to_owned(),
            parent: None,
            payer: payer.clone(),
            executor: Some(executor.clone()),
            effect_classes: classes.clone(),
            expires_at_ms,
            revoked: false,
        };
        prop_assert_eq!(ledger.issue(parent.clone(), total_amount), Ok(()));
        prop_assert_eq!(
            ledger.issue(parent, total_amount),
            Err(BudgetRefusal::DuplicateGrant("grant-parent".to_owned()))
        );

        let split_amount = (total_amount * split_frac) / 100;
        let child = BudgetGrant {
            grant_id: "grant-child".to_owned(),
            parent: Some("grant-parent".to_owned()),
            payer: payer.clone(),
            executor: Some(executor.clone()),
            effect_classes: BTreeSet::from(["http.fetch".to_owned()]),
            expires_at_ms,
            revoked: false,
        };
        prop_assert_eq!(ledger.split(child, split_amount, now_ms), Ok(()));

        // Conservation: parent.available + child.available == total_amount.
        let Some(p_bal) = ledger.balance("grant-parent") else {
            return Err(TestCaseError::fail("missing parent balance"));
        };
        let Some(c_bal) = ledger.balance("grant-child") else {
            return Err(TestCaseError::fail("missing child balance"));
        };
        prop_assert_eq!(p_bal.available + c_bal.available, total_amount);

        // Widening executor to None on split is refused.
        let widened_child = BudgetGrant {
            grant_id: "grant-wide".to_owned(),
            parent: Some("grant-parent".to_owned()),
            payer: payer.clone(),
            executor: None,
            effect_classes: classes,
            expires_at_ms,
            revoked: false,
        };
        prop_assert_eq!(
            ledger.split(widened_child, 1, now_ms),
            Err(BudgetRefusal::Widening)
        );

        // Reserve and settle on parent when parent has enough units.
        let quote_total = guest_max + host_max;
        if p_bal.available >= quote_total {
            let quote = FuelQuote {
                quote_id: "q-1".to_owned(),
                app_digest: "blake3:abc".to_owned(),
                executor,
                payer,
                effect_classes: BTreeSet::from(["http.fetch".to_owned()]),
                max_guest_units: guest_max,
                max_host_units: host_max,
                trap_guest_charge: guest_max / 2,
                schedule_version: 1,
                expires_at_ms,
            };
            prop_assert_eq!(ledger.reserve("inv-1", "grant-parent", &quote, now_ms), Ok(()));
            // Idempotent repeat reserve succeeds.
            prop_assert_eq!(ledger.reserve("inv-1", "grant-parent", &quote, now_ms), Ok(()));
            prop_assert!(ledger.has_open_reservation("inv-1"));

            let meas = Measurement {
                outcome: ExecutionOutcome::Succeeded,
                guest_units: guest_max / 2,
                host_units: host_max / 2,
                effect_receipts: Vec::new(),
            };
            let Ok(receipt) = ledger.settle("inv-1", &meas) else {
                return Err(TestCaseError::fail("valid settlement failed"));
            };
            prop_assert_eq!(receipt.reserved_total(), u128::from(quote_total));
            prop_assert_eq!(
                receipt.debited_total(),
                u128::from(guest_max / 2 + host_max / 2)
            );
            // Total parent balance (available + reserved + consumed) is conserved.
            let Some(after) = ledger.balance("grant-parent") else {
                return Err(TestCaseError::fail("missing parent balance after settle"));
            };
            prop_assert_eq!(after.total(), u128::from(p_bal.available));
        }
    }

    #[test]
    fn cap_agreement_compare_param_monotonicity_and_fail_closed(
        a in 1i64..10_000i64,
        b in 1i64..10_000i64,
        unknown_cap in arb_id(),
        unknown_key in arb_id(),
    ) {
        let va = ParamVal::Int(a);
        let vb = ParamVal::Int(b);

        // Reflexivity: identical values are always Unchanged.
        prop_assert_eq!(
            compare_param("http.fetch", "max_bytes", Some(&va), Some(&va)),
            ParamChangeDirection::Unchanged
        );

        // Upper-bound integer: smaller after is Narrowed, larger after is Widened.
        let dir_upper = compare_param("http.fetch", "max_bytes", Some(&va), Some(&vb));
        if a == b {
            prop_assert_eq!(dir_upper, ParamChangeDirection::Unchanged);
        } else if b < a {
            prop_assert_eq!(dir_upper, ParamChangeDirection::Narrowed);
        } else {
            prop_assert_eq!(dir_upper, ParamChangeDirection::Widened);
        }

        // Lower-bound integer (`time.tick` `min_interval_ms`): larger after is Narrowed.
        let dir_lower = compare_param("time.tick", "min_interval_ms", Some(&va), Some(&vb));
        if a == b {
            prop_assert_eq!(dir_lower, ParamChangeDirection::Unchanged);
        } else if b > a {
            prop_assert_eq!(dir_lower, ParamChangeDirection::Narrowed);
        } else {
            prop_assert_eq!(dir_lower, ParamChangeDirection::Widened);
        }

        // Unknown cap/key with differing values always fails closed to Sideways.
        if a != b {
            prop_assert_eq!(
                compare_param(&unknown_cap, &unknown_key, Some(&va), Some(&vb)),
                ParamChangeDirection::Sideways
            );
        }
    }
}
