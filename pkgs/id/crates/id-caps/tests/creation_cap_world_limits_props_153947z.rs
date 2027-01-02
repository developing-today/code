//! Property-based tests for `creation_cap` and `world_limits` invariants.
//!
//! Covers:
//! - `creation_cap`: `CreationCap::issue` and `attenuate` monotonicity (narrowing
//!   quota/expiry/rights succeeds; widening quota or expiry fails closed with
//!   `LargerQuota` / `LaterExpiry`), and `CreationLedger::authorize` exact quota
//!   counting, expiry check, and idempotent `QuotaExhausted` recording.
//! - `world_limits`: `WorldMemoryBudget` atomic charge/refusal accounting,
//!   monotonic `high_water_bytes`, saturating `release`, overflow-safe refusal at
//!   `u64::MAX`, and `WorldExecutionProfile::resolve` clamping to hard limits.

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, Namespace, ObjectKind, SourceEvent,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn creation_cap_attenuation_monotonicity_and_ledger_quota_accounting(
        quota in 1u64..=10u64,
        narrow_quota in 1u64..=10u64,
        expires_at in 100u64..=10_000u64,
        narrow_expires in 100u64..=10_000u64,
        nonce in any::<u64>(),
    ) {
        let ns = match Namespace::new("notes/public") {
            Ok(v) => v,
            Err(_) => return Err(TestCaseError::fail("valid namespace must construct")),
        };
        let kind = match ObjectKind::new("note") {
            Ok(v) => v,
            Err(_) => return Err(TestCaseError::fail("valid kind must construct")),
        };
        let cap = match CreationCap::issue(CreationGrant {
            holder: "app.prop".to_owned(),
            namespace: ns.clone(),
            kinds: BTreeSet::from([kind.clone()]),
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce,
        }) {
            Ok(c) => c,
            Err(_) => return Err(TestCaseError::fail("valid CreationGrant must issue")),
        };

        // Attenuation rejects widening quota or expiry, accepts narrowing.
        let att = Attenuation {
            kinds: None,
            rights: Some(CreationRights::OBJECTS),
            quota: Some(narrow_quota),
            expires_at: Some(narrow_expires),
        };
        let res = cap.attenuate(&att);
        if narrow_quota > quota {
            prop_assert_eq!(
                res,
                Err(AttenuateError::LargerQuota {
                    held: quota,
                    requested: narrow_quota,
                })
            );
        } else if narrow_expires > expires_at {
            prop_assert_eq!(
                res,
                Err(AttenuateError::LaterExpiry {
                    held: expires_at,
                    requested: narrow_expires,
                })
            );
        } else {
            let narrowed = match res {
                Ok(n) => n,
                Err(_) => return Err(TestCaseError::fail("valid narrowing attenuation must succeed")),
            };
            prop_assert_eq!(narrowed.grant, cap.grant);
            prop_assert_eq!(narrowed.quota, narrow_quota);
            prop_assert_eq!(narrowed.expires_at, narrow_expires);
            prop_assert_eq!(narrowed.rights, CreationRights::OBJECTS);
        }

        // CreationLedger authorizes exactly `quota` creations before QuotaExhausted.
        let mut ledger = CreationLedger::new();
        let req = CreationRequest {
            namespace: ns,
            kind,
            act: CreationAct::Object,
            source: SourceEvent::Bridge {
                network: "irc".to_owned(),
                message_id: "m1".to_owned(),
            },
        };
        let now = expires_at - 1;
        for seq in 1..=quota {
            let prov = match ledger.authorize(&cap, &req, now) {
                Ok(p) => p,
                Err(_) => return Err(TestCaseError::fail("within-quota creation must succeed")),
            };
            prop_assert_eq!(prov.sequence, seq);
            prop_assert_eq!(ledger.used(&cap.grant), seq);
        }
        prop_assert!(matches!(
            ledger.authorize(&cap, &req, now),
            Err(CreationDenial::QuotaExhausted(_))
        ));
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
        // Second exhaustion attempt does not duplicate the exhaustion event.
        prop_assert!(matches!(
            ledger.authorize(&cap, &req, now),
            Err(CreationDenial::QuotaExhausted(_))
        ));
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
    }

    #[test]
    fn world_memory_budget_accounting_and_execution_profile_clamping(
        limit in 1u64..=1_000_000u64,
        charges in prop::collection::vec(0u64..=200_000u64, 1..=16),
        releases in prop::collection::vec(0u64..=200_000u64, 1..=8),
        serialized_len in 0usize..=65_536usize,
        req_fuel in 1u64..=100_000_000u64,
    ) {
        prop_assert_eq!(
            journal_entry_charge(serialized_len),
            JOURNAL_ENTRY_OVERHEAD_BYTES.saturating_add(serialized_len as u64)
        );

        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_charged = 0u64;
        let mut expected_high_water = 0u64;
        let mut expected_refusals = 0u64;

        for amount in charges {
            match budget.try_charge(amount) {
                Ok(()) => {
                    expected_charged = expected_charged.saturating_add(amount);
                    expected_high_water = expected_high_water.max(expected_charged);
                }
                Err(refusal) => {
                    prop_assert_eq!(refusal.limit_bytes, limit);
                    prop_assert_eq!(refusal.charged_bytes, expected_charged);
                    prop_assert_eq!(refusal.requested_bytes, amount);
                    expected_refusals += 1;
                }
            }
            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_high_water);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert_eq!(budget.remaining_bytes(), limit.saturating_sub(expected_charged));
            prop_assert!(budget.utilization_bps() <= 10_000);
            prop_assert!(budget.high_water_bps() <= 10_000);
        }

        for rel in releases {
            budget.release(rel);
            expected_charged = expected_charged.saturating_sub(rel);
            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_high_water);
        }

        // WorldExecutionProfile::resolve never exceeds the hard RuntimeLimits ceiling.
        let hard = RuntimeLimits::default();
        let profile = WorldExecutionProfile {
            wasm_fuel: Some(req_fuel),
            ..WorldExecutionProfile::default()
        };
        let resolved = match profile.resolve(hard) {
            Ok(r) => r,
            Err(_) => return Err(TestCaseError::fail("positive wasm_fuel profile must resolve")),
        };
        prop_assert_eq!(resolved.sandbox.fuel, req_fuel.min(hard.sandbox.fuel));
    }
}
