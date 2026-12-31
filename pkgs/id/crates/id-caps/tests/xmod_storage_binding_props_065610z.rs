//! Property-based tests for `id_caps::storage_binding` (#21498, #23162).
//!
//! Covers `StoreBackend` and `StoreDurability` parsing/ordering, fail-closed
//! TOML plane parsing, journal ordering and durability floors, deterministic
//! non-starving capacity consumption, required vs. optional launch readiness,
//! orphan binding reporting, and scratch/feature shortfalls.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::storage_binding::{
    BindingOutcome, Shortfall, StorageBindingError, StoragePlane, StorageStore, StoreBackend,
    StoreDurability, bind_storage_needs, storage_plane_from_toml,
};
use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, NeedKind, NeedSpec, Retention,
    SharedScope, StorageNeed, StorageNeeds,
};
use proptest::prelude::*;

fn arb_backend() -> impl Strategy<Value = StoreBackend> {
    prop::sample::select(StoreBackend::ALL.to_vec())
}

fn arb_store_durability() -> impl Strategy<Value = StoreDurability> {
    prop::sample::select(StoreDurability::ALL.to_vec())
}

fn arb_ordering() -> impl Strategy<Value = JournalOrdering> {
    prop::sample::select(JournalOrdering::ALL.to_vec())
}

fn arb_orderings_set() -> impl Strategy<Value = BTreeSet<JournalOrdering>> {
    prop::collection::btree_set(arb_ordering(), 0..=2)
}

fn arb_journal_durability() -> impl Strategy<Value = Option<Durability>> {
    prop_oneof![
        Just(None),
        Just(Some(Durability::SyncLocal)),
        Just(Some(Durability::ReplicatedQuorum)),
    ]
}

proptest! {
    #[test]
    fn prop_backend_and_durability_parse_roundtrip(
        backend in arb_backend(),
        durability in arb_store_durability(),
    ) {
        prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        prop_assert_eq!(StoreDurability::parse(durability.as_str()), Some(durability));
        prop_assert!(StoreDurability::Ephemeral < StoreDurability::SyncLocal);
        prop_assert!(StoreDurability::SyncLocal < StoreDurability::ReplicatedQuorum);
        prop_assert!(StoreBackend::parse("unknown_backend_xyz").is_none());
        prop_assert!(StoreDurability::parse("unknown_durability_xyz").is_none());
    }

    #[test]
    fn prop_toml_parser_roundtrip_and_fail_closed_defaults(
        backend in arb_backend(),
        durability in arb_store_durability(),
        max_bytes in prop::option::of(1u64..=1_000_000_000u64),
        explicit_flags in any::<bool>(),
    ) {
        let mut toml_src = format!(
            "[storage.stores.main_store]\nbackend = \"{}\"\nkinds = [\"durable_journal\", \"kv_scoped\"]\ndurability = \"{}\"\n",
            backend.as_str(),
            durability.as_str(),
        );
        if let Some(cap) = max_bytes {
            toml_src.push_str(&format!("max_bytes = {cap}\n"));
        }
        if explicit_flags {
            toml_src.push_str("range_read = true\natomic_batch = true\nsession_wipe = true\norderings = [\"strict_chain\"]\n");
        }
        toml_src.push_str("\n[storage.bindings]\nmy_log = \"main_store\"\n");

        let plane = storage_plane_from_toml(&toml_src)
            .map_err(|err| TestCaseError::fail(format!("valid TOML failed: {err}")))?;
        let store = plane
            .stores
            .get("main_store")
            .ok_or_else(|| TestCaseError::fail("missing parsed main_store"))?;
        prop_assert_eq!(store.backend, backend);
        prop_assert_eq!(store.durability, durability);
        prop_assert_eq!(store.max_bytes, max_bytes);
        prop_assert_eq!(store.range_read, explicit_flags);
        prop_assert_eq!(store.atomic_batch, explicit_flags);
        prop_assert_eq!(store.session_wipe, explicit_flags);
        prop_assert_eq!(store.orderings.contains(&JournalOrdering::StrictChain), explicit_flags);
        prop_assert_eq!(plane.bindings.get("my_log").map(String::as_str), Some("main_store"));
    }

    #[test]
    fn prop_journal_binding_fail_closed_ordering_and_durability(
        wanted_ordering in arb_ordering(),
        wanted_dur in arb_journal_durability(),
        store_dur in arb_store_durability(),
        store_orderings in arb_orderings_set(),
    ) {
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            String::from("events_log"),
            StorageNeed {
                spec: NeedSpec::DurableJournal {
                    scope: JournalScope::WorldRun,
                    ordering: wanted_ordering,
                    max_entry_bytes: 4096,
                    retention: Retention::Forever,
                    durability: wanted_dur,
                },
                required: true,
            },
        );
        let needs = StorageNeeds { needs: needs_map };

        let mut stores = BTreeMap::new();
        stores.insert(
            String::from("journal_store"),
            StorageStore {
                backend: StoreBackend::Redb,
                kinds: BTreeSet::from([NeedKind::DurableJournal]),
                max_bytes: None,
                durability: store_dur,
                range_read: false,
                atomic_batch: false,
                session_wipe: false,
                orderings: store_orderings.clone(),
            },
        );
        let mut bindings = BTreeMap::new();
        bindings.insert(String::from("events_log"), String::from("journal_store"));
        let plane = StoragePlane { stores, bindings };

        let report = bind_storage_needs(&needs, &plane);
        let floor = match wanted_dur {
            Some(Durability::ReplicatedQuorum) => StoreDurability::ReplicatedQuorum,
            _ => StoreDurability::SyncLocal,
        };
        let dur_ok = store_dur >= floor;
        let ord_ok = store_orderings.contains(&wanted_ordering);

        if dur_ok && ord_ok {
            prop_assert!(report.is_launch_ready(&needs));
            prop_assert_eq!(report.bound_store("events_log"), Some("journal_store"));
            prop_assert_eq!(report.shortfall_count(), 0);
        } else {
            prop_assert!(!report.is_launch_ready(&needs));
            prop_assert_eq!(report.bound_store("events_log"), None);
            prop_assert_eq!(report.shortfall_count(), 1);
            let outcome = report
                .outcomes
                .get("events_log")
                .ok_or_else(|| TestCaseError::fail("missing events_log outcome"))?;
            let BindingOutcome::Shortfall(reasons) = outcome else {
                return Err(TestCaseError::fail("expected Shortfall outcome"));
            };
            prop_assert_eq!(
                reasons.iter().any(|r| matches!(r, Shortfall::DurabilityBelowNeed { .. })),
                !dur_ok
            );
            prop_assert_eq!(
                reasons.iter().any(|r| matches!(r, Shortfall::OrderingNotOffered { .. })),
                !ord_ok
            );
        }
    }

    #[test]
    fn prop_capacity_consumption_deterministic_and_non_starving(
        cap in 100u64..=1000u64,
        a_bytes in 50u64..=1200u64,
        b_bytes in 50u64..=1200u64,
        a_missing_batch in any::<bool>(),
    ) {
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            String::from("a_first"),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::World,
                    max_bytes: a_bytes,
                    atomic_batch: a_missing_batch,
                },
                required: true,
            },
        );
        needs_map.insert(
            String::from("b_second"),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::World,
                    max_bytes: b_bytes,
                    atomic_batch: false,
                },
                required: true,
            },
        );
        let needs = StorageNeeds { needs: needs_map };

        let mut stores = BTreeMap::new();
        stores.insert(
            String::from("kv_store"),
            StorageStore {
                backend: StoreBackend::Redb,
                kinds: BTreeSet::from([NeedKind::KvScoped]),
                max_bytes: Some(cap),
                durability: StoreDurability::SyncLocal,
                range_read: false,
                atomic_batch: false,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let mut bindings = BTreeMap::new();
        bindings.insert(String::from("a_first"), String::from("kv_store"));
        bindings.insert(String::from("b_second"), String::from("kv_store"));
        let plane = StoragePlane { stores, bindings };

        let report = bind_storage_needs(&needs, &plane);
        let a_bound = !a_missing_batch && a_bytes <= cap;
        let remaining_for_b = if a_bound { cap - a_bytes } else { cap };
        let b_bound = b_bytes <= remaining_for_b;

        prop_assert_eq!(report.bound_store("a_first").is_some(), a_bound);
        prop_assert_eq!(report.bound_store("b_second").is_some(), b_bound);
        prop_assert_eq!(report.is_launch_ready(&needs), a_bound && b_bound);
    }

    #[test]
    fn prop_optional_shortfall_does_not_block_launch_and_orphans_reported(
        req_bound in any::<bool>(),
        opt_bound in any::<bool>(),
    ) {
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            String::from("req_kv"),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::User,
                    max_bytes: 1024,
                    atomic_batch: false,
                },
                required: true,
            },
        );
        needs_map.insert(
            String::from("opt_kv"),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::User,
                    max_bytes: 1024,
                    atomic_batch: false,
                },
                required: false,
            },
        );
        let needs = StorageNeeds { needs: needs_map };

        let mut stores = BTreeMap::new();
        stores.insert(
            String::from("s1"),
            StorageStore {
                backend: StoreBackend::Redb,
                kinds: BTreeSet::from([NeedKind::KvScoped]),
                max_bytes: None,
                durability: StoreDurability::SyncLocal,
                range_read: false,
                atomic_batch: false,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let mut bindings = BTreeMap::new();
        if req_bound {
            bindings.insert(String::from("req_kv"), String::from("s1"));
        }
        if opt_bound {
            bindings.insert(String::from("opt_kv"), String::from("s1"));
        }
        bindings.insert(String::from("typo_orphan"), String::from("s1"));
        let plane = StoragePlane { stores, bindings };

        let report = bind_storage_needs(&needs, &plane);
        prop_assert_eq!(report.is_launch_ready(&needs), req_bound);
        let expected_shortfalls = usize::from(!req_bound) + usize::from(!opt_bound);
        prop_assert_eq!(report.shortfall_count(), expected_shortfalls);
        prop_assert_eq!(report.orphan_bindings, vec![String::from("typo_orphan")]);
    }

    #[test]
    fn prop_scratch_requires_session_wipe_and_blob_requires_range_read(
        session_wipe in any::<bool>(),
        range_read_needed in any::<bool>(),
        range_read_offered in any::<bool>(),
        scratch_dur in arb_store_durability(),
    ) {
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            String::from("scratch"),
            StorageNeed {
                spec: NeedSpec::EphemeralSessionScratch { max_bytes: 512 },
                required: true,
            },
        );
        needs_map.insert(
            String::from("blobs"),
            StorageNeed {
                spec: NeedSpec::BlobQuota {
                    scope: SharedScope::World,
                    max_total_bytes: 4096,
                    max_object_bytes: 1024,
                    access: BlobAccess::PrivateWorld,
                    range_read: range_read_needed,
                },
                required: true,
            },
        );
        let needs = StorageNeeds { needs: needs_map };

        let mut stores = BTreeMap::new();
        stores.insert(
            String::from("scratch_store"),
            StorageStore {
                backend: StoreBackend::IndexedDb,
                kinds: BTreeSet::from([NeedKind::EphemeralSessionScratch]),
                max_bytes: Some(1024),
                durability: scratch_dur,
                range_read: false,
                atomic_batch: false,
                session_wipe,
                orderings: BTreeSet::new(),
            },
        );
        stores.insert(
            String::from("blob_store"),
            StorageStore {
                backend: StoreBackend::Iroh,
                kinds: BTreeSet::from([NeedKind::BlobQuota]),
                max_bytes: Some(8192),
                durability: StoreDurability::SyncLocal,
                range_read: range_read_offered,
                atomic_batch: false,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let mut bindings = BTreeMap::new();
        bindings.insert(String::from("scratch"), String::from("scratch_store"));
        bindings.insert(String::from("blobs"), String::from("blob_store"));
        let plane = StoragePlane { stores, bindings };

        let report = bind_storage_needs(&needs, &plane);
        prop_assert_eq!(report.bound_store("scratch").is_some(), session_wipe);
        let blobs_ok = !range_read_needed || range_read_offered;
        prop_assert_eq!(report.bound_store("blobs").is_some(), blobs_ok);
        prop_assert_eq!(report.is_launch_ready(&needs), session_wipe && blobs_ok);
    }
}

#[test]
fn toml_parser_rejects_malformed_stores_and_bindings() {
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.s1]\nbackend = \"nosuch\"\nkinds = [\"kv_scoped\"]\ndurability = \"sync_local\"\n"
        ),
        Err(StorageBindingError::UnknownBackend { .. })
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.s1]\nbackend = \"redb\"\nkinds = []\ndurability = \"sync_local\"\n"
        ),
        Err(StorageBindingError::EmptyKinds { .. })
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.s1]\nbackend = \"redb\"\nkinds = [\"kv_scoped\", \"kv_scoped\"]\ndurability = \"sync_local\"\n"
        ),
        Err(StorageBindingError::DuplicateKind { .. })
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.bindings]\nmy_need = \"missing_store\"\n"
        ),
        Err(StorageBindingError::UnknownStore { .. })
    ));
    assert!(matches!(
        storage_plane_from_toml(
            "[storage.stores.BadName]\nbackend = \"redb\"\nkinds = [\"kv_scoped\"]\ndurability = \"sync_local\"\n"
        ),
        Err(StorageBindingError::InvalidName(_))
    ));
}
