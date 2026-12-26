//! Cross-module property-based tests for federation slices `b16_fanout_budget`,
//! `b06_rejection_events`, and `b01_key_lifecycle` (Run 20261224-131907, Refs #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

use id_sync::federation::slices::b01_key_lifecycle::{KeyLineage, LifecycleError};
use id_sync::federation::slices::b06_rejection_events::{
    GENESIS, ObservedGate, policy_digest, verify_chain,
};
use id_sync::federation::slices::b16_fanout_budget::{
    BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};

proptest! {
    #[test]
    fn b16_scoped_ledger_reserve_use_close_conserves_budget(
        res_id in any::<[u8; 32]>(),
        req_id in any::<[u8; 32]>(),
        limit_work in 10_u64..1_000_u64,
        reserve_work in 1_u64..10_u64,
        use_work in 0_u64..10_u64,
        now in 100_u64..10_000_u64,
        ttl in 10_u64..1_000_u64,
    ) {
        let use_amount = use_work.min(reserve_work);
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), limit_work);
        limits.insert((Scope::Query(RequestId(req_id)), Dimension::Work), limit_work);

        let mut ledger = ScopedLedger::new(limits, 60);
        let mut vec = Vector::new();
        vec.insert(Dimension::Work, reserve_work);

        // Missing Scope::Node must be rejected.
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), vec![Scope::Query(RequestId(req_id))], now + ttl, now),
            Err(BudgetError::MissingNodeScope)
        );

        let scopes = vec![Scope::Node, Scope::Query(RequestId(req_id))];
        ledger.reserve(res_id, vec, scopes, now + ttl, now).unwrap();
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserve_work);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);

        let mut delta = Vector::new();
        delta.insert(Dimension::Work, use_amount);
        ledger.record_use(&res_id, &delta, now).unwrap();
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amount);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserve_work - use_amount);

        let refund = ledger.close(&res_id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied().unwrap_or(0), reserve_work - use_amount);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amount);
    }

    #[test]
    fn b16_child_allocator_decrements_hops_and_bounds_children(
        req_id in any::<[u8; 32]>(),
        hops in 1_u64..8_u64,
        work in 10_u64..500_u64,
        child_work in 1_u64..10_u64,
        now in 100_u64..10_000_u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::Work, work);
        grant_vec.insert(Dimension::PeerSlots, 2);

        let grant = Grant {
            request_id: RequestId(req_id),
            vector: grant_vec,
            deadline: now + 100,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert!(alloc.can_forward(now));
        prop_assert_eq!(alloc.remaining_hops(), hops);

        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops - 1);
        child_vec.insert(Dimension::Work, child_work);
        let child_grant = alloc.allocate("peer-a", child_vec, now).unwrap();
        prop_assert_eq!(child_grant.vector.get(&Dimension::Hops).copied(), Some(hops - 1));
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied(), Some(work - child_work));
    }

    #[test]
    fn b06_observed_gate_chains_rejections_verifiably(
        key_bytes in any::<[u8; 32]>(),
        event_a in any::<[u8; 32]>(),
        event_b in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..48),
        now in 1_000_u64..100_000_u64,
    ) {
        prop_assume!(event_a != event_b);

        let signing_key = SigningKey::from_bytes(&key_bytes);
        let mut scopes = BTreeSet::new();
        scopes.insert("world.sync".to_owned());
        let auth = SignerAuthorization {
            identity: "peer-1".to_owned(),
            verifying_key: signing_key.verifying_key().to_bytes(),
            scopes,
        };
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };

        let expected_policy = policy_digest(&[auth.clone()], freshness);
        let mut gate = ObservedGate::new(vec![auth], freshness);
        prop_assert_eq!(gate.policy_digest(), expected_policy);
        prop_assert_eq!(gate.log().head(), GENESIS);

        // Two rejections: unsigned + unauthorized scope.
        let mut unsigned = sign_envelope(&signing_key, "peer-1", "world.sync", &payload, event_a, now);
        unsigned.signature = None;
        prop_assert!(gate.admit(IngressPath::Remote, &unsigned, now).is_err());

        let wrong_scope = sign_envelope(&signing_key, "peer-1", "other.scope", &payload, event_b, now);
        prop_assert!(gate.admit(IngressPath::Internal, &wrong_scope, now).is_err());

        prop_assert_eq!(gate.log().len(), 2);
        prop_assert!(gate.log().verify_chain().is_ok());
        prop_assert!(verify_chain(gate.log().events()).is_ok());

        let snap = gate.snapshot();
        prop_assert_eq!(snap.total_rejections, 2);
        prop_assert_eq!(snap.unsigned_rejections, 1);
        prop_assert_eq!(snap.head_digest, gate.log().head());
    }

    #[test]
    fn b01_key_lineage_rotation_preserves_historical_attribution(
        key1_bytes in any::<[u8; 32]>(),
        key2_bytes in any::<[u8; 32]>(),
        msg in prop::collection::vec(any::<u8>(), 1..64),
        enroll_at in 100_u64..10_000_u64,
        rot_delta in 1_u64..1_000_u64,
        overlap in 1_u64..500_u64,
    ) {
        let sk1 = SigningKey::from_bytes(&key1_bytes);
        let sk2 = SigningKey::from_bytes(&key2_bytes);
        let vk1 = sk1.verifying_key().to_bytes();
        let vk2 = sk2.verifying_key().to_bytes();
        prop_assume!(vk1 != vk2);

        let mut lineage = KeyLineage::new();
        prop_assert_eq!(lineage.enroll(vk1, enroll_at), Ok(1));
        prop_assert_eq!(lineage.enroll(vk2, enroll_at + 1), Err(LifecycleError::AlreadyEnrolled));

        let rot_at = enroll_at + rot_delta;
        prop_assert_eq!(lineage.rotate(vk2, rot_at, overlap), Ok(2));

        // Duplicate key rotation must fail.
        prop_assert_eq!(
            lineage.rotate(vk1, rot_at + 1, overlap),
            Err(LifecycleError::DuplicateKey)
        );

        let sig1 = sk1.sign(&msg).to_bytes();
        let sig2 = sk2.sign(&msg).to_bytes();

        // Historical signature by gen 1 at enroll_at still verifies and attributes to gen 1.
        let attr1 = lineage.verify_at(&vk1, &msg, &sig1, enroll_at).unwrap();
        prop_assert_eq!(attr1.generation, 1);

        // During overlap window, both gen 1 and gen 2 are active.
        let snap_overlap = lineage.snapshot_at(rot_at);
        prop_assert!(snap_overlap.in_overlap_window);
        prop_assert_eq!(snap_overlap.active_at_count, 2);

        let attr2 = lineage.verify_at(&vk2, &msg, &sig2, rot_at).unwrap();
        prop_assert_eq!(attr2.generation, 2);

        // After overlap expiry, gen 1 is no longer valid for new signatures.
        let after_overlap = rot_at.saturating_add(overlap).saturating_add(1);
        prop_assert!(matches!(
            lineage.verify_at(&vk1, &msg, &sig1, after_overlap),
            Err(LifecycleError::KeyNotValidAtTime { generation: 1, .. })
        ), "expected Err");
    }
}
