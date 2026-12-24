//! Run 49 cross-module property-based tests for `federation::slices::b08_sync_scope`
//! and `forwarding_sink` (`Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, HopRecord, RelayedMessage};
use id_sync::federation::slices::b08_sync_scope::{
    Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    GateEvidence, Operation, PeerClass, PeerPolicy,
};
use id_sync::forwarding_sink::{DropLocal, LocalSink, NextPeers};
use iroh::{EndpointAddr, EndpointId};
use proptest::prelude::*;

fn trusted_policy() -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-r49".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: [Operation::AcceptData, Operation::SendData]
            .into_iter()
            .collect::<BTreeSet<_>>(),
        relay_granted: false,
        scope: "scope-a".to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn b08_exclusion_precedence_is_strictly_ordered(
        wrong_scope in any::<bool>(),
        wrong_domain in any::<bool>(),
        unauthorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        expired in any::<bool>(),
        is_content in any::<bool>(),
    ) {
        let config = SyncScopeConfig::new("scope-a", "domain-a").with_retention(100);
        let admitted_at = 10u64;
        let now = if expired { 110u64 } else { 50u64 };
        let scope = if wrong_scope { "scope-b" } else { "scope-a" };
        let domain = if wrong_domain { "domain-b" } else { "domain-a" };
        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("rec-1", scope, domain, admitted_at)
        } else {
            ScopedRecord::live("rec-1", scope, domain, "digest-1", admitted_at)
        };
        rec.authorized = !unauthorized;
        let object = if is_content {
            ObjectKind::Content
        } else {
            ObjectKind::Tombstone
        };

        let expected = if wrong_scope {
            Some(Exclusion::OutsideScope)
        } else if wrong_domain {
            Some(Exclusion::TenantBoundary)
        } else if unauthorized {
            Some(Exclusion::NotAuthorized)
        } else if is_tombstone && is_content {
            Some(Exclusion::DeletedByPolicy)
        } else if expired {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(exclusion(&rec, object, &config, now), expected);
    }

    #[test]
    fn b08_retention_window_boundary_exact_equality_is_expired(
        admitted_at in 0u64..100_000u64,
        window in 1u64..100_000u64,
    ) {
        let config = SyncScopeConfig::new("scope-a", "domain-a").with_retention(window);
        let rec = ScopedRecord::live("rec-b", "scope-a", "domain-a", "d", admitted_at);
        prop_assert!(!config.expired(&rec, admitted_at + window - 1));
        prop_assert!(config.expired(&rec, admitted_at + window));
    }

    #[test]
    fn b08_within_capacity_never_exceeds_configured_bound(
        cap in 0usize..12usize,
        count in 0usize..24usize,
    ) {
        let config = SyncScopeConfig::new("scope-a", "domain-a").with_capacity(cap);
        let records: Vec<ScopedRecord> = (0..count)
            .map(|i| {
                ScopedRecord::live(
                    format!("rec-{i:03}"),
                    "scope-a",
                    "domain-a",
                    format!("dig-{i}"),
                    10,
                )
            })
            .collect();
        let (admitted, held) = within_capacity(&records, &config, 20);
        prop_assert!(admitted.len() <= cap);
        prop_assert_eq!(admitted.len() + held.len(), count);
    }

    #[test]
    fn b08_identical_authorized_sets_converge_with_empty_plan(
        count in 0usize..8usize,
    ) {
        let config = SyncScopeConfig::new("scope-a", "domain-a").with_capacity(32);
        let records: Vec<ScopedRecord> = (0..count)
            .map(|i| {
                ScopedRecord::live(
                    format!("rec-{i:02}"),
                    "scope-a",
                    "domain-a",
                    format!("digest-{i}"),
                    10,
                )
            })
            .collect();
        let policy = trusted_policy();
        let plan = plan_exchange(
            &config,
            &records,
            &records,
            Some(&policy),
            &GateEvidence::all_pass(),
            20,
        );
        prop_assert!(plan.is_empty());
        prop_assert!(plan.converged());
    }

    #[test]
    fn b08_remote_tombstone_retires_local_live_and_never_pushes_content(
        rec_id in "[a-z0-9_-]{1,16}",
        digest in "[a-f0-9]{4,16}",
    ) {
        let config = SyncScopeConfig::new("scope-a", "domain-a").with_capacity(16);
        let local = vec![ScopedRecord::live(&rec_id, "scope-a", "domain-a", &digest, 10)];
        let remote = vec![ScopedRecord::tombstone(&rec_id, "scope-a", "domain-a", 12)];
        let policy = trusted_policy();
        let plan = plan_exchange(
            &config,
            &local,
            &remote,
            Some(&policy),
            &GateEvidence::all_pass(),
            20,
        );
        prop_assert!(plan.push_content.is_empty());
        prop_assert!(plan.retire_local.contains(&rec_id));
        prop_assert!(plan.pull_tombstones.contains(&rec_id));
    }

    #[test]
    fn forwarding_sink_next_peers_vec_preserves_order_and_drop_local_accepts_messages(
        seeds in proptest::collection::vec(any::<[u8; 32]>(), 0..8),
        payload in proptest::collection::vec(any::<u8>(), 0..64),
        ts in any::<u64>(),
    ) {
        let peers: Vec<(String, EndpointAddr)> = seeds
            .iter()
            .enumerate()
            .map(|(i, seed)| {
                let sk = SigningKey::from_bytes(seed);
                let id = EndpointId::from_bytes(&sk.verifying_key().to_bytes()).unwrap();
                (format!("peer-{i}"), EndpointAddr::new(id))
            })
            .collect();
        prop_assert_eq!(peers.next_peers(), peers);

        let origin = SigningKey::from_bytes(&[7u8; 32]);
        let env = ChainedEnvelope::signed(
            &origin,
            "group-r49",
            0,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            ts,
        )
        .expect("signed envelope");
        let msg = RelayedMessage {
            envelope: env,
            hops: vec![HopRecord {
                relay: "relay-r49".to_owned(),
                received_at: ts,
                previous_hop: None,
                signature: String::new(),
            }],
        };
        let drop_sink = DropLocal;
        drop_sink.deliver(&msg);
    }
}
