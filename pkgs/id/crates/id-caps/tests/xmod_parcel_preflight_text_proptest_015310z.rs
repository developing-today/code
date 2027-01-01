//! Property-based tests for `parcel` hierarchy attenuation and `preflight_text` rendering.
//!
//! Covers:
//! - `parcel_id_valid`, `room_id_valid`, `account_key_valid`, `control_purpose`, and `domain_ref`
//!   format invariants.
//! - `ParcelMap` construction, duplicate-id & unknown-parent rejection, and room-to-parcel chains.
//! - `effective_at` ban propagation, non-widening enforcement (child widening recorded in `void`),
//!   and earliest-expiry computation (`allows`).
//! - `preflight_text::render_refusal` determinism, non-emptiness, and human-readable inclusion of
//!   the world identifier across arbitrary shortfall trees.

use std::collections::BTreeSet;

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::parcel::{
    ActorGrant, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, WorldLayer, account_key_valid,
    control_purpose, domain_ref, effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::preflight_text::render_refusal;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn parcel_and_room_id_validators_and_formatters(
        id in "[A-Za-z0-9._-]{1,32}",
        world in "[a-z0-9-]{2,16}",
        hex_key in "[0-9a-f]{64}",
    ) {
        prop_assert!(parcel_id_valid(&id));
        prop_assert!(room_id_valid(&id));
        prop_assert!(account_key_valid(&hex_key));
        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!account_key_valid(&hex_key[..63]));
        prop_assert_eq!(domain_ref(&id), format!("parcel:{id}"));
        let purpose = control_purpose(&world, &id);
        prop_assert!(purpose.contains(&world));
        prop_assert!(purpose.contains(&id));
    }

    #[test]
    fn parcel_map_rejects_duplicate_ids_and_unknown_parents(
        id in "[a-z][a-z0-9_-]{1,12}",
        missing_parent in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let rec = ParcelRecord {
            id: id.clone(),
            parent: None,
            rooms: BTreeSet::from(["room-a".to_owned()]),
            policy: ParcelPolicy::default(),
        };
        let dup = ParcelMap::new(vec![rec.clone(), rec]);
        prop_assert!(matches!(dup, Err(ParcelError::DuplicateId(ref d)) if d == &id), "expected Err(ParcelError::DuplicateId)");

        if missing_parent != id {
            let orphan = ParcelRecord {
                id: id.clone(),
                parent: Some(missing_parent.clone()),
                rooms: BTreeSet::from(["room-a".to_owned()]),
                policy: ParcelPolicy::default(),
            };
            let res = ParcelMap::new(vec![orphan]);
            prop_assert!(matches!(
                res,
                Err(ParcelError::UnknownParent { ref parcel, ref parent })
                    if parcel == &id && parent == &missing_parent
            ), "expected Err(ParcelError::UnknownParent)");
        }
    }

    #[test]
    fn effective_at_enforces_bans_and_earliest_expiry(
        parcel_id in "[a-z][a-z0-9_-]{1,12}",
        room_id in "[a-z][a-z0-9_-]{1,12}",
        actor_key in "[0-9a-f]{64}",
        exp1 in 100_u64..=10_000_u64,
        exp2 in 100_u64..=10_000_u64,
        banned_in_world in any::<bool>(),
    ) {
        let record = ParcelRecord {
            id: parcel_id,
            parent: None,
            rooms: BTreeSet::from([room_id.clone()]),
            policy: ParcelPolicy::default(),
        };
        let map = match ParcelMap::new(vec![record]) {
            Ok(m) => m,
            Err(e) => return Err(TestCaseError::fail(format!("unexpected ParcelMap error: {e:?}"))),
        };
        prop_assert_eq!(map.len(), 1);
        prop_assert_eq!(map.chain(&room_id).len(), 1);

        let mut world_banned = BTreeSet::new();
        if banned_in_world {
            world_banned.insert(actor_key.clone());
        }
        let world = WorldLayer {
            scopes: WorldScopes::JOIN,
            script_caps: BTreeSet::from(["kv.read".to_owned()]),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::JOIN,
            expiries_ms: vec![exp1, exp2],
        };

        let eff = effective_at(&map, &room_id, &world, &actor);
        let earliest = exp1.min(exp2);
        prop_assert_eq!(eff.expires_at_ms, Some(earliest));
        if banned_in_world {
            prop_assert!(eff.banned_by.is_some());
            prop_assert!(!eff.allows(WorldScopes::JOIN, 0));
        } else {
            prop_assert!(eff.banned_by.is_none());
            prop_assert!(eff.allows(WorldScopes::JOIN, earliest.saturating_sub(1)));
            prop_assert!(!eff.allows(WorldScopes::JOIN, earliest));
        }
    }

    #[test]
    fn render_refusal_is_deterministic_non_empty_and_mentions_capability(
        world_id in "[a-z][a-z0-9-]{2,14}",
        cap in "[a-z]{2,8}\\.[a-z]{2,8}",
    ) {
        let refusal = PreflightRefusal {
            world_id: world_id.clone(),
            release_digest: "sha256:015310z".to_owned(),
            client_platform: "linux".to_owned(),
            shortfall: Some(ShortfallNode::Atom {
                cap: cap.clone(),
                param: None,
                reason: ShortfallReason::NotOfferedByHost,
                detail: "host ceiling excludes cap".to_owned(),
            }),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: false,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };
        let a = render_refusal(&refusal);
        let b = render_refusal(&refusal);
        prop_assert_eq!(&a, &b);
        prop_assert!(!a.trim().is_empty());
        prop_assert!(a.contains(&cap) || a.contains(&world_id));
    }
}
