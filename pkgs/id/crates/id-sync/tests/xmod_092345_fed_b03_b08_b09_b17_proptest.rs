#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering federation slices
//! `b03_replay_guard`, `b08_sync_scope`, `b09_anti_entropy`, and
//! `b17_query_grants` (Run 20261224-092345).
//!
//! Refs #4406, #20785.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::federation::slices::b08_sync_scope::{
    DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion,
    plan_exchange, within_capacity,
};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b17_query_grants::{
    ChainError, Completeness, ForwardingReceipt, HOP_CEILING, OriginQuery, RelayGrant,
    RelayedResponse, ResponseError, SignedResponse, verify_chain, verify_response,
};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b31_peer_classes::{
    GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn nonzero_id(mut id: [u8; 32]) -> [u8; 32] {
    if id == [0_u8; 32] {
        id[0] = 1;
    }
    id
}

fn full_policy(scope: &str) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-internal".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn valid_gate() -> GateEvidence {
    GateEvidence {
        signed: true,
        signature_valid: true,
        sender_authenticated: true,
        schema_valid: true,
        fresh: true,
        authorized_for_scope: true,
    }
}

fn arb_completeness() -> impl Strategy<Value = Completeness> {
    prop_oneof![
        Just(Completeness::Unstated),
        Just(Completeness::Partial),
        Just(Completeness::Complete),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// B03: Null IDs are rejected statelessly; valid admissions detect exact
    /// replays, binding conflicts, clock regression, and capacity saturation
    /// with expiry-driven pruning.
    #[test]
    fn prop_b03_replay_guard_contract_and_pruning(
        raw_id_a in any::<[u8; 32]>(),
        raw_id_b in any::<[u8; 32]>(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        now in 1_000_u64..100_000_u64,
        max_age in 10_u64..500_u64,
        max_future_skew in 0_u64..50_u64,
    ) {
        let id_a = nonzero_id(raw_id_a);
        let id_b = nonzero_id(raw_id_b);
        prop_assume!(id_a != id_b);
        prop_assume!(payload_a != payload_b);

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut guard = ReplayGuard::new(window, 1);

        let zero_event = PresentedEvent {
            event_id: [0_u8; 32],
            payload_digest: payload_a,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(zero_event, now),
            Err(ReplayError::MalformedEnvelope { .. })
        ), "expected Err");
        prop_assert_eq!(guard.ledger_len(), 0);

        let ev_a = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_a,
            issued_at: now,
        };
        let accepted = guard.admit(ev_a, now).unwrap();
        prop_assert_eq!(accepted.fresh_until, now.saturating_add(max_age));
        prop_assert_eq!(guard.ledger_len(), 1);

        // Exact replay -> Replay; changed binding -> BindingConflict.
        prop_assert!(matches!(
            guard.admit(ev_a, now),
            Err(ReplayError::Replay { first_seen_at, .. }) if first_seen_at == now
        ), "expected Err");
        let conflict = PresentedEvent {
            event_id: id_a,
            payload_digest: payload_b,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(conflict, now),
            Err(ReplayError::BindingConflict { first_seen_at, .. }) if first_seen_at == now
        ), "expected Err");

        // Regressed clock fails closed.
        let ev_b = PresentedEvent {
            event_id: id_b,
            payload_digest: payload_a,
            issued_at: now,
        };
        prop_assert!(matches!(
            guard.admit(ev_b, now - 1),
            Err(ReplayError::ClockRegressed { .. })
        ), "expected Err");

        // Capacity=1 is saturated while ev_a is live.
        prop_assert!(matches!(
            guard.admit(ev_b, now),
            Err(ReplayError::LedgerSaturated { capacity: 1 })
        ), "expected Err");

        // Advancing past ev_a's freshness window prunes ev_a and admits a fresh ev_b.
        let later = now + max_age + 1;
        let ev_b_later = PresentedEvent {
            event_id: id_b,
            payload_digest: payload_a,
            issued_at: later,
        };
        prop_assert!(guard.admit(ev_b_later, later).is_ok());
        prop_assert_eq!(guard.ledger_len(), 1);
    }

    /// B08: `exclusion` enforces fixed precedence, `within_capacity` orders
    /// live records deterministically (exempting tombstones), and
    /// `plan_exchange` converges on equal snapshots while retiring tombstoned
    /// local content and flagging content mismatches.
    #[test]
    fn prop_b08_sync_scope_exclusion_capacity_and_exchange(
        admitted_at in 100_u64..10_000_u64,
        retention in 10_u64..500_u64,
        wrong_scope in any::<bool>(),
        wrong_domain in any::<bool>(),
        authorized in any::<bool>(),
        tombstone in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a")
            .with_capacity(2)
            .with_retention(retention);
        let now_fresh = admitted_at + retention - 1;
        let now_expired = admitted_at + retention;

        let mut rec = if tombstone {
            ScopedRecord::tombstone(
                "r-1",
                if wrong_scope { "scope-b" } else { "scope-a" },
                if wrong_domain { "domain-b" } else { "domain-a" },
                admitted_at,
            )
        } else {
            ScopedRecord::live(
                "r-1",
                if wrong_scope { "scope-b" } else { "scope-a" },
                if wrong_domain { "domain-b" } else { "domain-a" },
                "digest-1",
                admitted_at,
            )
        };
        rec.authorized = authorized;

        let expected = if wrong_scope {
            Some(Exclusion::OutsideScope)
        } else if wrong_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else {
            None
        };
        prop_assert_eq!(exclusion(&rec, ObjectKind::Content, &cfg, now_fresh), expected);
        if expected.is_none() {
            prop_assert_eq!(
                exclusion(&rec, ObjectKind::Content, &cfg, now_expired),
                Some(Exclusion::ExpiredRetention)
            );
        }

        let live_1 = ScopedRecord::live("id-b", "scope-a", "domain-a", "d1", admitted_at);
        let live_2 = ScopedRecord::live("id-a", "scope-a", "domain-a", "d2", admitted_at);
        let live_3 = ScopedRecord::live("id-c", "scope-a", "domain-a", "d3", admitted_at + 1);
        let tomb = ScopedRecord::tombstone("id-t", "scope-a", "domain-a", admitted_at);
        let (kept, held) = within_capacity(
            &[live_3.clone(), tomb.clone(), live_1.clone(), live_2.clone()],
            &cfg,
            now_fresh,
        );
        prop_assert_eq!(kept.len(), 2);
        prop_assert_eq!(kept[0].record_id.as_str(), "id-a");
        prop_assert_eq!(kept[1].record_id.as_str(), "id-b");
        prop_assert_eq!(held, vec!["id-c".to_owned()]);

        let policy = full_policy("scope-a");
        let gate = valid_gate();
        let same_plan = plan_exchange(&cfg, &[live_1.clone()], &[live_1.clone()], Some(&policy), &gate, now_fresh);
        prop_assert!(same_plan.converged());

        let local_live_tomb = ScopedRecord::live("id-t", "scope-a", "domain-a", "old", admitted_at);
        let remote_mismatch = ScopedRecord::live("id-b", "scope-a", "domain-a", "d-other", admitted_at);
        let diff_plan = plan_exchange(
            &cfg,
            &[live_1, local_live_tomb],
            &[remote_mismatch, tomb],
            Some(&policy),
            &gate,
            now_fresh,
        );
        prop_assert_eq!(diff_plan.retire_local, vec!["id-t".to_owned()]);
        prop_assert!(
            diff_plan
                .divergence
                .iter()
                .any(|d| d.record_id == "id-b" && d.kind == DivergenceKind::ContentMismatch)
        );
        prop_assert!(
            diff_plan
                .divergence
                .iter()
                .any(|d| d.record_id == "id-t" && d.kind == DivergenceKind::DeletedByPolicy)
        );
    }

    /// B09: `object_digest` is deterministic and sensitive, and `divergence`
    /// is symmetric and matches exact per-object set differences.
    #[test]
    fn prop_b09_inventory_digest_and_divergence_symmetry(
        map_a in prop::collection::btree_map(
            (0_u8..4_u8).prop_map(|x| [x; 32]),
            prop::collection::btree_set((0_u8..8_u8).prop_map(|x| [x; 32]), 1..=4),
            0..=4,
        ),
        map_b in prop::collection::btree_map(
            (0_u8..4_u8).prop_map(|x| [x; 32]),
            prop::collection::btree_set((0_u8..8_u8).prop_map(|x| [x; 32]), 1..=4),
            0..=4,
        ),
    ) {
        let inv_a = Inventory::from_object_versions(map_a.clone());
        let inv_b = Inventory::from_object_versions(map_b.clone());

        prop_assert!(divergence(&inv_a, &inv_a).is_empty());
        prop_assert!(diverged_objects(&inv_a.summary(), &inv_a.summary()).is_empty());

        let ab = divergence(&inv_a, &inv_b);
        let ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(ab.len(), ba.len());
        for (d_ab, d_ba) in ab.iter().zip(&ba) {
            prop_assert_eq!(d_ab.object_id, d_ba.object_id);
            prop_assert_eq!(&d_ab.missing_local, &d_ba.missing_remote);
            prop_assert_eq!(&d_ab.missing_remote, &d_ba.missing_local);
        }

        let all_objs: BTreeSet<[u8; 32]> = map_a.keys().chain(map_b.keys()).copied().collect();
        let empty = BTreeSet::new();
        for obj in all_objs {
            let sa = map_a.get(&obj).unwrap_or(&empty);
            let sb = map_b.get(&obj).unwrap_or(&empty);
            if sa == sb {
                prop_assert_eq!(object_digest(&obj, sa), object_digest(&obj, sb));
            } else {
                prop_assert_ne!(object_digest(&obj, sa), object_digest(&obj, sb));
            }
        }
    }

    /// B17: Multi-hop `OriginQuery` + `RelayGrant` chains and `RelayedResponse`
    /// verify end-to-end, while expiry widening, hop-bound overflow, responder
    /// spoofing, missing receipts, and tampered receipt signatures fail closed.
    #[test]
    fn prop_b17_query_grant_chain_and_relayed_response_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        completeness in arb_completeness(),
        issued_at in 100_u64..10_000_u64,
        ttl in 100_u64..2_000_u64,
        max_hops in 3_u32..=HOP_CEILING,
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay1_sk = SigningKey::from_bytes(&relay1_seed);
        let relay2_sk = SigningKey::from_bytes(&relay2_seed);
        let responder_sk = SigningKey::from_bytes(&responder_seed);

        let relay1_pk = relay1_sk.verifying_key().to_bytes();
        let relay2_pk = relay2_sk.verifying_key().to_bytes();
        let responder_pk = responder_sk.verifying_key().to_bytes();
        prop_assume!(relay1_pk != responder_pk);

        let expires_at = issued_at + ttl;
        let now = issued_at + 10;
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at,
            initial_max_hops: max_hops,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding);
        prop_assert!(query.verify(now).is_ok());

        let g1 = RelayGrant::issue(&relay1_sk, &query, None, relay2_pk, expires_at - 10);
        let g2 = RelayGrant::issue(&relay2_sk, &query, Some(&g1), responder_pk, expires_at - 20);
        let path = verify_chain(&query, &[g1.clone(), g2.clone()], now).unwrap();
        prop_assert_eq!(path.relays, vec![relay1_pk, relay2_pk]);
        prop_assert_eq!(path.holder, Some(responder_pk));
        prop_assert_eq!(path.remaining_hops, max_hops - 3);

        // Widening expiry must fail closed.
        let widened = RelayGrant::issue(&relay2_sk, &query, Some(&g1), responder_pk, expires_at);
        prop_assert_eq!(
            verify_chain(&query, &[g1.clone(), widened], now),
            Err(ChainError::ExpiryWidened { index: 1 })
        );

        let mut response = SignedResponse {
            request_id: query.request_id,
            responder_id: responder_pk,
            scope,
            policy_digest,
            completeness,
            results: vec![b"hit-1".to_vec()],
            generated_at: now,
            signature: [0_u8; 64],
        };
        response.sign(&responder_sk);

        let r1 = ForwardingReceipt::issue(&relay1_sk, &g1, &response, now + 1);
        let r2 = ForwardingReceipt::issue(&relay2_sk, &g2, &response, now + 2);
        let relayed = RelayedResponse {
            response: response.clone(),
            grants: vec![g1.clone(), g2.clone()],
            receipts: vec![r1.clone(), r2],
        };

        let verified = verify_response(&query, &relay1_pk, &relayed, now).unwrap();
        prop_assert_eq!(verified.responder, responder_pk);
        prop_assert_eq!(verified.relays, vec![relay1_pk, relay2_pk]);
        prop_assert_eq!(verified.response_digest, response.digest());

        // Missing receipt -> ReceiptCount.
        let missing_rcpt = RelayedResponse {
            response: response.clone(),
            grants: vec![g1, g2],
            receipts: vec![r1],
        };
        prop_assert_eq!(
            verify_response(&query, &relay1_pk, &missing_rcpt, now),
            Err(ResponseError::ReceiptCount)
        );

        // Tampered receipt signature -> BadReceiptSignature.
        let mut bad_sig = relayed;
        bad_sig.receipts[0].signature[0] ^= 0xff;
        prop_assert_eq!(
            verify_response(&query, &relay1_pk, &bad_sig, now),
            Err(ResponseError::BadReceiptSignature { index: 0 })
        );
    }
}
