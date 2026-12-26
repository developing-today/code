#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based integration tests for `b15_peer_priority`,
//! `b16_fanout_budget`, and `b18_query_privacy` in `id-sync`.
//!
//! Covers peer-priority partitioning and down-peer demotion, local-first
//! search invariants, multi-scope fanout budget reservation conservation,
//! child-allocator hop decrement rules, and query privacy policy/gate checks.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, StopReason, plan,
};
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn queryable_policy(peer_id: &str, class: PeerClass, expires_at: Option<u64>) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::SendData);
    operations.insert(Operation::AcceptData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations,
        relay_granted: false,
        scope: "scope-q".to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at,
    }
}

proptest! {
    #[test]
    fn prop_b15_plan_partitions_remotes_and_demotes_down_peers(
        request_id in any::<[u8; 32]>(),
        priorities in prop::collection::vec(0_u32..50_u32, 2..10),
        down_mask in any::<u16>(),
        now in 100_u64..1000_u64,
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        let mut advice = RoutingAdvice::default();

        for (i, &prio) in priorities.iter().enumerate() {
            let pid = format!("peer-{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: prio,
            });
            policies.insert(pid.clone(), queryable_policy(&pid, PeerClass::FullyTrusted, None));
            if (down_mask & (1_u16 << (i % 16))) != 0 {
                advice.down.insert(pid);
            }
        }
        // Add one duplicate, one send-only, one expired, and one disabled peer.
        remotes.push(RemoteEntry {
            peer_id: "peer-0".to_owned(),
            priority: 0,
        });
        remotes.push(RemoteEntry {
            peer_id: "send-only".to_owned(),
            priority: 0,
        });
        policies.insert(
            "send-only".to_owned(),
            queryable_policy("send-only", PeerClass::SendOnly, None),
        );
        remotes.push(RemoteEntry {
            peer_id: "expired".to_owned(),
            priority: 0,
        });
        policies.insert(
            "expired".to_owned(),
            queryable_policy("expired", PeerClass::FullyTrusted, Some(now)),
        );
        remotes.push(RemoteEntry {
            peer_id: "disabled".to_owned(),
            priority: 0,
        });
        policies.insert(
            "disabled".to_owned(),
            queryable_policy("disabled", PeerClass::FullyTrusted, None),
        );
        disabled.insert("disabled".to_owned());

        let planned = plan(RequestId(request_id), &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(planned.eligible_count() + planned.skipped_count(), remotes.len());
        prop_assert!(planned.skipped.contains(&("peer-0".to_owned(), SkipReason::DuplicateEntry)));
        prop_assert!(
            planned
                .skipped
                .contains(&("send-only".to_owned(), SkipReason::ClassForbidsQuery))
        );
        prop_assert!(
            planned
                .skipped
                .contains(&("expired".to_owned(), SkipReason::PolicyNotInForce))
        );
        prop_assert!(planned.skipped.contains(&("disabled".to_owned(), SkipReason::Disabled)));

        // Every healthy peer appears strictly before every down peer.
        let mut seen_down = false;
        for peer in &planned.order {
            let is_down = advice.down.contains(peer);
            if is_down {
                seen_down = true;
            } else {
                prop_assert!(!seen_down, "healthy peer appeared after down peer");
            }
        }
    }

    #[test]
    fn prop_b15_search_enforces_local_first_and_deadline(
        request_id in any::<[u8; 32]>(),
        deadline in 10_u64..1000_u64,
    ) {
        let mut policies = BTreeMap::new();
        policies.insert(
            "p1".to_owned(),
            queryable_policy("p1", PeerClass::FullyTrusted, None),
        );
        let remotes = vec![RemoteEntry {
            peer_id: "p1".to_owned(),
            priority: 1,
        }];
        let planned = plan(RequestId(request_id), &remotes, &policies, &BTreeSet::new(), None, 0);
        let mut search = Search::new(planned, 5, true, deadline);

        prop_assert_eq!(search.next(0), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );
        prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));
        prop_assert!(search.is_stopped());
    }

    #[test]
    fn prop_b16_ledger_reserve_use_close_conserves_budget(
        res_id in any::<[u8; 32]>(),
        cap_slots in 1_u64..50_u64,
        cap_bytes in 100_u64..10_000_u64,
        want_slots in 1_u64..50_u64,
        want_bytes in 1_u64..10_000_u64,
        use_frac in 0_u64..=100_u64,
        now in 0_u64..500_u64,
    ) {
        let want_slots = want_slots.min(cap_slots);
        let want_bytes = want_bytes.min(cap_bytes);
        let tenant = Scope::Tenant("t1".to_owned());

        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::PeerSlots), cap_slots);
        limits.insert((Scope::Node, Dimension::Bytes), cap_bytes);
        limits.insert((tenant.clone(), Dimension::PeerSlots), cap_slots);
        limits.insert((tenant.clone(), Dimension::Bytes), cap_bytes);

        let mut ledger = ScopedLedger::new(limits, 10);
        let mut vec = Vector::new();
        vec.insert(Dimension::PeerSlots, want_slots);
        vec.insert(Dimension::Bytes, want_bytes);

        // Missing Scope::Node must be rejected.
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), vec![tenant.clone()], now + 50, now),
            Err(BudgetError::MissingNodeScope)
        );

        let scopes = vec![Scope::Node, tenant.clone()];
        let expires_at = now + 50;
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), scopes.clone(), expires_at, now),
            Ok(vec.clone())
        );
        // Idempotent retry succeeds; conflicting binding fails.
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), scopes.clone(), expires_at, now),
            Ok(vec.clone())
        );
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), scopes, expires_at + 1, now),
            Err(BudgetError::BindingConflict)
        );

        let spend_slots = (want_slots * use_frac) / 100;
        let spend_bytes = (want_bytes * use_frac) / 100;
        let mut delta = Vector::new();
        delta.insert(Dimension::PeerSlots, spend_slots);
        delta.insert(Dimension::Bytes, spend_bytes);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));

        prop_assert_eq!(
            ledger.held(&Scope::Node, Dimension::PeerSlots)
                + ledger.spent(&Scope::Node, Dimension::PeerSlots),
            want_slots
        );
        prop_assert_eq!(
            ledger.held(&tenant, Dimension::Bytes) + ledger.spent(&tenant, Dimension::Bytes),
            want_bytes
        );

        let refund = ledger.close(&res_id).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(
            refund.get(&Dimension::PeerSlots).copied().unwrap_or(0),
            want_slots - spend_slots
        );
        prop_assert_eq!(
            refund.get(&Dimension::Bytes).copied().unwrap_or(0),
            want_bytes - spend_bytes
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
        prop_assert_eq!(
            ledger.available(&Scope::Node, Dimension::Bytes),
            Some(cap_bytes - spend_bytes)
        );
    }

    #[test]
    fn prop_b16_child_allocator_enforces_hop_decrement_and_expiry(
        req_id in any::<[u8; 32]>(),
        hops in 1_u64..8_u64,
        bytes in 10_u64..1000_u64,
        deadline in 20_u64..500_u64,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::Bytes, bytes);
        // Every allocation costs the parent one peer slot for the
        // forward itself, so the grant must carry PeerSlots.
        grant_vec.insert(Dimension::PeerSlots, 4);
        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_id),
            vector: grant_vec,
            deadline,
        });

        // Requesting child hops >= parent hops must fail with TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        too_deep.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            alloc.allocate("child-bad", too_deep, 0),
            Err(AllocError::TooDeep)
        );

        // Requesting strictly fewer hops and bounded bytes succeeds before deadline.
        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops - 1);
        child_vec.insert(Dimension::Bytes, bytes / 2);
        let granted = alloc.allocate("child-ok", child_vec.clone(), 0).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(granted.vector, child_vec);
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Bytes).copied().unwrap_or(0),
            bytes - (bytes / 2)
        );

        // At or after deadline, further allocation fails with Expired.
        let mut late_vec = Vector::new();
        late_vec.insert(Dimension::Hops, hops - 1);
        late_vec.insert(Dimension::Bytes, 1);
        prop_assert_eq!(
            alloc.allocate("child-late", late_vec, deadline),
            Err(AllocError::Expired)
        );
    }

    #[test]
    fn prop_b18_privacy_policy_release_and_gate_invariants(
        request_id in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        peer_ok in any::<[u8; 32]>(),
        peer_denied in any::<[u8; 32]>(),
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        now in 100_u64..10_000_u64,
        ttl in 1_u64..10_000_u64,
    ) {
        prop_assume!(peer_ok != peer_denied);
        let scope = b"shared-scope".to_vec();

        // Retention above ceiling must be rejected.
        let mut bad_scopes = BTreeMap::new();
        let mut recipients = BTreeSet::new();
        recipients.insert(peer_ok);
        let all_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();
        bad_scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: recipients.clone(),
                fields: all_fields.clone(),
                retention_secs: MAX_RETENTION_SECS + 1,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert!(matches!(
            PrivacyPolicy::new(bad_scopes),
            Err(PolicyError::RetentionAboveCeiling { .. })
        ), "expected Err(PolicyError::RetentionAboveCeiling)");

        // Valid policy with Accepted decision and all fields.
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients,
                fields: all_fields,
                retention_secs,
                relay: true,
                decision: Decision::Accepted,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: RequestId(request_id),
            origin,
            scope,
            terms: b"hello".to_vec(),
            limit: Some(10),
            expires_at,
        };

        // Expired query is rejected.
        prop_assert_eq!(
            release(&policy, &query, &[peer_ok, peer_denied], expires_at),
            Err(ReleaseError::Expired)
        );

        let rel = release(&policy, &query, &[peer_ok, peer_denied], now).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(rel.sends.contains_key(&peer_ok));
        prop_assert_eq!(rel.withheld.get(&peer_denied), Some(&Withheld::NotAuthorized));
        let disc = rel.sends.get(&peer_ok).unwrap();
        prop_assert!(disc.retain_until <= expires_at);

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.send(peer_denied, disc, now), Err(GateError::NotReleased));
        prop_assert_eq!(gate.send(peer_ok, disc, expires_at), Err(GateError::Expired));

        let mut tampered = disc.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(peer_ok, &tampered, now), Err(GateError::Mismatch));

        prop_assert_eq!(gate.send(peer_ok, disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
