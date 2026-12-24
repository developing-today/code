//! Cross-module property-based tests for the `storage_binding` x `storage_needs` x `parcel` seam.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-23T20:08:29Z`
//! - Timestamp (`America/Chicago`): `2026-12-23T14:08:29-06:00`
//! - Seed: `Gemini|2026-12-23T20:08:29Z|2026-12-23T14:08:29-06:00`

use std::collections::{BTreeMap, BTreeSet};

use id_caps::parcel::{
    ActorGrant, ParcelMap, ParcelPolicy, ParcelRecord, WORLD_DOMAIN, WorldLayer, control_purpose,
    domain_ref, effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::storage_binding::{
    StoragePlane, StorageStore, StoreBackend, StoreDurability, bind_storage_needs,
};
use id_caps::storage_needs::{
    JournalOrdering, NeedKind, storage_needs_from_app_toml,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_kv_storage_need_binds_and_launches_when_store_satisfies_terms(
        need_name in "[a-z][a-z0-9_]{1,12}",
        max_bytes in 1_024_u64..=1_048_576_u64,
        atomic_batch in any::<bool>(),
        required in any::<bool>(),
    ) {
        let toml_src = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"kv_scoped\"\n\
             scope = \"world_user\"\n\
             max_bytes = {max_bytes}\n\
             atomic_batch = {atomic_batch}\n\
             required = {required}\n"
        );
        let Ok(needs) = storage_needs_from_app_toml(&toml_src) else {
            prop_assert!(false, "valid kv_scoped storage need TOML should parse");
            return Ok(());
        };
        prop_assert!(!needs.is_empty());
        prop_assert!(!needs.is_ephemeral_only());

        let mut stores = BTreeMap::new();
        stores.insert(
            "kv-main".to_owned(),
            StorageStore {
                backend: StoreBackend::SqliteLitestream,
                kinds: BTreeSet::from([NeedKind::KvScoped]),
                max_bytes: Some(max_bytes),
                durability: StoreDurability::SyncLocal,
                range_read: false,
                atomic_batch,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let mut bindings = BTreeMap::new();
        bindings.insert(need_name.clone(), "kv-main".to_owned());
        let plane = StoragePlane { stores, bindings };

        let report = bind_storage_needs(&needs, &plane);
        prop_assert!(report.is_launch_ready(&needs));
        prop_assert_eq!(report.bound_store(&need_name), Some("kv-main"));
        prop_assert_eq!(report.shortfall_count(), 0);
    }

    #[test]
    fn prop_unbound_required_need_blocks_launch_while_optional_allows(
        need_name in "[a-z][a-z0-9_]{1,12}",
        max_bytes in 1_024_u64..=1_048_576_u64,
        required in any::<bool>(),
    ) {
        let toml_src = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"durable_journal\"\n\
             scope = \"world_run\"\n\
             ordering = \"strict_chain\"\n\
             max_entry_bytes = {max_bytes}\n\
             retention = \"forever\"\n\
             required = {required}\n"
        );
        let Ok(needs) = storage_needs_from_app_toml(&toml_src) else {
            prop_assert!(false, "valid durable_journal TOML should parse");
            return Ok(());
        };
        let empty_plane = StoragePlane::default();
        let report = bind_storage_needs(&needs, &empty_plane);

        prop_assert_eq!(report.bound_store(&need_name), None);
        prop_assert_eq!(report.shortfall_count(), 1);
        prop_assert_eq!(report.is_launch_ready(&needs), !required);
    }

    #[test]
    fn prop_storage_enum_parse_roundtrips(
        backend_idx in 0..StoreBackend::ALL.len(),
        dur_idx in 0..StoreDurability::ALL.len(),
        kind_idx in 0..NeedKind::ALL.len(),
        ord_idx in 0..JournalOrdering::ALL.len(),
    ) {
        let backend = StoreBackend::ALL[backend_idx];
        let dur = StoreDurability::ALL[dur_idx];
        let kind = NeedKind::ALL[kind_idx];
        let ord = JournalOrdering::ALL[ord_idx];

        prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        prop_assert_eq!(StoreDurability::parse(dur.as_str()), Some(dur));
        prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
    }

    #[test]
    fn prop_parcel_map_hierarchy_and_effective_ban_enforcement(
        parcel_id in "[a-z][a-z0-9._-]{1,12}",
        room_id in "[a-z][a-z0-9._-]{1,12}",
        actor_key in "[a-z][a-z0-9]{2,12}",
        banned_in_parcel in any::<bool>(),
    ) {
        prop_assert!(parcel_id_valid(&parcel_id));
        prop_assert!(room_id_valid(&room_id));
        prop_assert!(control_purpose("w1", &parcel_id).contains(&parcel_id));
        prop_assert!(domain_ref(&parcel_id).contains(&parcel_id));

        let mut banned = BTreeSet::new();
        if banned_in_parcel {
            banned.insert(actor_key.clone());
        }
        let rec = ParcelRecord {
            id: parcel_id.clone(),
            parent: None,
            rooms: BTreeSet::from([room_id.clone()]),
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::JOIN),
                script_caps: None,
                asset_classes: None,
                banned,
            },
        };
        let Ok(map) = ParcelMap::new(vec![rec]) else {
            prop_assert!(false, "single valid parcel record should build ParcelMap");
            return Ok(());
        };
        prop_assert_eq!(map.len(), 1);
        prop_assert!(!map.is_empty());
        prop_assert!(map.get(&parcel_id).is_some());
        prop_assert_eq!(map.chain(&room_id).len(), 1);

        let world = WorldLayer {
            scopes: WorldScopes::JOIN,
            script_caps: BTreeSet::new(),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::JOIN,
            expiries_ms: Vec::new(),
        };
        let eff = effective_at(&map, &room_id, &world, &actor);
        if banned_in_parcel {
            prop_assert!(!eff.allows(WorldScopes::JOIN, 1_000));
            prop_assert_ne!(eff.banned_by.as_deref(), Some(WORLD_DOMAIN));
        } else {
            prop_assert!(eff.allows(WorldScopes::JOIN, 1_000));
            prop_assert!(eff.banned_by.is_none());
        }
    }
}
