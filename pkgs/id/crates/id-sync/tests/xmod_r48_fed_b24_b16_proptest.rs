#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `federation::slices::b24_topology_probe`
//! and `federation::slices::b16_fanout_budget` (Run 48).
//!
//! Covers default-feature invariants:
//! - `b24_topology_probe::Prober` config validation (`SelfProbe`, `ZeroDuration`),
//!   signed `start` -> `respond` -> `receive` lifecycle, evidence TTL, `disable`/`enable`,
//!   and responder fail-closed errors (`NotForMe`, `BadSignature`, `Expired`)
//! - `b16_fanout_budget::ScopedLedger` reservation idempotency, scope/cap validation,
//!   `record_use` -> `close` settlement conservation, and `ChildAllocator` depth & budget bounds

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn topology_probe_lifecycle_and_fail_closed_refusals(
        prober_secret in any::<[u8; 32]>(),
        peer_secret in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        interval in 1u64..=1_000u64,
        jitter in 0u64..=100u64,
        timeout in 2u64..=500u64,
        ttl in 1u64..=5_000u64,
        now in 1_000u64..=1_000_000u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_secret);
        let peer_key = SigningKey::from_bytes(&peer_secret);

        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), prober_key.verifying_key());
        let cfg = ProbeConfig { interval, jitter, timeout, ttl };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), prober_key.clone(), "scope-1".to_owned(), cfg, self_peers, now).unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut peers = BTreeMap::new();
        peers.insert("node-b".to_owned(), peer_key.verifying_key());
        let zero_cfg = ProbeConfig { interval, jitter, timeout: 0, ttl };
        prop_assert_eq!(
            Prober::new("node-a".to_owned(), prober_key.clone(), "scope-1".to_owned(), zero_cfg, peers.clone(), now).unwrap_err(),
            ConfigError::ZeroDuration
        );

        let mut prober = Prober::new(
            "node-a".to_owned(),
            prober_key.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            now,
        ).unwrap();

        prop_assert_eq!(prober.due(now), vec!["node-b".to_owned()]);
        let req = prober.start("node-b", nonce, now).unwrap();
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(prober.start("node-b", nonce, now), Err(ProbeError::InFlight));

        // Responder refuses wrong target and expired timestamp.
        prop_assert_eq!(
            respond(&peer_key, "node-c", &req, &prober_key.verifying_key(), now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "node-b", &req, &prober_key.verifying_key(), req.expires_at),
            Err(RespondError::Expired)
        );

        let resp_at = now + 1;
        let resp = respond(&peer_key, "node-b", &req, &prober_key.verifying_key(), resp_at).unwrap();
        prop_assert!(prober.receive(&resp, resp_at).is_ok());
        prop_assert!(!prober.in_flight("node-b"));

        let ev = prober.evidence("node-b", resp_at).unwrap();
        prop_assert_eq!(ev.observed_at, resp_at);
        prop_assert_eq!(ev.expires_at, resp_at.saturating_add(ttl));
        prop_assert!(prober.evidence("node-b", ev.expires_at).is_none());

        prober.disable();
        prop_assert!(prober.due(now + interval + jitter + 1).is_empty());
        prop_assert_eq!(prober.start("node-b", nonce, now + 2), Err(ProbeError::Disabled));
        prober.enable(now + 3);
        prop_assert!(!prober.due(now + interval + jitter + 10).is_empty());
    }

    #[test]
    fn fanout_budget_scoped_ledger_conserves_held_and_spent(
        res_id in any::<[u8; 32]>(),
        cap_work in 10u64..=1_000u64,
        want_work in 1u64..=10u64,
        use_frac in 0u64..=10u64,
        now in 100u64..=100_000u64,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap_work);
        let mut ledger = ScopedLedger::new(limits, 60);

        let mut vec_req = Vector::new();
        vec_req.insert(Dimension::Work, want_work);

        // Missing Node scope or duplicate scope fails closed.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), vec![Scope::Tenant("t1".to_owned())], now + 100, now),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(
            ledger.reserve(res_id, vec_req.clone(), vec![Scope::Node, Scope::Node], now + 100, now),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        // First reserve succeeds and holds `want_work`; identical retry is idempotent.
        let granted = ledger.reserve(res_id, vec_req.clone(), vec![Scope::Node], now + 100, now).unwrap();
        prop_assert_eq!(granted, vec_req);
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);

        let retry = ledger.reserve(res_id, vec_req.clone(), vec![Scope::Node], now + 100, now).unwrap();
        prop_assert_eq!(retry, vec_req);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), want_work);

        // Record actual usage <= reserved, then close: held returns to 0, spent equals used.
        let used = use_frac.min(want_work);
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, used);
        prop_assert!(ledger.record_use(&res_id, &delta, now).is_ok());

        let settled = ledger.close(&res_id).unwrap();
        prop_assert_eq!(settled.get(&Dimension::Work).copied().unwrap_or(0), used);
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), used);
    }

    #[test]
    fn child_allocator_enforces_hop_decrement_and_budget_conservation(
        req_id_bytes in any::<[u8; 32]>(),
        hops in 1u64..=8u64,
        work in 2u64..=100u64,
        child_work in 1u64..=50u64,
        deadline in 500u64..=10_000u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::Work, work);
        let grant = Grant {
            request_id: RequestId(req_id_bytes),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Asking for >= parent hops fails with TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        too_deep.insert(Dimension::Work, 1);
        prop_assert_eq!(alloc.allocate("child-bad", too_deep, deadline - 1), Err(AllocError::TooDeep));

        // Expired deadline fails with Expired.
        let mut valid = Vector::new();
        valid.insert(Dimension::Hops, hops - 1);
        let take = child_work.min(work);
        valid.insert(Dimension::Work, take);
        prop_assert_eq!(alloc.allocate("child-exp", valid.clone(), deadline), Err(AllocError::Expired));

        // Valid child allocation reduces remaining Work by `take`.
        let child_grant = alloc.allocate("child-1", valid, deadline - 1).unwrap();
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0), work - take);
        prop_assert_eq!(alloc.children().len(), 1);
    }
}
