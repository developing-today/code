//! Property-based tests for `world_limits` and `creation_cap` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-27T21:47:37Z / 2026-12-27T15:47:37-06:00
//! - Seed: Gemini|2026-12-27T21:47:37Z|2026-12-27T15:47:37-06:00
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger,
    CreationRequest, CreationRights, GrantId, IssueError, MAX_KIND_LEN, MAX_NAMESPACE_LEN,
    Namespace, ObjectKind, QuotaExhausted, SourceEvent,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_memory_budget_charge_release_and_high_water_invariants(
        limit in 0u64..=100_000u64,
        ops in proptest::collection::vec((any::<bool>(), 0u64..=50_000u64), 1..=30),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_charged = 0u64;
        let mut expected_hw = 0u64;
        let mut expected_refusals = 0u64;

        for (is_charge, amount) in ops {
            if is_charge {
                let res = budget.try_charge(amount);
                match expected_charged.checked_add(amount) {
                    Some(next) if next <= limit => {
                        prop_assert!(res.is_ok());
                        expected_charged = next;
                        expected_hw = expected_hw.max(expected_charged);
                    }
                    _ => {
                        prop_assert!(res.is_err());
                        expected_refusals += 1;
                    }
                }
            } else {
                budget.release(amount);
                expected_charged = expected_charged.saturating_sub(amount);
            }
            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_hw);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
            prop_assert!(budget.high_water_bytes() <= budget.limit_bytes());
        }
    }

    #[test]
    fn journal_entry_charge_is_monotonic_with_overhead(a in 0usize..=10_000usize, b in 0usize..=10_000usize) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        prop_assert!(journal_entry_charge(lo) >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        prop_assert!(journal_entry_charge(hi) >= journal_entry_charge(lo));
    }

    #[test]
    fn creation_rights_and_names_enforce_bounds(
        raw in any::<u8>(),
        ns_over in (MAX_NAMESPACE_LEN + 1)..=(MAX_NAMESPACE_LEN + 16),
        kind_over in (MAX_KIND_LEN + 1)..=(MAX_KIND_LEN + 16),
    ) {
        let parsed = CreationRights::from_bits(raw);
        if raw & !CreationRights::ALL.bits() == 0 {
            let Some(r) = parsed else {
                return Err(TestCaseError::fail("valid rights bits must parse"));
            };
            prop_assert_eq!(r.bits(), raw);
            prop_assert!(CreationRights::ALL.contains(r));
            prop_assert_eq!(r.union(CreationRights::NONE), r);
        } else {
            prop_assert!(parsed.is_none());
        }

        prop_assert!(Namespace::new("").is_err());
        prop_assert!(Namespace::new(&"a".repeat(ns_over)).is_err());
        prop_assert!(ObjectKind::new("").is_err());
        prop_assert!(ObjectKind::new(&"k".repeat(kind_over)).is_err());
    }

    #[test]
    fn creation_cap_issue_attenuate_and_quota_enforcement(
        quota in 1u64..=12u64,
        expires_at in 1_000u64..=10_000u64,
        narrow_quota in 0u64..=20u64,
        narrow_exp in 500u64..=12_000u64,
        nonce in any::<u64>(),
    ) {
        let ns = Namespace::new("notes/public")
            .map_err(|e| TestCaseError::fail(format!("Namespace::new failed: {e}")))?;
        let kind = ObjectKind::new("note")
            .map_err(|e| TestCaseError::fail(format!("ObjectKind::new failed: {e}")))?;
        let mut kinds = BTreeSet::new();
        kinds.insert(kind.clone());

        let empty_holder = CreationCap::issue(CreationGrant {
            holder: String::new(),
            namespace: ns.clone(),
            kinds: kinds.clone(),
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce,
        });
        prop_assert_eq!(empty_holder, Err(IssueError::EmptyHolder));

        let cap = CreationCap::issue(CreationGrant {
            holder: "app.writer".to_owned(),
            namespace: ns.clone(),
            kinds,
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce,
        })
        .map_err(|e| TestCaseError::fail(format!("CreationCap::issue failed: {e}")))?;

        let att = cap.attenuate(&Attenuation {
            kinds: None,
            rights: Some(CreationRights::OBJECTS),
            quota: Some(narrow_quota),
            expires_at: Some(narrow_exp),
        });
        if narrow_quota <= quota && narrow_exp <= expires_at {
            prop_assert!(att.is_ok());
        } else {
            prop_assert!(att.is_err());
        }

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
        for _ in 0..quota {
            let res = ledger.authorize(&cap, &req, expires_at.saturating_sub(1));
            prop_assert!(res.is_ok());
        }
        let over = ledger.authorize(&cap, &req, expires_at.saturating_sub(1));
        prop_assert!(matches!(over, Err(CreationDenial::QuotaExhausted { .. })), "expected QuotaExhausted creation denial");
        prop_assert!(!ledger.exhaustion_events().is_empty());
    }

    #[test]
    fn quota_exhausted_serde_round_trip_and_budget_composition(
        grant_bytes in any::<[u8; 32]>(),
        quota in 1u64..=8u64,
        per_item_bytes in 16u64..=256u64,
    ) {
        let ns = Namespace::new("world/items")
            .map_err(|e| TestCaseError::fail(format!("Namespace::new failed: {e}")))?;
        let ex = QuotaExhausted {
            grant: GrantId(grant_bytes),
            holder: "app.builder".to_owned(),
            namespace: ns,
            quota,
            used: quota,
            at: 1_700_000_000,
        };
        let encoded = serde_json::to_string(&ex)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: QuotaExhausted = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, ex);

        let total_limit = quota.saturating_mul(per_item_bytes);
        let mut budget = WorldMemoryBudget::new(total_limit);
        for _ in 0..quota {
            prop_assert!(budget.try_charge(per_item_bytes).is_ok());
        }
        prop_assert!(budget.try_charge(1).is_err());
        prop_assert_eq!(budget.charged_bytes(), total_limit);
    }
}
