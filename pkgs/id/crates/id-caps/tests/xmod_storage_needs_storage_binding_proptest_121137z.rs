//! Cross-module property-based tests for `storage_needs` and `storage_binding`.
//!
//! Covers enum round-trips, deterministic lexicographical capacity consumption,
//! launch readiness for required vs optional needs, orphan binding reporting,
//! and fail-closed TOML parser validation (`Refs #4403`, `Refs #25105`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::storage_binding::{
    BindingOutcome, Shortfall, StoragePlane, StorageStore, StoreBackend, StoreDurability,
    bind_storage_needs, storage_plane_from_toml,
};
use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, NeedKind, NeedSpec, Retention,
    SharedScope, StorageNeed, StorageNeeds, storage_needs_from_app_toml,
};
use proptest::prelude::*;

fn arb_need_kind() -> impl Strategy<Value = NeedKind> {
    prop_oneof![
        Just(NeedKind::DurableJournal),
        Just(NeedKind::BlobQuota),
        Just(NeedKind::KvScoped),
        Just(NeedKind::EphemeralSessionScratch),
    ]
}

fn arb_store_backend() -> impl Strategy<Value = StoreBackend> {
    prop_oneof![
        Just(StoreBackend::Redb),
        Just(StoreBackend::Iroh),
        Just(StoreBackend::IndexedDb),
        Just(StoreBackend::SqliteLitestream),
        Just(StoreBackend::D1),
        Just(StoreBackend::Postgres),
        Just(StoreBackend::Nats),
        Just(StoreBackend::R2Parquet),
    ]
}

fn arb_store_durability() -> impl Strategy<Value = StoreDurability> {
    prop_oneof![
        Just(StoreDurability::Ephemeral),
        Just(StoreDurability::SyncLocal),
        Just(StoreDurability::ReplicatedQuorum),
    ]
}

fn arb_journal_ordering() -> impl Strategy<Value = JournalOrdering> {
    prop_oneof![
        Just(JournalOrdering::StrictChain),
        Just(JournalOrdering::CausalDag),
    ]
}

proptest! {
    #[test]
    fn need_kind_and_store_enums_round_trip(
        kind in arb_need_kind(),
        backend in arb_store_backend(),
        durability in arb_store_durability(),
        ordering in arb_journal_ordering(),
        bogus in "[A-Z0-9_-]{1,24}",
    ) {
        prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        prop_assert_eq!(kind.is_durable(), !matches!(kind, NeedKind::EphemeralSessionScratch));
        prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        prop_assert_eq!(StoreDurability::parse(durability.as_str()), Some(durability));
        prop_assert_eq!(JournalOrdering::parse(ordering.as_str()), Some(ordering));

        // Uppercase or bogus identifiers never match lowercase enum names.
        if bogus.chars().any(|c| c.is_ascii_uppercase() || c == '-') {
            prop_assert_eq!(NeedKind::parse(&bogus), None);
            prop_assert_eq!(StoreBackend::parse(&bogus), None);
            prop_assert_eq!(StoreDurability::parse(&bogus), None);
            prop_assert_eq!(JournalOrdering::parse(&bogus), None);
        }
    }

    #[test]
    fn bound_store_satisfies_required_need_and_launch_readiness(
        max_bytes in 1u64..1_000_000,
        range_read in any::<bool>(),
        atomic_batch in any::<bool>(),
        ordering in arb_journal_ordering(),
        backend in arb_store_backend(),
    ) {
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            "blobs".to_owned(),
            StorageNeed {
                spec: NeedSpec::BlobQuota {
                    scope: SharedScope::World,
                    max_total_bytes: max_bytes,
                    max_object_bytes: max_bytes,
                    access: BlobAccess::PrivateWorld,
                    range_read,
                },
                required: true,
            },
        );
        needs_map.insert(
            "journal".to_owned(),
            StorageNeed {
                spec: NeedSpec::DurableJournal {
                    scope: JournalScope::WorldRun,
                    ordering,
                    max_entry_bytes: max_bytes,
                    retention: Retention::Forever,
                    durability: Some(Durability::SyncLocal),
                },
                required: true,
            },
        );
        needs_map.insert(
            "kv".to_owned(),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::WorldUser,
                    max_bytes,
                    atomic_batch,
                },
                required: true,
            },
        );
        needs_map.insert(
            "scratch".to_owned(),
            StorageNeed {
                spec: NeedSpec::EphemeralSessionScratch { max_bytes },
                required: false,
            },
        );

        let needs = StorageNeeds { needs: needs_map };
        prop_assert!(!needs.is_empty());
        prop_assert!(!needs.is_ephemeral_only());
        prop_assert_eq!(needs.required().count(), 3);

        let store = StorageStore {
            backend,
            kinds: NeedKind::ALL.into_iter().collect(),
            max_bytes: Some(max_bytes.saturating_mul(4)),
            durability: StoreDurability::ReplicatedQuorum,
            range_read,
            atomic_batch,
            session_wipe: true,
            orderings: BTreeSet::from([ordering]),
        };

        let mut stores = BTreeMap::new();
        stores.insert("primary".to_owned(), store);

        let mut bindings = BTreeMap::new();
        for name in ["blobs", "journal", "kv", "scratch"] {
            bindings.insert(name.to_owned(), "primary".to_owned());
        }
        let plane = StoragePlane { stores, bindings };

        let report = bind_storage_needs(&needs, &plane);
        prop_assert!(report.is_launch_ready(&needs));
        prop_assert_eq!(report.shortfall_count(), 0);
        prop_assert!(report.orphan_bindings.is_empty());
        for name in ["blobs", "journal", "kv", "scratch"] {
            prop_assert_eq!(report.bound_store(name), Some("primary"));
        }
    }

    #[test]
    fn optional_vs_required_shortfall_and_capacity_consumption_order(
        first_bytes in 10u64..100_000,
        extra_bytes in 1u64..100_000,
        second_required in any::<bool>(),
    ) {
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            "a_first".to_owned(),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::World,
                    max_bytes: first_bytes,
                    atomic_batch: false,
                },
                required: true,
            },
        );
        needs_map.insert(
            "b_second".to_owned(),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::World,
                    max_bytes: extra_bytes,
                    atomic_batch: false,
                },
                required: second_required,
            },
        );
        let needs = StorageNeeds { needs: needs_map };

        let store = StorageStore {
            backend: StoreBackend::Redb,
            kinds: BTreeSet::from([NeedKind::KvScoped]),
            // Exact capacity for a_first; leaves 0 bytes for b_second.
            max_bytes: Some(first_bytes),
            durability: StoreDurability::SyncLocal,
            range_read: false,
            atomic_batch: false,
            session_wipe: false,
            orderings: BTreeSet::new(),
        };

        let mut stores = BTreeMap::new();
        stores.insert("shared".to_owned(), store);
        let mut bindings = BTreeMap::new();
        bindings.insert("a_first".to_owned(), "shared".to_owned());
        bindings.insert("b_second".to_owned(), "shared".to_owned());
        bindings.insert("z_orphan".to_owned(), "shared".to_owned());

        let plane = StoragePlane { stores, bindings };
        let report = bind_storage_needs(&needs, &plane);

        prop_assert_eq!(report.bound_store("a_first"), Some("shared"));
        prop_assert_eq!(report.bound_store("b_second"), None);
        prop_assert_eq!(report.shortfall_count(), 1);
        prop_assert_eq!(report.is_launch_ready(&needs), !second_required);
        prop_assert_eq!(report.orphan_bindings, vec!["z_orphan".to_owned()]);

        match report.outcomes.get("b_second") {
            Some(BindingOutcome::Shortfall(reasons)) => {
                prop_assert!(reasons.contains(&Shortfall::CapacityExceeded {
                    store: "shared".to_owned(),
                    need_bytes: extra_bytes,
                    remaining_bytes: 0,
                }), "expected CapacityExceeded");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected CapacityExceeded shortfall for b_second, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn toml_parsers_reject_invalid_names_and_unknown_kinds(
        bad_prefix in "[A-Z0-9]",
        tail in "[a-z0-9_]{0,12}",
        max_bytes in 1u64..100_000,
    ) {
        let bad_name = format!("{bad_prefix}{tail}");
        let bad_need_toml = format!(
            "[storage.needs.\"{bad_name}\"]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\n"
        );
        prop_assert!(storage_needs_from_app_toml(&bad_need_toml).is_err());

        let unknown_kind_toml = format!(
            "[storage.needs.scratch]\nkind = \"unknown_kind_{tail}\"\nmax_bytes = {max_bytes}\n"
        );
        prop_assert!(storage_needs_from_app_toml(&unknown_kind_toml).is_err());

        let valid_plane_toml = format!(
            "[stores.local]\nbackend = \"redb\"\nkinds = [\"ephemeral_session_scratch\"]\ndurability = \"ephemeral\"\nsession_wipe = true\nmax_bytes = {max_bytes}\n\n[bindings]\nscratch = \"local\"\n"
        );
        let parsed = storage_plane_from_toml(&valid_plane_toml);
        prop_assert!(parsed.is_ok());
    }
}
