#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property tests spanning `storage_binding`, `storage_needs`,
//! and `world_limits`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::storage_binding::{
    BindingOutcome, StoragePlane, StorageStore, StoreBackend, StoreDurability, bind_storage_needs,
};
use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, NeedKind, NeedSpec, Retention,
    SharedScope, StorageNeed, StorageNeeds,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};
use proptest::prelude::*;

#[test]
fn enum_as_str_and_parse_round_trip_exhaustively() {
    for backend in StoreBackend::ALL {
        assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
    }
    for dur in StoreDurability::ALL {
        assert_eq!(StoreDurability::parse(dur.as_str()), Some(dur));
    }
    for kind in NeedKind::ALL {
        assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
    }
    for ord in JournalOrdering::ALL {
        assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
    }
}

proptest! {
    #[test]
    fn storage_binding_launch_readiness_and_quota_shortfalls(
        need_bytes in 1024u64..1_000_000,
        store_bytes in 512u64..2_000_000,
        required in any::<bool>(),
        atomic_need in any::<bool>(),
        atomic_store in any::<bool>(),
        add_orphan in any::<bool>(),
    ) {
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            "state_kv".to_owned(),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::World,
                    max_bytes: need_bytes,
                    atomic_batch: atomic_need,
                },
                required,
            },
        );
        let needs = StorageNeeds { needs: needs_map };

        let mut stores = BTreeMap::new();
        stores.insert(
            "local_redb".to_owned(),
            StorageStore {
                backend: StoreBackend::Redb,
                kinds: [NeedKind::KvScoped].into_iter().collect(),
                max_bytes: Some(store_bytes),
                durability: StoreDurability::SyncLocal,
                range_read: true,
                atomic_batch: atomic_store,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let mut bindings = BTreeMap::new();
        bindings.insert("state_kv".to_owned(), "local_redb".to_owned());
        if add_orphan {
            bindings.insert("orphan_need".to_owned(), "local_redb".to_owned());
        }
        let plane = StoragePlane { stores, bindings };

        let report = bind_storage_needs(&needs, &plane);
        prop_assert_eq!(report.orphan_bindings.contains(&"orphan_need".to_owned()), add_orphan);

        let quota_ok = store_bytes >= need_bytes;
        let atomic_ok = !atomic_need || atomic_store;
        if quota_ok && atomic_ok {
            prop_assert_eq!(report.bound_store("state_kv"), Some("local_redb"));
            prop_assert_eq!(report.shortfall_count(), 0);
            prop_assert!(report.is_launch_ready(&needs));
        } else {
            prop_assert!(matches!(
                report.outcomes.get("state_kv"),
                Some(BindingOutcome::Shortfall { .. })
            ), "expected Some");
            prop_assert!(report.shortfall_count() >= 1);
            prop_assert_eq!(report.is_launch_ready(&needs), !required);
        }
    }

    #[test]
    fn durable_journal_and_blob_needs_respect_ordering_and_range_read_constraints(
        entry_bytes in 64u64..16_384,
        blob_total in 4096u64..1_000_000,
        range_read_needed in any::<bool>(),
        store_range_read in any::<bool>(),
    ) {
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            "journal".to_owned(),
            StorageNeed {
                spec: NeedSpec::DurableJournal {
                    scope: JournalScope::WorldRun,
                    ordering: JournalOrdering::StrictChain,
                    max_entry_bytes: entry_bytes,
                    retention: Retention::Forever,
                    durability: Some(Durability::SyncLocal),
                },
                required: true,
            },
        );
        needs_map.insert(
            "blobs".to_owned(),
            StorageNeed {
                spec: NeedSpec::BlobQuota {
                    scope: SharedScope::World,
                    max_total_bytes: blob_total,
                    max_object_bytes: blob_total / 2,
                    access: BlobAccess::PrivateWorld,
                    range_read: range_read_needed,
                },
                required: true,
            },
        );
        let needs = StorageNeeds { needs: needs_map };
        prop_assert!(!needs.is_ephemeral_only());

        let mut stores = BTreeMap::new();
        stores.insert(
            "j_store".to_owned(),
            StorageStore {
                backend: StoreBackend::Redb,
                kinds: [NeedKind::DurableJournal].into_iter().collect(),
                max_bytes: Some(entry_bytes * 10),
                durability: StoreDurability::SyncLocal,
                range_read: false,
                atomic_batch: true,
                session_wipe: false,
                orderings: [JournalOrdering::StrictChain].into_iter().collect(),
            },
        );
        stores.insert(
            "b_store".to_owned(),
            StorageStore {
                backend: StoreBackend::Iroh,
                kinds: [NeedKind::BlobQuota].into_iter().collect(),
                max_bytes: Some(blob_total),
                durability: StoreDurability::SyncLocal,
                range_read: store_range_read,
                atomic_batch: false,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let mut bindings = BTreeMap::new();
        bindings.insert("journal".to_owned(), "j_store".to_owned());
        bindings.insert("blobs".to_owned(), "b_store".to_owned());

        let report = bind_storage_needs(&needs, &StoragePlane { stores, bindings });
        prop_assert_eq!(report.is_launch_ready(&needs), !range_read_needed || store_range_read);
    }

    #[test]
    fn world_memory_budget_never_exceeds_limit_and_saturates_on_release(
        limit in 1024u64..1_000_000,
        ops in proptest::collection::vec((any::<bool>(), 0u64..200_000), 1..40),
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        let mut prev_high_water = 0u64;
        let mut expected_refusals = 0u64;

        for (is_charge, amount) in ops {
            if is_charge {
                let before = budget.charged_bytes();
                match budget.try_charge(amount) {
                    Ok(()) => {
                        prop_assert_eq!(budget.charged_bytes(), before + amount);
                        prop_assert!(budget.charged_bytes() <= budget.limit_bytes());
                    }
                    Err(refusal) => {
                        expected_refusals += 1;
                        prop_assert_eq!(refusal.limit_bytes, limit);
                        prop_assert_eq!(refusal.charged_bytes, before);
                        prop_assert_eq!(refusal.requested_bytes, amount);
                        prop_assert_eq!(budget.charged_bytes(), before);
                    }
                }
            } else {
                budget.release(amount);
            }
            prop_assert!(budget.high_water_bytes() >= prev_high_water);
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
            prev_high_water = budget.high_water_bytes();
        }
        prop_assert_eq!(budget.refusal_count(), expected_refusals);
    }

    #[test]
    fn journal_entry_charge_is_monotone_and_profile_resolve_clamps_within_hard_limits(
        len_a in 0usize..65_536,
        len_b in 0usize..65_536,
        fuel_frac in 1u64..=100,
        mem_frac in 1u64..=100,
    ) {
        let c_a = journal_entry_charge(len_a);
        let c_b = journal_entry_charge(len_b);
        prop_assert!(c_a >= JOURNAL_ENTRY_OVERHEAD_BYTES);
        if len_a <= len_b {
            prop_assert!(c_a <= c_b);
        } else {
            prop_assert!(c_a >= c_b);
        }

        let hard = RuntimeLimits::default();
        let profile = WorldExecutionProfile {
            wasm_fuel: Some((hard.sandbox.fuel / 100).max(1) * fuel_frac),
            wasm_memory_bytes: Some(((hard.sandbox.memory_bytes as u64) / 100).max(1) * mem_frac),
            wasm_message_bytes: Some(hard.sandbox.message_bytes as u64),
            native_memory_bytes: Some(hard.native.memory_bytes),
            native_cpu_seconds: Some(hard.native.cpu_seconds),
            native_call_deadline_ms: Some(hard.native.call_deadline.as_millis() as u64),
            total_memory_bytes: Some(hard.total_memory_bytes),
        };
        profile.validate().unwrap();
        let resolved = profile.resolve(hard.clone()).unwrap();
        prop_assert!(resolved.sandbox.fuel <= hard.sandbox.fuel);
        prop_assert!(resolved.sandbox.memory_bytes <= hard.sandbox.memory_bytes);
        prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
    }
}
