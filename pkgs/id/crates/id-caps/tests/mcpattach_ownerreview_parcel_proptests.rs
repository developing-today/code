//! Property-based tests for `mcp_attach`, `owner_review`, and `parcel`.
//!
//! Covers MCP attachment policy & tick transitions, owner review queue expiry
//! and key formatting, and parcel map validation, nesting, and effective-scope
//! non-widening / ban enforcement.

use std::collections::BTreeSet;

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::owner_review::{ReviewError, ReviewQueue, WorldReview, short_key};
use id_caps::parcel::{
    ActorGrant, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, WorldLayer, account_key_valid,
    control_purpose, domain_ref, effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

struct AlwaysMcp;
impl McpPublicationResolver for AlwaysMcp {
    fn resolve(&self, target: &str) -> McpResolution {
        McpResolution::Mcp {
            endpoint: format!("https://mcp.invalid/{target}"),
        }
    }
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

proptest! {
    #[test]
    fn mcp_attach_duplicate_attach_is_idempotent_across_ticks(
        origin in arb_origin(),
        target in "[a-z0-9_-]{1,20}",
    ) {
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default().with(origin, true));
        let r1 = reg.attach([target.as_str()], origin, &AlwaysMcp);
        prop_assert_eq!(r1.staged, vec![target.clone()]);
        prop_assert!(r1.already_attached.is_empty());

        let r2 = reg.attach([target.as_str()], origin, &AlwaysMcp);
        prop_assert!(r2.staged.is_empty());
        prop_assert_eq!(r2.already_attached, vec![target.clone()]);

        let snap = reg.begin_tick();
        prop_assert!(snap.list_changed);
        prop_assert!(snap.get(&target).is_some());

        let r3 = reg.attach([target.as_str()], origin, &AlwaysMcp);
        prop_assert_eq!(r3.already_attached, vec![target.clone()]);
        prop_assert!(reg.detach(&target).is_ok());
        prop_assert_eq!(reg.detach(&target), Err(McpDetachRefusal::NotAttached));
    }

    #[test]
    fn owner_review_short_key_and_empty_queue_fail_closed(
        key in any::<[u8; 32]>(),
        ttl in 1u64..86_400,
        req_id in 1u64..10_000,
        now in any::<u64>(),
        world in "[a-z0-9_-]{1,16}",
    ) {
        let sk = short_key(&key);
        prop_assert!(!sk.is_empty());
        prop_assert!(sk.chars().all(|c| c.is_ascii_hexdigit()));

        let mut q = ReviewQueue::new(ttl);
        prop_assert!(q.pending().is_empty());
        prop_assert!(q.request(req_id).is_none());
        prop_assert!(q.expire(now).is_empty());
        prop_assert_eq!(
            q.deny(req_id, "owner", now),
            Err(ReviewError::NotPending { request_id: req_id })
        );

        let review = WorldReview::from_audit(&world, std::iter::empty::<&[_]>(), 10);
        prop_assert!(review.agents.is_empty());
        prop_assert!(review.agent(&key).is_none());
        prop_assert!(!review.render().is_empty());
    }

    #[test]
    fn parcel_identifiers_nesting_bans_and_non_widening(
        pid in "[A-Za-z0-9._-]{1,24}",
        room in "[A-Za-z0-9._-]{1,24}",
        actor_key in "[0-9a-f]{64}",
        banned in any::<bool>(),
        now_ms in 100u64..10_000,
    ) {
        prop_assert!(parcel_id_valid(&pid));
        prop_assert!(!parcel_id_valid(""));
        prop_assert!(room_id_valid(&room));
        prop_assert!(!room_id_valid(""));
        prop_assert!(account_key_valid(&actor_key));
        prop_assert!(!account_key_valid(&actor_key[..63]));
        prop_assert!(domain_ref(&pid).starts_with("parcel:"));
        prop_assert!(control_purpose("world-1", &pid).contains(&pid));

        let mut rooms = BTreeSet::new();
        rooms.insert(room.clone());
        let mut parcel_banned = BTreeSet::new();
        if banned {
            parcel_banned.insert(actor_key.clone());
        }

        // Parcel attempts to widen scopes beyond world ceiling (JOIN | BUILDER vs JOIN).
        let rec = ParcelRecord {
            id: pid.clone(),
            parent: None,
            rooms,
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::JOIN.union(WorldScopes::BUILDER)),
                script_caps: None,
                asset_classes: None,
                banned: parcel_banned,
            },
        };
        let Ok(map) = ParcelMap::new(vec![rec.clone()]) else {
            prop_assert!(false, "valid single parcel must construct");
            return Ok(());
        };
        prop_assert_eq!(map.len(), 1);
        prop_assert_eq!(map.chain(&room).len(), 1);

        // Duplicate parcel id is rejected.
        prop_assert!(matches!(
            ParcelMap::new(vec![rec.clone(), rec]),
            Err(ParcelError::DuplicateId(_))
        ));

        let world = WorldLayer {
            scopes: WorldScopes::JOIN,
            script_caps: BTreeSet::new(),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::JOIN.union(WorldScopes::BUILDER),
            expiries_ms: vec![now_ms + 500],
        };
        let eff = effective_at(&map, &room, &world, &actor);
        // Widening BUILDER beyond world ceiling must be stripped and recorded in `void`.
        prop_assert!(!eff.scopes.contains(WorldScopes::BUILDER));
        prop_assert!(!eff.void.is_empty());
        if banned {
            prop_assert!(eff.banned_by.is_some());
            prop_assert!(!eff.allows(WorldScopes::JOIN, now_ms));
        } else {
            prop_assert!(eff.banned_by.is_none());
            prop_assert!(eff.allows(WorldScopes::JOIN, now_ms));
            prop_assert!(!eff.allows(WorldScopes::JOIN, now_ms + 500));
        }
    }
}
