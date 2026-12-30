#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for federation slices `b09_anti_entropy`,
//! `b15_peer_priority`, and `b29_receipt_contradiction`.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b29_receipt_contradiction::{CommitmentBody, RecipientSet};
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: ops,
        relay_granted: false,
        scope: "scope-1".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b09_inventory_digest_order_independence_and_divergence_symmetry(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        ev_shared in any::<[u8; 32]>(),
        ev_local_only in any::<[u8; 32]>(),
        ev_remote_only in any::<[u8; 32]>(),
    ) {
        prop_assume!(obj_a != obj_b);
        prop_assume!(ev_shared != ev_local_only && ev_shared != ev_remote_only && ev_local_only != ev_remote_only);

        let mut set1 = BTreeSet::new();
        set1.insert(ev_shared);
        set1.insert(ev_local_only);

        let mut set2 = BTreeSet::new();
        set2.insert(ev_local_only);
        set2.insert(ev_shared);
        prop_assert_eq!(object_digest(&obj_a, &set1), object_digest(&obj_a, &set2));

        let mut local_map = BTreeMap::new();
        local_map.insert(obj_a, set1);
        let mut remote_set_a = BTreeSet::new();
        remote_set_a.insert(ev_shared);
        remote_set_a.insert(ev_remote_only);
        let mut remote_map = BTreeMap::new();
        remote_map.insert(obj_a, remote_set_a);
        let mut remote_set_b = BTreeSet::new();
        remote_set_b.insert(ev_remote_only);
        remote_map.insert(obj_b, remote_set_b);

        let inv_l = Inventory::from_object_versions(local_map);
        let inv_r = Inventory::from_object_versions(remote_map);

        // Identical inventories have zero divergence.
        prop_assert!(divergence(&inv_l, &inv_l).is_empty());
        prop_assert!(diverged_objects(&inv_l.summary(), &inv_l.summary()).is_empty());

        // Divergence between inv_l and inv_r is symmetric when local/remote are swapped.
        let div_lr = divergence(&inv_l, &inv_r);
        let div_rl = divergence(&inv_r, &inv_l);
        prop_assert_eq!(div_lr.len(), div_rl.len());
        for (fwd, rev) in div_lr.iter().zip(div_rl.iter()) {
            prop_assert_eq!(fwd.object_id, rev.object_id);
            prop_assert_eq!(&fwd.missing_local, &rev.missing_remote);
            prop_assert_eq!(&fwd.missing_remote, &rev.missing_local);
        }
    }

    #[test]
    fn b15_plan_priority_ordering_skip_reasons_and_search_local_first(
        req_id in any::<[u8; 32]>(),
        p_fast in 1u32..50u32,
        p_slow in 51u32..100u32,
        res_id in any::<[u8; 32]>(),
        now in 100u64..1000u64,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "peer-slow".to_owned(), priority: p_slow },
            RemoteEntry { peer_id: "peer-fast".to_owned(), priority: p_fast },
            RemoteEntry { peer_id: "peer-fast".to_owned(), priority: p_fast }, // duplicate
            RemoteEntry { peer_id: "peer-nopolicy".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-disabled".to_owned(), priority: 0 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("peer-slow".to_owned(), make_policy("peer-slow", PeerClass::FullyTrusted, Some(0), None));
        policies.insert("peer-fast".to_owned(), make_policy("peer-fast", PeerClass::FullyTrusted, Some(0), None));
        policies.insert("peer-disabled".to_owned(), make_policy("peer-disabled", PeerClass::FullyTrusted, Some(0), None));

        let mut disabled = BTreeSet::new();
        disabled.insert("peer-disabled".to_owned());

        let mut advice = RoutingAdvice::default();
        advice.down.insert("peer-fast".to_owned());

        // Because peer-fast is marked down in routing advice, healthy peer-slow is ordered ahead of it.
        let p = plan(RequestId(req_id), &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(p.order.clone(), vec!["peer-slow".to_owned(), "peer-fast".to_owned()]);
        prop_assert!(p.skipped.contains(&("peer-fast".to_owned(), SkipReason::DuplicateEntry)));
        prop_assert!(p.skipped.contains(&("peer-nopolicy".to_owned(), SkipReason::NoPolicy)));
        prop_assert!(p.skipped.contains(&("peer-disabled".to_owned(), SkipReason::Disabled)));

        // Search requires local answer before consulting remotes.
        let mut search = Search::new(p, 1, true, now + 100);
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));

        search.record_local(Answer::NotFound).unwrap();
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));
        prop_assert_eq!(search.next(now).unwrap(), Next::Ask("peer-slow".to_owned()));

        let mut found = BTreeSet::new();
        found.insert(res_id);
        search.record_remote("peer-slow", Answer::Found(found)).unwrap();
        // stop_at_limit = true with limit = 1 stops immediately after peer-slow satisfies limit.
        prop_assert_eq!(search.next(now + 1).unwrap(), Next::Stop(StopReason::LimitReached));
        let out = search.outcome();
        prop_assert!(out.results.contains_key(&res_id));
        prop_assert_eq!(out.not_asked, vec!["peer-fast".to_owned()]);
    }

    #[test]
    fn b29_recipient_set_exact_order_independence_and_commitment_canonical_bytes(
        k1 in any::<[u8; 32]>(),
        k2 in any::<[u8; 32]>(),
        k3 in any::<[u8; 32]>(),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        authorization in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        signer_key in any::<[u8; 32]>(),
        issued_at in 10u64..1000u64,
    ) {
        prop_assume!(k1 != k2 && k2 != k3 && k1 != k3);
        let rs_fwd = RecipientSet::Exact(vec![k1, k2]);
        let rs_rev = RecipientSet::Exact(vec![k2, k1]);

        prop_assert_eq!(rs_fwd.root(), rs_rev.root());
        prop_assert!(rs_fwd.contains(&k1));
        prop_assert!(rs_fwd.contains(&k2));
        prop_assert!(!rs_fwd.contains(&k3));

        let body_a = CommitmentBody {
            transfer_id,
            payload_digest,
            recipients: rs_fwd,
            scope: "world:main".to_owned(),
            policy_digest,
            authorization,
            issued_at,
            valid_from: issued_at,
            valid_until: issued_at + 300,
            retention_policy,
            retention_expires: issued_at + 600,
            signer: "peer-issuer".to_owned(),
            signer_key,
        };
        let mut body_b = body_a.clone();
        body_b.recipients = rs_rev;

        // Canonical bytes are order-independent over Exact recipient sets.
        prop_assert_eq!(body_a.canonical_bytes(), body_b.canonical_bytes());
    }
}
