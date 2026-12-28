//! Cross-module property-based tests for `cap_class` and `storage_binding`
//! (`2026-12-26T19:50:10Z`, Refs #4403, Refs #25105).

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_WORLD_STORAGE, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class,
    resolve_cap_class,
};
use id_caps::storage_binding::{
    BindingOutcome, Shortfall, StoragePlane, StorageStore, StoreBackend, StoreDurability,
    bind_storage_needs,
};
use id_caps::storage_needs::{
    Durability, JournalOrdering, JournalScope, NeedKind, NeedSpec, Retention, SharedScope,
    StorageNeed, StorageNeeds,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_cap_class_table_and_registry_total_resolution(
        idx in 0usize..CAP_CLASSES.len(),
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let entry = &CAP_CLASSES[idx];
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert!(is_known_cap_class(entry.id));
        // The shipped table ends with the unknown sentinel row itself.
        prop_assert_eq!(entry.is_unknown(), entry.id == UNKNOWN_CAP_CLASS.id);

        let synthetic = format!("nonexistent.prop.{unknown_suffix}");
        prop_assert_eq!(cap_class(&synthetic), None);
        prop_assert!(!is_known_cap_class(&synthetic));
        let resolved = resolve_cap_class(&synthetic);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());

        for name in PROVIDER_REGISTRY.ordered_names() {
            let cls = PROVIDER_REGISTRY.class_for_name(name);
            prop_assert!(!cls.id.is_empty());
        }
    }

    #[test]
    fn prop_store_backend_and_durability_parse_roundtrip(
        b_idx in 0usize..StoreBackend::ALL.len(),
        d_idx in 0usize..StoreDurability::ALL.len(),
        bogus in "bogus_[a-z]{1,8}",
    ) {
        let backend = StoreBackend::ALL[b_idx];
        prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        prop_assert_eq!(StoreBackend::parse(&bogus), None);

        let durability = StoreDurability::ALL[d_idx];
        prop_assert_eq!(StoreDurability::parse(durability.as_str()), Some(durability));
        prop_assert_eq!(StoreDurability::parse(&bogus), None);

        prop_assert!(StoreDurability::Ephemeral < StoreDurability::SyncLocal);
        prop_assert!(StoreDurability::SyncLocal < StoreDurability::ReplicatedQuorum);
    }

    #[test]
    fn prop_storage_binding_capacity_conservation_and_launch_readiness(
        need_specs in prop::collection::vec((1u64..1024, any::<bool>()), 1..=6),
        capacity in 0u64..3072,
        orphan_count in 0usize..=3,
    ) {
        let mut needs_map = BTreeMap::new();
        let mut bindings = BTreeMap::new();
        for (i, &(bytes, required)) in need_specs.iter().enumerate() {
            let name = format!("need_{i}");
            needs_map.insert(
                name.clone(),
                StorageNeed {
                    spec: NeedSpec::KvScoped {
                        scope: SharedScope::World,
                        max_bytes: bytes,
                        atomic_batch: false,
                    },
                    required,
                },
            );
            bindings.insert(name, "primary".to_owned());
        }
        for o in 0..orphan_count {
            bindings.insert(format!("orphan_{o}"), "primary".to_owned());
        }

        let mut stores = BTreeMap::new();
        stores.insert(
            "primary".to_owned(),
            StorageStore {
                backend: StoreBackend::Redb,
                kinds: BTreeSet::from([NeedKind::KvScoped]),
                max_bytes: Some(capacity),
                durability: StoreDurability::SyncLocal,
                range_read: false,
                atomic_batch: true,
                session_wipe: true,
                orderings: BTreeSet::new(),
            },
        );

        let needs = StorageNeeds { needs: needs_map };
        let plane = StoragePlane { stores, bindings };
        let report = bind_storage_needs(&needs, &plane);

        let mut bound_bytes = 0u64;
        let mut expected_shortfalls = 0usize;
        let mut all_required_bound = true;

        for (name, need) in &needs.needs {
            match report.outcomes.get(name) {
                Some(BindingOutcome::Bound { store }) => {
                    prop_assert_eq!(store.as_str(), "primary");
                    prop_assert_eq!(report.bound_store(name), Some("primary"));
                    if let NeedSpec::KvScoped { max_bytes, .. } = need.spec {
                        bound_bytes = bound_bytes.saturating_add(max_bytes);
                    }
                }
                Some(BindingOutcome::Shortfall(reasons)) => {
                    prop_assert!(!reasons.is_empty());
                    prop_assert_eq!(report.bound_store(name), None);
                    expected_shortfalls += 1;
                    if need.required {
                        all_required_bound = false;
                    }
                }
                None => {
                    prop_assert!(false);
                }
            }
        }

        prop_assert!(bound_bytes <= capacity);
        prop_assert_eq!(report.shortfall_count(), expected_shortfalls);
        prop_assert_eq!(report.is_launch_ready(&needs), all_required_bound);
        prop_assert_eq!(report.orphan_bindings.len(), orphan_count);
    }

    #[test]
    fn prop_storage_binding_durability_floor_and_scratch_wipe(
        scratch_bytes in 1u64..4096,
        journal_entry_bytes in 1u64..4096,
        wipe_supported in any::<bool>(),
    ) {
        let storage_cls = resolve_cap_class(CLASS_WORLD_STORAGE);
        prop_assert!(!storage_cls.is_unknown());
        prop_assert!(!storage_cls.is_none());
        prop_assert!(storage_cls.disclosing());

        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            "journal".to_owned(),
            StorageNeed {
                spec: NeedSpec::DurableJournal {
                    scope: JournalScope::WorldRun,
                    ordering: JournalOrdering::StrictChain,
                    max_entry_bytes: journal_entry_bytes,
                    retention: Retention::Forever,
                    durability: Some(Durability::SyncLocal),
                },
                required: true,
            },
        );
        needs_map.insert(
            "scratch".to_owned(),
            StorageNeed {
                spec: NeedSpec::EphemeralSessionScratch {
                    max_bytes: scratch_bytes,
                },
                required: true,
            },
        );

        let mut stores = BTreeMap::new();
        stores.insert(
            "ephemeral_store".to_owned(),
            StorageStore {
                backend: StoreBackend::IndexedDb,
                kinds: BTreeSet::from([NeedKind::DurableJournal, NeedKind::EphemeralSessionScratch]),
                max_bytes: None,
                durability: StoreDurability::Ephemeral,
                range_read: false,
                atomic_batch: false,
                session_wipe: wipe_supported,
                orderings: BTreeSet::from([JournalOrdering::StrictChain]),
            },
        );

        let mut bindings = BTreeMap::new();
        bindings.insert("journal".to_owned(), "ephemeral_store".to_owned());
        bindings.insert("scratch".to_owned(), "ephemeral_store".to_owned());

        let needs = StorageNeeds { needs: needs_map };
        let plane = StoragePlane { stores, bindings };
        let report = bind_storage_needs(&needs, &plane);

        prop_assert!(!report.is_launch_ready(&needs));
        match report.outcomes.get("journal") {
            Some(BindingOutcome::Shortfall(reasons)) => {
                prop_assert!(reasons.iter().any(|r| matches!(r, Shortfall::DurabilityBelowNeed { .. })), "expected DurabilityBelowNeed");
            }
            _ => prop_assert!(false),
        }
        match report.outcomes.get("scratch") {
            Some(BindingOutcome::Bound { .. }) => prop_assert!(wipe_supported),
            Some(BindingOutcome::Shortfall(reasons)) => {
                prop_assert!(!wipe_supported);
                prop_assert!(reasons.iter().any(|r| matches!(r, Shortfall::ScratchNotWipable { .. })), "expected ScratchNotWipable");
            }
            None => prop_assert!(false),
        }
    }
}
