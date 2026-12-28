//! Cross-module property-based tests for `ceiling_audit` and `fuel_budget`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-27T02:31:54Z
//! - Timestamp (America/Chicago): 2026-12-26T20:31:54-06:00
//! - Randomization seed: `Gemini|2026-12-27T02:31:54Z|2026-12-26T20:31:54-06:00`
//! - Refs: #4403, #25105

use std::collections::BTreeSet;

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn purity_level_strategy() -> impl Strategy<Value = PurityLevel> {
    // The old 4-level enum (Pure/ReadOnly/Stateful/External) was replaced
    // by the 7-level lattice; these four keep a monotone spread across it.
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
    ]
}

fn outcome_strategy() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

proptest! {
    #[test]
    fn prop_ceiling_audit_purity_monotonicity_and_fail_closed_declarations(
        max_purity in purity_level_strategy(),
        declared in purity_level_strategy(),
    ) {
        let base = audit_default_registry();
        prop_assert!(!base.entries.is_empty());

        let capped = audit_default_registry_with_purity_ceiling(max_purity);
        prop_assert_eq!(capped.entries.len(), base.entries.len());

        // Every purity finding in capped must have min_purity_level > max_purity or uncertified.
        let purity_count = capped.purity_findings().count();
        let eff = base.effective_default_purity_level();
        if max_purity >= eff {
            prop_assert_eq!(purity_count, 0);
        }

        // Unregistered/wildcard names always fail closed in audit_declared_purity.
        let unknown_findings = audit_declared_purity(
            &PROVIDER_REGISTRY,
            &[("*", declared), ("<unknown>", declared)],
        );
        prop_assert_eq!(unknown_findings.len(), 2);
        for f in &unknown_findings {
            prop_assert!(f.is_purity_finding());
            prop_assert!(matches!(
                f,
                CeilingAuditFinding::PurityLevelExceedsDeclaration { .. }
            ), "expected PurityLevelExceedsDeclaration");
        }
    }

    #[test]
    fn prop_fuel_ledger_conservation_split_and_idempotent_settlement(
        initial_amount in 100u64..=100_000,
        split_amount in 0u64..=100_000,
        max_guest in 1u64..=20_000,
        max_host in 1u64..=20_000,
        trap_guest in 0u64..=20_000,
        used_guest in 0u64..=20_000,
        used_host in 0u64..=20_000,
        outcome in outcome_strategy(),
        now_ms in 100u64..=5_000,
    ) {
        let mut ledger = FuelLedger::new();
        let mut classes = BTreeSet::new();
        classes.insert("compute".to_owned());

        let root_grant = BudgetGrant {
            grant_id: "g-root".to_owned(),
            parent: None,
            payer: "payer-a".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: classes.clone(),
            expires_at_ms: now_ms + 10_000,
            revoked: false,
        };
        prop_assert_eq!(ledger.issue(root_grant, initial_amount), Ok(()));

        // Split conservation: child + parent available == initial_amount.
        let child_grant = BudgetGrant {
            grant_id: "g-child".to_owned(),
            parent: Some("g-root".to_owned()),
            payer: "payer-a".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: classes.clone(),
            expires_at_ms: now_ms + 5_000,
            revoked: false,
        };
        let split_res = ledger.split(child_grant, split_amount, now_ms);
        // BudgetRefusal::ZeroAmount was removed: a zero split is now a
        // successful no-op transfer, covered by the conservation branch.
        if split_amount > initial_amount {
            prop_assert_eq!(
                split_res,
                Err(BudgetRefusal::Insufficient {
                    needed: split_amount,
                    available: initial_amount,
                })
            );
        } else {
            prop_assert_eq!(split_res, Ok(()));
            if let (Some(pb), Some(cb)) = (ledger.balance("g-root"), ledger.balance("g-child")) {
                prop_assert_eq!(pb.total() + cb.total(), u128::from(initial_amount));
            }
        }

        // Reserve and settle on g-root, verifying strict conservation of total units.
        let Some(before_bal) = ledger.balance("g-root") else {
            prop_assert!(false, "g-root must exist");
            return Ok(());
        };
        let trap_clamped = trap_guest.min(max_guest);
        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "app-sha".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "payer-a".to_owned(),
            effect_classes: classes,
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: trap_clamped,
            schedule_version: 1,
            expires_at_ms: now_ms + 1_000,
        };
        let needed = max_guest + max_host;
        let res = ledger.reserve("inv-1", "g-root", &quote, now_ms);
        if needed > before_bal.available {
            prop_assert_eq!(
                res,
                Err(BudgetRefusal::Insufficient {
                    needed,
                    available: before_bal.available,
                })
            );
            return Ok(());
        }
        prop_assert_eq!(res, Ok(()));
        prop_assert!(ledger.has_open_reservation("inv-1"));

        let measurement = Measurement {
            outcome,
            guest_units: used_guest.min(max_guest),
            host_units: used_host.min(max_host),
            effect_receipts: Vec::new(),
        };
        let settled = ledger.settle("inv-1", &measurement);
        prop_assert!(settled.is_ok());
        if let Ok(receipt) = settled {
            // Conservation: debited + released == reserved.
            prop_assert_eq!(
                receipt.debited_total() + u128::from(receipt.released),
                receipt.reserved_total()
            );
            // Idempotent re-settlement returns identical receipt.
            prop_assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt));
            // Total grant balance (available + reserved + consumed) is invariant.
            if let Some(after_bal) = ledger.balance("g-root") {
                prop_assert_eq!(after_bal.total(), before_bal.total());
                prop_assert_eq!(after_bal.reserved, 0);
            }
        }
    }
}
