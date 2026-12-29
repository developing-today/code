//! Cross-module property-based tests for `parcel`, `role_config`, and `world_scopes`.
//!
//! Covers:
//! - `parcel` ID validation, `ParcelMap` parent-room containment enforcement, and `chain()` ordering.
//! - `role_config` `starter_roles()` validation and `RoleRegistry` install/lookup invariants.
//! - `world_scopes` `from_bits` unknown-bit rejection, implication closure, and non-amplifying
//!   `attenuate()`.

use std::collections::BTreeSet;

use id_caps::parcel::{
    MAX_PARCEL_ID_BYTES, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, control_purpose,
    domain_ref, parcel_id_valid, room_id_valid,
};
use id_caps::role_config::{RoleRegistry, starter_roles};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_scopes_attenuation_never_amplifies_and_rejects_unknown_bits(
        parent_raw in any::<u8>(),
        req_raw in any::<u8>(),
    ) {
        let recognized = WorldScopes::all_recognized().bits();
        if parent_raw & !recognized != 0 {
            prop_assert!(WorldScopes::from_bits(parent_raw).is_none());
        } else {
            let parent = WorldScopes::from_bits(parent_raw)
                .ok_or_else(|| TestCaseError::fail("recognized scope bits must parse"))?;
            let req = WorldScopes::from_bits(req_raw & recognized)
                .ok_or_else(|| TestCaseError::fail("masked scope bits must parse"))?;
            let implied = parent.implied();
            prop_assert!(implied.contains(parent));
            // Current contract: attenuation is delegation-only — Some
            // iff the holder carries DELEGATE, the request carries JOIN,
            // and the implied set covers the request.
            prop_assert_eq!(
                parent.attenuate(req).is_some(),
                parent.contains(WorldScopes::DELEGATE)
                    && req.contains(WorldScopes::JOIN)
                    && implied.contains(req)
            );
            if let Some(att) = parent.attenuate(req) {
                prop_assert!(implied.contains(att));
                prop_assert_eq!(att, req);
            }
        }
    }

    #[test]
    fn parcel_map_nesting_containment_and_id_validation_invariants(
        parent_id in "[a-z][a-z0-9_-]{1,16}",
        child_suffix in "[a-z0-9]{1,8}",
        room_shared in "[a-z][a-z0-9_-]{1,16}",
        room_outside in "out_[a-z0-9]{1,12}",
        world_id in "[a-z][a-z0-9-]{1,16}",
    ) {
        let child_id = format!("{parent_id}-{child_suffix}");
        prop_assert!(parcel_id_valid(&parent_id));
        prop_assert!(parcel_id_valid(&child_id));
        prop_assert!(room_id_valid(&room_shared));
        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!parcel_id_valid(&"a".repeat(MAX_PARCEL_ID_BYTES + 1)));
        prop_assert!(control_purpose(&world_id, &parent_id).contains(&parent_id));
        prop_assert!(domain_ref(&parent_id).contains(&parent_id));

        let parent_rec = ParcelRecord {
            id: parent_id.clone(),
            parent: None,
            rooms: BTreeSet::from([room_shared.clone()]),
            policy: ParcelPolicy::default(),
        };
        let valid_child = ParcelRecord {
            id: child_id.clone(),
            parent: Some(parent_id.clone()),
            rooms: BTreeSet::from([room_shared.clone()]),
            policy: ParcelPolicy::default(),
        };
        let map = ParcelMap::new(vec![parent_rec.clone(), valid_child])
            .map_err(|err| TestCaseError::fail(format!("valid nested parcel map failed: {err}")))?;
        prop_assert_eq!(map.len(), 2);
        let chain = map.chain(&room_shared);
        prop_assert_eq!(chain.len(), 2);
        // Current contract: chain() is root-first (parent, then child).
        prop_assert_eq!(chain[0].id.as_str(), parent_id.as_str());
        prop_assert_eq!(chain[1].id.as_str(), child_id.as_str());

        let bad_child = ParcelRecord {
            id: child_id,
            parent: Some(parent_id),
            rooms: BTreeSet::from([room_outside]),
            policy: ParcelPolicy::default(),
        };
        prop_assert!(matches!(
            ParcelMap::new(vec![parent_rec, bad_child]),
            Err(ParcelError::OutsideParent { .. })
        ), "expected bad_child");
    }

    #[test]
    fn role_config_starters_validate_and_install_cleanly(
        world in "[a-z][a-z0-9-]{1,16}",
        actor in "[a-z][a-z0-9_-]{1,12}",
        now in 1_u64..1_000_000,
    ) {
        let starters = starter_roles();
        prop_assert!(!starters.is_empty());
        for def in &starters {
            prop_assert!(def.validate().is_ok());
        }

        let mut registry = RoleRegistry::new(world.clone());
        prop_assert_eq!(registry.world(), world.as_str());
        let outcomes = registry.install_starters(&actor, now);
        prop_assert_eq!(outcomes.len(), starters.len());
        prop_assert_eq!(registry.records().len(), starters.len());
        for def in &starters {
            prop_assert!(registry.record(&def.name).is_some());
        }
    }
}
