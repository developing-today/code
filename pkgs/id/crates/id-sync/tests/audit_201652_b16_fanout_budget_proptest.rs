//! Property-based tests for `id_sync::federation::slices::b16_fanout_budget`.
//!
//! Covers `ScopedLedger` conservation (`held + spent <= limit`), idempotent
//! retries vs. `BindingConflict`, `record_use` transfer from `held` to `spent`,
//! `close` unused-hold refunds and tombstone retention through `expires_at +
//! grace`, and refusal paths (`DuplicateScope`, `MissingNodeScope`, `NoLimit`,
//! `OverCap`, `Expired`, `OutsideReservation`, `OverReservation`).
//!
//! Refs #10263, #9106.

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    BudgetError, Dimension, Scope, ScopedLedger, Vector,
};
use proptest::prelude::*;

fn make_vec(work: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::Work, work);
    v.insert(Dimension::Bytes, bytes);
    v
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Reserving, recording partial use, closing, and pruning preserves
    /// `held + spent <= limit`, refunds exact unused amounts, and keeps
    /// closed tombstones until `expires_at + grace`.
    #[test]
    fn prop_scoped_ledger_reserve_use_close_and_prune_conservation(
        res_id in any::<[u8; 32]>(),
        node_work_cap in 20_u64..500_u64,
        node_bytes_cap in 20_u64..500_u64,
        tenant_work_cap in 20_u64..500_u64,
        tenant_bytes_cap in 20_u64..500_u64,
        work_pct in 1_u64..=100_u64,
        bytes_pct in 1_u64..=100_u64,
        use_pct in 0_u64..=100_u64,
        now in 10_u64..1_000_u64,
        ttl in 5_u64..100_u64,
        grace in 1_u64..50_u64,
    ) {
        let tenant = Scope::Tenant("tenant-a".to_owned());
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), node_work_cap);
        limits.insert((Scope::Node, Dimension::Bytes), node_bytes_cap);
        limits.insert((tenant.clone(), Dimension::Work), tenant_work_cap);
        limits.insert((tenant.clone(), Dimension::Bytes), tenant_bytes_cap);

        let max_work = node_work_cap.min(tenant_work_cap);
        let max_bytes = node_bytes_cap.min(tenant_bytes_cap);
        let want_work = ((max_work * work_pct) / 100).max(1);
        let want_bytes = ((max_bytes * bytes_pct) / 100).max(1);
        let used_work = (want_work * use_pct) / 100;
        let used_bytes = (want_bytes * use_pct) / 100;
        let expires_at = now + ttl;

        let mut ledger = ScopedLedger::new(limits, grace);
        let scopes = vec![Scope::Node, tenant.clone()];
        let vector = make_vec(want_work, want_bytes);

        let reserved = ledger
            .reserve(res_id, vector.clone(), scopes.clone(), expires_at, now)
            .map_err(|err| TestCaseError::fail(format!("reserve failed: {err:?}")))?;
        prop_assert_eq!(reserved, vector.clone());
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);

        // Identical retry is idempotent; altered vector is a binding conflict.
        prop_assert_eq!(
            ledger.reserve(res_id, vector.clone(), scopes.clone(), expires_at, now),
            Ok(vector)
        );
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                make_vec(want_work + 1, want_bytes),
                scopes.clone(),
                expires_at,
                now,
            ),
            Err(BudgetError::BindingConflict)
        );

        let delta = make_vec(used_work, used_bytes);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));

        for scope in [&Scope::Node, &tenant] {
            prop_assert_eq!(ledger.held(scope, Dimension::Work), want_work - used_work);
            prop_assert_eq!(ledger.spent(scope, Dimension::Work), used_work);
            prop_assert_eq!(ledger.held(scope, Dimension::Bytes), want_bytes - used_bytes);
            prop_assert_eq!(ledger.spent(scope, Dimension::Bytes), used_bytes);
            let limit_w = ledger
                .limit(scope, Dimension::Work)
                .ok_or_else(|| TestCaseError::fail("missing work limit"))?;
            prop_assert_eq!(ledger.available(scope, Dimension::Work), Some(limit_w - want_work));
        }

        // Unreserved dimension and over-reservation fail without mutating state.
        let mut outside = Vector::new();
        outside.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &outside, now),
            Err(BudgetError::OutsideReservation(Dimension::PeerSlots))
        );
        let mut over = Vector::new();
        over.insert(Dimension::Work, (want_work - used_work) + 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        let refund = ledger
            .close(&res_id)
            .map_err(|err| TestCaseError::fail(format!("close failed: {err:?}")))?;
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(want_work - used_work));
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(want_bytes - used_bytes));
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), used_work);

        // Closing again refunds nothing; reopening closed reservation fails.
        prop_assert_eq!(ledger.close(&res_id), Ok(Vector::new()));
        prop_assert_eq!(
            ledger.reserve(res_id, make_vec(want_work, want_bytes), scopes, expires_at, now),
            Err(BudgetError::Closed)
        );

        // Tombstone survives before `expires_at + grace` and prunes at it.
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
    }

    /// Invalid scope lists, missing limits, expired timestamps, and over-cap
    /// requests are rejected atomically with zero ledger state mutation.
    #[test]
    fn prop_scoped_ledger_refusals_leave_state_unchanged(
        cap in 1_u64..100_u64,
        over_by in 1_u64..50_u64,
        now in 10_u64..500_u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 10);

        let mut work_ok = Vector::new();
        work_ok.insert(Dimension::Work, cap);

        prop_assert_eq!(
            ledger.reserve([1_u8; 32], work_ok.clone(), vec![Scope::Node, Scope::Node], now + 10, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        prop_assert_eq!(
            ledger.reserve(
                [2_u8; 32],
                work_ok.clone(),
                vec![Scope::Requester("alice".to_owned())],
                now + 10,
                now,
            ),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(
            ledger.reserve([3_u8; 32], work_ok, vec![Scope::Node], now, now),
            Err(BudgetError::Expired)
        );

        let mut unconfigured = Vector::new();
        unconfigured.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            ledger.reserve([4_u8; 32], unconfigured, vec![Scope::Node], now + 10, now),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );

        let mut over = Vector::new();
        over.insert(Dimension::Work, cap + over_by);
        prop_assert_eq!(
            ledger.reserve([5_u8; 32], over, vec![Scope::Node], now + 10, now),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );

        prop_assert_eq!(ledger.reservation_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);
    }
}
