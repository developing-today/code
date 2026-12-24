#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering federation sync scope bounds
//! (B08), anti-entropy inventory divergence & summary determinism (B09),
//! and directional peer-class policy gating (B31).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b08_sync_scope::{
    ScopedRecord, SyncScopeConfig, plan_exchange,
};
use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b31_peer_classes::{
    GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn full_policy(scope: &str, class: PeerClass) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::AcceptData);
    operations.insert(Operation::SendData);
    PeerPolicy {
        peer_id: "peer-remote".to_owned(),
        class,
        operations,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn sync_scope_plan_exchange_is_symmetric_for_identical_snapshots(
        ids in prop::collection::btree_set("[a-z0-9]{1,8}", 0..16),
        now in 100u64..10_000,
    ) {
        let config = SyncScopeConfig::new("scope-alpha", "tenant-1").with_capacity(64);
        let policy = full_policy("scope-alpha", PeerClass::FullyTrusted);
        let gate = GateEvidence::all_pass();

        let records: Vec<ScopedRecord> = ids
            .iter()
            .enumerate()
            .map(|(idx, id)| {
                ScopedRecord::live(
                    id.as_str(),
                    "scope-alpha",
                    "tenant-1",
                    format!("digest-{id}"),
                    10 + idx as u64,
                )
            })
            .collect();

        let plan = plan_exchange(&config, &records, &records, Some(&policy), &gate, now);
        prop_assert!(plan.is_empty());
        prop_assert!(!plan.has_pending_transfer());
        prop_assert!(plan.converged());
        prop_assert!(plan.divergence.is_empty());
    }

    #[test]
    fn sync_scope_plan_exchange_mirrors_push_and_pull_across_disjoint_sets(
        local_ids in prop::collection::btree_set("l[a-z0-9]{1,6}", 0..10),
        remote_ids in prop::collection::btree_set("r[a-z0-9]{1,6}", 0..10),
        now in 100u64..10_000,
    ) {
        let config = SyncScopeConfig::new("scope-beta", "tenant-1").with_capacity(64);
        let policy = full_policy("scope-beta", PeerClass::FullyTrusted);
        let gate = GateEvidence::all_pass();

        let local: Vec<ScopedRecord> = local_ids
            .iter()
            .enumerate()
            .map(|(i, id)| ScopedRecord::live(id.as_str(), "scope-beta", "tenant-1", format!("d-{id}"), i as u64))
            .collect();
        let remote: Vec<ScopedRecord> = remote_ids
            .iter()
            .enumerate()
            .map(|(i, id)| ScopedRecord::live(id.as_str(), "scope-beta", "tenant-1", format!("d-{id}"), i as u64))
            .collect();

        let forward = plan_exchange(&config, &local, &remote, Some(&policy), &gate, now);
        let reverse = plan_exchange(&config, &remote, &local, Some(&policy), &gate, now);

        prop_assert_eq!(forward.push_content.clone(), reverse.pull_content);
        prop_assert_eq!(forward.pull_content.clone(), reverse.push_content);
        prop_assert_eq!(forward.push_content.len(), local_ids.len());
        prop_assert_eq!(forward.pull_content.len(), remote_ids.len());
    }

    #[test]
    fn sync_scope_never_transfers_outside_scope_or_cross_tenant_records(
        ids in prop::collection::btree_set("[a-z0-9]{1,8}", 1..12),
        wrong_tenant in any::<bool>(),
    ) {
        let config = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(64);
        let policy = full_policy("scope-a", PeerClass::FullyTrusted);
        let gate = GateEvidence::all_pass();

        let local: Vec<ScopedRecord> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let (scope, tenant) = if wrong_tenant {
                    ("scope-a", "tenant-other")
                } else {
                    ("scope-other", "tenant-a")
                };
                ScopedRecord::live(id.as_str(), scope, tenant, format!("d-{id}"), i as u64)
            })
            .collect();

        let plan = plan_exchange(&config, &local, &[], Some(&policy), &gate, 100);
        prop_assert!(plan.push_content.is_empty());
        prop_assert!(plan.pull_content.is_empty());
        prop_assert_eq!(plan.divergence.len(), ids.len());
        prop_assert!(plan.converged());
    }

    #[test]
    fn anti_entropy_inventory_divergence_is_antisymmetric_and_reflexive_empty(
        local_map in prop::collection::btree_map(
            any::<[u8; 32]>(),
            prop::collection::btree_set(any::<[u8; 32]>(), 1..5),
            0..8,
        ),
        remote_map in prop::collection::btree_map(
            any::<[u8; 32]>(),
            prop::collection::btree_set(any::<[u8; 32]>(), 1..5),
            0..8,
        ),
    ) {
        let local = Inventory::from_object_versions(local_map.clone());
        let remote = Inventory::from_object_versions(remote_map);

        // Reflexivity: an inventory never diverges from itself.
        prop_assert!(divergence(&local, &local).is_empty());
        prop_assert!(diverged_objects(&local.summary(), &local.summary()).is_empty());

        // Antisymmetry: missing_local(A, B) == missing_remote(B, A).
        let ab = divergence(&local, &remote);
        let ba = divergence(&remote, &local);
        prop_assert_eq!(ab.len(), ba.len());
        for (d_ab, d_ba) in ab.iter().zip(ba.iter()) {
            prop_assert_eq!(d_ab.object_id, d_ba.object_id);
            prop_assert_eq!(&d_ab.missing_local, &d_ba.missing_remote);
            prop_assert_eq!(&d_ab.missing_remote, &d_ba.missing_local);
        }

        // Summary digest matches per-object digest calculation.
        let summary: BTreeMap<[u8; 32], [u8; 32]> = local.summary();
        for (obj_id, versions) in &local_map {
            prop_assert_eq!(summary.get(obj_id), Some(&object_digest(obj_id, versions)));
        }
    }
}
