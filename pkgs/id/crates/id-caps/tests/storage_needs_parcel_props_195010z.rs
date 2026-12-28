//! Property-based tests for `storage_needs` and `parcel` invariants.
//!
//! Run tag: 195010z | Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use id_caps::parcel::{
    ActorGrant, MAX_PARCEL_ID_BYTES, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord,
    WORLD_DOMAIN, WorldLayer, control_purpose, domain_ref, effective_at, parcel_id_valid,
    room_id_valid,
};
use id_caps::storage_needs::{
    JournalOrdering, LOCATION_FIELDS, MAX_NEED_NAME_BYTES, NeedKind,
    storage_needs_from_app_toml,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn storage_need_kind_and_ordering_round_trip(
        kind_idx in 0..NeedKind::ALL.len(),
        ord_idx in 0..JournalOrdering::ALL.len(),
        loc_idx in 0..LOCATION_FIELDS.len(),
    ) {
        let kind = NeedKind::ALL[kind_idx];
        prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        prop_assert_eq!(kind.to_string(), kind.as_str());
        prop_assert_eq!(kind.is_durable(), !matches!(kind, NeedKind::Ephemeral));

        let ord = JournalOrdering::ALL[ord_idx];
        prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));

        // Location fields inside a storage need declaration must be rejected.
        let forbidden = LOCATION_FIELDS[loc_idx];
        let toml_src = format!(
            "[storage_needs.cache]\nkind = "ephemeral"\n{forbidden} = "/tmp/leak"\n"
        );
        prop_assert!(storage_needs_from_app_toml(&toml_src).is_err());
    }

    #[test]
    fn storage_needs_valid_ephemeral_and_oversized_name_rejection(
        name in "[a-z][a-z0-9_]{0,20}",
        extra_len in 1usize..16,
    ) {
        let valid_toml = format!(
            "[storage_needs.{name}]\nkind = "ephemeral"\nrequired = true\n"
        );
        let Ok(needs) = storage_needs_from_app_toml(&valid_toml) else {
            return Err(TestCaseError::fail("valid ephemeral storage need must parse"));
        };
        prop_assert!(!needs.is_empty());
        prop_assert!(needs.is_ephemeral_only());
        let req: Vec<&str> = needs.required().collect();
        prop_assert_eq!(req, vec![name.as_str()]);

        let oversized = "a".repeat(MAX_NEED_NAME_BYTES + extra_len);
        let bad_toml = format!(
            "[storage_needs.{oversized}]\nkind = "ephemeral"\n"
        );
        prop_assert!(storage_needs_from_app_toml(&bad_toml).is_err());
    }

    #[test]
    fn parcel_identifiers_and_hierarchy_validation(
        p_id in "[a-z][a-z0-9_-]{1,16}",
        c_id in "[a-z][a-z0-9_-]{1,16}",
        room_a in "[a-z][a-z0-9_-]{1,16}",
        room_b in "[a-z][a-z0-9_-]{1,16}",
    ) {
        prop_assume!(p_id != c_id);
        prop_assume!(room_a != room_b);

        prop_assert!(parcel_id_valid(&p_id));
        prop_assert!(room_id_valid(&room_a));
        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!parcel_id_valid(&"x".repeat(MAX_PARCEL_ID_BYTES + 1)));
        prop_assert!(control_purpose("world-1", &p_id).contains(&p_id));
        prop_assert!(domain_ref(&p_id).contains(&p_id));

        let parent = ParcelRecord {
            id: p_id.clone(),
            parent: None,
            rooms: BTreeSet::from([room_a.clone(), room_b.clone()]),
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::GUEST),
                script_caps: None,
                asset_classes: None,
                banned: BTreeSet::new(),
            },
        };
        let child = ParcelRecord {
            id: c_id.clone(),
            parent: Some(p_id.clone()),
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::JOIN),
                script_caps: None,
                asset_classes: None,
                banned: BTreeSet::new(),
            },
        };
        let Ok(map) = ParcelMap::new(vec![parent.clone(), child]) else {
            return Err(TestCaseError::fail("valid parent-child parcel hierarchy must build"));
        };
        prop_assert_eq!(map.len(), 2);
        prop_assert!(!map.is_empty());
        prop_assert!(map.get(&p_id).is_some());

        let chain_a: Vec<&str> = map.chain(&room_a).into_iter().map(|r| r.id.as_str()).collect();
        prop_assert_eq!(chain_a, vec![p_id.as_str(), c_id.as_str()]);
        let chain_b: Vec<&str> = map.chain(&room_b).into_iter().map(|r| r.id.as_str()).collect();
        prop_assert_eq!(chain_b, vec![p_id.as_str()]);

        // Child claiming a room outside parent must be rejected with OutsideParent.
        let outside_child = ParcelRecord {
            id: c_id,
            parent: Some(p_id),
            rooms: BTreeSet::from(["orphan-room".to_owned()]),
            policy: ParcelPolicy {
                scopes: None,
                script_caps: None,
                asset_classes: None,
                banned: BTreeSet::new(),
            },
        };
        let res = ParcelMap::new(vec![parent, outside_child]);
        prop_assert!(matches!(res, Err(ParcelError::OutsideParent { .. })));
    }

    #[test]
    fn effective_at_enforces_world_ban_and_expiry_bounds(
        actor_hex in "[0-9a-f]{16}",
        expiry_ms in 1_000u64..100_000,
        now_ms in 0u64..150_000,
        world_banned in any::<bool>(),
    ) {
        let Ok(map) = ParcelMap::new(Vec::new()) else {
            return Err(TestCaseError::fail("empty ParcelMap must construct"));
        };
        let mut banned = BTreeSet::new();
        if world_banned {
            banned.insert(actor_hex.clone());
        }
        let world = WorldLayer {
            scopes: WorldScopes::GUEST,
            script_caps: BTreeSet::new(),
            banned,
        };
        let actor = ActorGrant {
            key: actor_hex.to_ascii_uppercase(),
            scopes: WorldScopes::JOIN,
            expiries_ms: vec![expiry_ms],
        };
        let eff = effective_at(&map, "room-1", &world, &actor);
        if world_banned {
            prop_assert_eq!(eff.banned_by.as_deref(), Some(WORLD_DOMAIN));
            prop_assert!(!eff.allows(WorldScopes::JOIN, now_ms));
        } else {
            prop_assert!(eff.banned_by.is_none());
            prop_assert_eq!(eff.allows(WorldScopes::JOIN, now_ms), now_ms < expiry_ms);
        }
    }
}
