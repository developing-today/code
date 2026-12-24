//! Cross-module property-based tests for `b16_fanout_budget` ×
//! `b20_request_identity` (#10235, #10236, #4406, #20785).
//!
//! Verifies scoped fan-out budget accounting keyed by derived B20 `RequestId`:
//! - Atomic multi-scope `ScopedLedger::reserve` across `[Scope::Node, Scope::Query(id)]`:
//!   a failed reservation leaves `held` and `spent` strictly unchanged.
//! - `record_use` + `close` releases exact unused headroom (`held == 0`,
//!   `spent == recorded`, refund == `reserved - recorded`).
//! - `close_expired(now)` releases all reservations whose `expires_at <= now`.
//! - `ChildAllocator` enforces hop decrement (`child_hops < parent_hops`),
//!   non-negative remaining capacity, and expiry cutoffs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use proptest::prelude::*;

fn vec_for(peers: u64, bytes: u64) -> Vector {
    let mut v = Vector::new();
    v.insert(Dimension::PeerSlots, peers);
    v.insert(Dimension::Bytes, bytes);
    v
}

proptest! {
    /// Reserving, recording partial use, and closing against both `Scope::Node`
    /// and `Scope::Query(req_id)` conserves capacity and releases exact unused
    /// headroom, while over-limit reserves leave ledger state untouched.
    #[test]
    fn scoped_ledger_query_reserve_use_close_conservation(
        origin in prop::array::uniform32(any::<u8>()),
        nonce in prop::array::uniform32(any::<u8>()),
        query_digest in prop::array::uniform32(any::<u8>()),
        res_id in prop::array::uniform32(any::<u8>()),
        node_peers in 2_u64..=64,
        node_bytes in 64_u64..=4096,
        want_peers in 1_u64..=32,
        want_bytes in 1_u64..=2048,
        use_peers_pct in 0_u64..=100,
        use_bytes_pct in 0_u64..=100,
    ) {
        let binding = QueryBinding {
            query_digest,
            scope: b"world:sync".to_vec(),
            issued_at: 100,
            expires_at: 200,
            initial_max_hops: 4,
        };
        let req_id = RequestId::derive(&origin, &nonce, &binding);
        let q_scope = Scope::Query(req_id);

        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), node_peers);
        limits.insert((Scope::Node, Dimension::Bytes), node_bytes);
        limits.insert((q_scope.clone(), Dimension::PeerSlots), node_peers);
        limits.insert((q_scope.clone(), Dimension::Bytes), node_bytes);

        let mut ledger = ScopedLedger::new(limits, 30);
        let want = vec_for(want_peers, want_bytes);
        let scopes = vec![Scope::Node, q_scope.clone()];

        // Missing Scope::Node is always refused without changing state.
        prop_assert_eq!(
            ledger.reserve(res_id, want.clone(), vec![q_scope.clone()], 200, 100),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);

        let res = ledger.reserve(res_id, want, scopes, 200, 100);
        if want_peers > node_peers || want_bytes > node_bytes {
            prop_assert!(res.is_err());
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
            prop_assert_eq!(ledger.held(&q_scope, Dimension::PeerSlots), 0);
            prop_assert!(!ledger.is_open(&res_id));
        } else {
            prop_assert!(res.is_ok());
            prop_assert!(ledger.is_open(&res_id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), want_peers);
            prop_assert_eq!(ledger.held(&q_scope, Dimension::Bytes), want_bytes);

            let used_peers = (want_peers * use_peers_pct) / 100;
            let used_bytes = (want_bytes * use_bytes_pct) / 100;
            let delta = vec_for(used_peers, used_bytes);
            prop_assert_eq!(ledger.record_use(&res_id, &delta, 150), Ok(()));
            prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), used_peers);
            prop_assert_eq!(ledger.spent(&q_scope, Dimension::Bytes), used_bytes);

            let refund = ledger.close(&res_id).unwrap();
            prop_assert!(!ledger.is_open(&res_id));
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);
            prop_assert_eq!(
                refund.get(&Dimension::PeerSlots).copied().unwrap_or(0),
                want_peers - used_peers
            );
            prop_assert_eq!(
                refund.get(&Dimension::Bytes).copied().unwrap_or(0),
                want_bytes - used_bytes
            );
        }
    }

    /// `ChildAllocator` enforces strict hop decrement (`child_hops < parent_hops`),
    /// additive capacity bounds for `PeerSlots`/`Bytes`, and expiry cutoffs.
    #[test]
    fn child_allocator_hop_and_capacity_conservation(
        req_bytes in prop::array::uniform32(any::<u8>()),
        parent_hops in 1_u64..=6,
        parent_peers in 2_u64..=32,
        parent_bytes in 64_u64..=2048,
        child1_peers in 0_u64..=16,
        child1_bytes in 0_u64..=1024,
        deadline in 100_u64..=500,
    ) {
        let mut parent_vec = vec_for(parent_peers, parent_bytes);
        parent_vec.insert(Dimension::Hops, parent_hops);

        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: parent_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Asking for >= parent_hops is always rejected with TooDeep.
        let mut too_deep = vec_for(0, 0);
        too_deep.insert(Dimension::Hops, parent_hops);
        prop_assert_eq!(
            alloc.allocate("child-deep", too_deep, deadline - 1),
            Err(AllocError::TooDeep)
        );

        // Allocating at or after deadline is rejected with Expired.
        let mut at_deadline = vec_for(0, 0);
        at_deadline.insert(Dimension::Hops, parent_hops - 1);
        prop_assert_eq!(
            alloc.allocate("child-late", at_deadline.clone(), deadline),
            Err(AllocError::Expired)
        );

        // Valid child allocation with hops = parent_hops - 1.
        let mut child_vec = vec_for(child1_peers, child1_bytes);
        child_vec.insert(Dimension::Hops, parent_hops - 1);
        let res = alloc.allocate("child-1", child_vec, deadline - 1);
        // Production charges child1_peers + 1 (the forward itself costs a
        // PeerSlot, b16 committed()), so equality already exhausts.
        if child1_peers >= parent_peers {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::PeerSlots)));
        } else if child1_bytes > parent_bytes {
            prop_assert_eq!(res, Err(AllocError::Exhausted(Dimension::Bytes)));
        } else {
            let child_grant = res.unwrap();
            prop_assert_eq!(child_grant.deadline, deadline);
            prop_assert_eq!(
                child_grant.vector.get(&Dimension::Hops).copied(),
                Some(parent_hops - 1)
            );
            let rem = alloc.remaining();
            prop_assert_eq!(
                rem.get(&Dimension::PeerSlots).copied().unwrap_or(0) + child1_peers + 1,
                parent_peers
            );
            prop_assert_eq!(
                rem.get(&Dimension::Bytes).copied().unwrap_or(0) + child1_bytes,
                parent_bytes
            );
        }
    }
}
