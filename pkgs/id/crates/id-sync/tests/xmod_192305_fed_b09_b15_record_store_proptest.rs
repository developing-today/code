//! Cross-module property-based tests for `federation::slices::b09_anti_entropy`,
//! `federation::slices::b15_peer_priority`, and `federation::record_store`.
//!
//! Producer batch `20261223-192305` (Rank #2, seed `661b42de80b378cc`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, encode_envelope,
};
use id_sync::federation::slices::b07_conflict_report::ObjectId;
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, EventId, IngressPath, payload_digest,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn b09_inventory_divergence_symmetry_and_digest_invariance(
        local_map in prop::collection::btree_map(
            any::<ObjectId>(),
            prop::collection::btree_set(any::<EventId>(), 1..6),
            0..8,
        ),
        remote_map in prop::collection::btree_map(
            any::<ObjectId>(),
            prop::collection::btree_set(any::<EventId>(), 1..6),
            0..8,
        ),
    ) {
        for (obj, versions) in &local_map {
            prop_assert_eq!(object_digest(obj, versions), object_digest(obj, versions));
        }

        let local = Inventory::from_object_versions(local_map);
        let remote = Inventory::from_object_versions(remote_map);

        prop_assert!(divergence(&local, &local).is_empty());
        prop_assert!(diverged_objects(&local.summary(), &local.summary()).is_empty());

        let fwd = divergence(&local, &remote);
        let rev = divergence(&remote, &local);
        prop_assert_eq!(fwd.len(), rev.len());

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.object_id, r.object_id);
            prop_assert_eq!(&f.missing_local, &r.missing_remote);
            prop_assert_eq!(&f.missing_remote, &r.missing_local);
        }
    }

    #[test]
    fn b15_plan_priority_routing_advice_and_skip_reasons(
        req_bytes in any::<[u8; 32]>(),
        p_a in 0u32..50,
        p_b in 0u32..50,
        down_a in any::<bool>(),
        now in 100u64..1000,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: p_a },
            RemoteEntry { peer_id: "peer-b".to_owned(), priority: p_b },
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-nopol".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "peer-expired".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "peer-sendonly".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "peer-disabled".to_owned(), priority: 1 },
        ];

        let mut policies = BTreeMap::new();
        policies.insert(
            "peer-a".to_owned(),
            make_policy("peer-a", PeerClass::FullyTrusted, Some(0), Some(now + 100)),
        );
        policies.insert(
            "peer-b".to_owned(),
            make_policy("peer-b", PeerClass::AcceptSignedFrom, Some(0), Some(now + 100)),
        );
        policies.insert(
            "peer-expired".to_owned(),
            make_policy("peer-expired", PeerClass::FullyTrusted, Some(0), Some(now)),
        );
        policies.insert(
            "peer-sendonly".to_owned(),
            make_policy("peer-sendonly", PeerClass::SendOnly, Some(0), Some(now + 100)),
        );
        policies.insert(
            "peer-disabled".to_owned(),
            make_policy("peer-disabled", PeerClass::FullyTrusted, Some(0), Some(now + 100)),
        );

        let mut disabled = BTreeSet::new();
        disabled.insert("peer-disabled".to_owned());

        let mut advice = RoutingAdvice::default();
        if down_a {
            advice.down.insert("peer-a".to_owned());
        }

        let built = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            now,
        );

        prop_assert_eq!(built.order.len(), 2);
        if down_a {
            prop_assert_eq!(built.order, vec!["peer-b".to_owned(), "peer-a".to_owned()]);
        } else if p_a <= p_b {
            prop_assert_eq!(built.order, vec!["peer-a".to_owned(), "peer-b".to_owned()]);
        } else {
            prop_assert_eq!(built.order, vec!["peer-b".to_owned(), "peer-a".to_owned()]);
        }

        prop_assert_eq!(
            built.skipped,
            vec![
                ("peer-a".to_owned(), SkipReason::DuplicateEntry),
                ("peer-nopol".to_owned(), SkipReason::NoPolicy),
                ("peer-expired".to_owned(), SkipReason::PolicyNotInForce),
                ("peer-sendonly".to_owned(), SkipReason::ClassForbidsQuery),
                ("peer-disabled".to_owned(), SkipReason::Disabled),
            ]
        );
    }

    #[test]
    fn b15_search_local_first_stop_reasons_and_outcome_accounting(
        req_bytes in any::<[u8; 32]>(),
        res_local in any::<[u8; 32]>(),
        res_remote in any::<[u8; 32]>(),
        deadline in 50u64..500,
    ) {
        let remotes = vec![
            RemoteEntry { peer_id: "p1".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "p2".to_owned(), priority: 2 },
        ];
        let mut policies = BTreeMap::new();
        policies.insert("p1".to_owned(), make_policy("p1", PeerClass::FullyTrusted, None, None));
        policies.insert("p2".to_owned(), make_policy("p2", PeerClass::FullyTrusted, None, None));

        let built = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &BTreeSet::new(),
            None,
            10,
        );
        let mut search = Search::new(built, 2, true, deadline);

        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));

        let mut local_set = BTreeSet::new();
        local_set.insert(res_local);
        prop_assert_eq!(search.record_local(Answer::Found(local_set)), Ok(()));
        prop_assert_eq!(search.record_local(Answer::NotFound), Err(SearchError::LocalAlreadyAnswered));

        let first = search.next(10).expect("asks first remote");
        prop_assert_eq!(first, Next::Ask("p1".to_owned()));
        prop_assert_eq!(
            search.record_remote("p2", Answer::NotFound),
            Err(SearchError::NotAsked)
        );
        prop_assert_eq!(search.record_remote("p1", Answer::NotFound), Ok(()));

        let second = search.next(10).expect("asks second remote");
        prop_assert_eq!(second, Next::Ask("p2".to_owned()));

        let mut remote_set = BTreeSet::new();
        remote_set.insert(res_remote);
        prop_assert_eq!(search.record_remote("p2", Answer::Found(remote_set)), Ok(()));

        let done = search.next(10).expect("finishes search");
        if res_local != res_remote {
            prop_assert_eq!(done, Next::Stop(StopReason::LimitReached));
        } else {
            prop_assert_eq!(done, Next::Stop(StopReason::Exhausted));
        }

        let outcome = search.outcome();
        prop_assert_eq!(outcome.absent_at, vec!["p1".to_owned()]);
        prop_assert!(outcome.failed_at.is_empty());
        prop_assert!(outcome.results.contains_key(&res_local));
        prop_assert!(outcome.results.contains_key(&res_remote));
    }

    #[test]
    fn record_store_envelope_and_version_record_roundtrip_with_b09_inventory(
        signer in "[a-z0-9_-]{1,16}",
        verifying_key in any::<[u8; 32]>(),
        sig_opt in prop::option::of(prop::collection::vec(any::<u8>(), 64..=64)),
        scope in "[a-z0-9_-]{1,16}",
        payload in prop::collection::vec(any::<u8>(), 0..64),
        event_id in any::<EventId>(),
        object_id in any::<ObjectId>(),
        issued_at in any::<u64>(),
        admitted_at in any::<u64>(),
        source in "[a-z0-9_-]{1,16}",
        path in arb_ingress_path(),
    ) {
        let signature = sig_opt.map(|v| {
            let mut arr = [0u8; 64];
            arr.copy_from_slice(&v);
            arr
        });
        let envelope = Envelope {
            signer,
            verifying_key,
            signature,
            scope,
            payload_digest: payload_digest(&payload),
            payload,
            event_id,
            issued_at,
        };

        let env_bytes = encode_envelope(&envelope);
        let env_dec = decode_envelope(&env_bytes).expect("envelope roundtrips");
        prop_assert_eq!(&env_dec, &envelope);
        if !env_bytes.is_empty() {
            prop_assert!(matches!(
                decode_envelope(&env_bytes[..env_bytes.len() - 1]),
                Err(RecordStoreError::Decode(_))
            ));
        }

        let record = VersionRecord {
            envelope: env_dec,
            path,
            source,
            admitted_at,
        };
        let rec_bytes = record.encode();
        let rec_dec = VersionRecord::decode(&rec_bytes).expect("version record roundtrips");
        prop_assert_eq!(&rec_dec, &record);

        let mut local_map = BTreeMap::new();
        let mut versions = BTreeSet::new();
        versions.insert(rec_dec.envelope.event_id);
        local_map.insert(object_id, versions);

        let inv_local = Inventory::from_object_versions(local_map);
        let inv_empty = Inventory::from_object_versions(BTreeMap::new());
        let divs = divergence(&inv_empty, &inv_local);
        prop_assert_eq!(divs.len(), 1);
        prop_assert_eq!(divs[0].object_id, object_id);
        prop_assert_eq!(divs[0].missing_local.clone(), vec![event_id]);
        prop_assert!(divs[0].missing_remote.is_empty());
    }
}
