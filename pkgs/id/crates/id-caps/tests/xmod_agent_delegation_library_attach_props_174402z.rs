#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `agent_delegation` and `library_attach` (`id-caps`, 174402z).
//! Refs #4403, #25105.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, EdgeScopes,
    MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join,
    verify_join_audited,
};
use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, DetachRefusal, EntityRecord, LibraryOffer, LibraryVersion,
    StateWriteRefusal,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn agent_delegation_lifecycle_bounds_and_refusals(
        owner_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9_-]{2,12}",
        role_name in "[a-z][a-z0-9_-]{2,12}",
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        now in 1u64..=1_000_000u64,
    ) {
        prop_assume!(owner_seed != other_seed);
        let owner_sk = SigningKey::from_bytes(&owner_seed);
        let other_sk = SigningKey::from_bytes(&other_seed);
        let agent_sk = SigningKey::from_bytes(&agent_seed);
        let agent = AgentId::from_verifying_key(&agent_sk.verifying_key());

        prop_assert_eq!(agent.to_hex().len(), 64);
        prop_assert!(agent.verifying_key().is_ok());

        // Lifetime out-of-bounds is rejected.
        prop_assert_eq!(
            Role::new(&role_name, WorldScopes::JOIN, vec![world_name.clone()], MIN_LIFETIME_SECS - 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );
        prop_assert_eq!(
            Role::new(&role_name, WorldScopes::JOIN, vec![world_name.clone()], MAX_LIFETIME_SECS + 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );

        let role = Role::new(
            &role_name,
            WorldScopes::JOIN | WorldScopes::CHAT,
            vec![world_name.clone()],
            lifetime,
        )
        .unwrap();
        prop_assert!(role.applies_to(&world_name));
        prop_assert!(!role.applies_to("other-world"));

        // Binding to an unlisted world is refused.
        prop_assert_eq!(
            RoleBinding::bind(&owner_sk, "other-world", &role, agent),
            Err(DelegationRefusal::RoleNotInWorld)
        );

        let binding = RoleBinding::bind(&owner_sk, &world_name, &role, agent).unwrap();
        prop_assert!(binding.verify_signature().is_ok());

        // Non-owner cannot issue delegation.
        prop_assert_eq!(
            Delegation::issue(&other_sk, &binding, WorldScopes::JOIN, now, DEFAULT_LIFETIME_SECS),
            Err(DelegationRefusal::NotOwner)
        );
        // Widening beyond ceiling is refused.
        prop_assert_eq!(
            Delegation::issue(&owner_sk, &binding, WorldScopes::BUILDER, now, DEFAULT_LIFETIME_SECS),
            Err(DelegationRefusal::WidenedBeyondCeiling)
        );

        let del = Delegation::issue(&owner_sk, &binding, WorldScopes::JOIN, now, lifetime).unwrap();
        prop_assert_eq!(del.depth, DELEGATION_DEPTH);
        prop_assert_eq!(del.expires_at, now.saturating_add(lifetime));
        prop_assert_eq!(del.proof_ref().len(), 64);

        // Valid join before expiry succeeds and produces an audit event.
        let (res, event) = verify_join_audited(&binding, Some(&del), &world_name, now, "join");
        let grant = res.unwrap();
        prop_assert_eq!(grant.agent, agent);
        prop_assert_eq!(grant.world, world_name.clone());
        prop_assert_eq!(grant.role, role_name.clone());
        prop_assert_eq!(event.proof_ref, Some(del.proof_ref()));

        // Missing delegation or expired token is refused.
        prop_assert_eq!(
            verify_join(&binding, None, &world_name, now),
            Err(DelegationRefusal::NoDelegation)
        );
        prop_assert_eq!(
            verify_join(&binding, Some(&del), &world_name, del.expires_at),
            Err(DelegationRefusal::Expired)
        );

        // Redelegation (depth != 1) is refused.
        let mut redeg = del.clone();
        redeg.depth = 2;
        prop_assert_eq!(
            verify_join(&binding, Some(&redeg), &world_name, now),
            Err(DelegationRefusal::Redelegated)
        );

        // Edge scope authorization requires matching binding + delegation.
        let edge_str = format!("world:{world_name} role:{role_name}");
        let edge = EdgeScopes::parse(&edge_str).unwrap();
        prop_assert!(authorize_edge(&edge, Some(&binding), Some(&del), now).is_ok());
        prop_assert_eq!(
            authorize_edge(&edge, None, Some(&del), now),
            Err(DelegationRefusal::NoRoleBinding)
        );
    }

    #[test]
    fn library_attach_version_roundtrip_and_intersection_invariants(
        major in 0u64..100u64,
        minor in 0u64..100u64,
        patch in 0u64..100u64,
        entity_id in "[a-z][a-z0-9_]{2,10}",
        lib_id in "[a-z][a-z0-9_]{2,10}",
        payload in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let ver_str = format!("{major}.{minor}.{patch}");
        let parsed = LibraryVersion::parse(&ver_str).unwrap();
        prop_assert_eq!(parsed, LibraryVersion { major, minor, patch });
        prop_assert_eq!(parsed.to_string(), ver_str);
        prop_assert!(LibraryVersion::parse("not-a-version").is_err());

        let ceiling = BTreeSet::from(["cap.a".to_owned(), "cap.b".to_owned()]);
        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("widget".to_owned(), BTreeSet::from(["author".to_owned()]));
        let mut reg = AttachmentRegistry::new(ceiling, attach_capable);

        // Unknown entity refused.
        let offer = LibraryOffer {
            library_id: lib_id.clone(),
            version: parsed,
            requirements: BTreeSet::from(["cap.a".to_owned()]),
            declares_migration: false,
        };
        prop_assert_eq!(
            reg.attach("owner", &entity_id, offer.clone()),
            Err(AttachRefusal::UnknownEntity)
        );

        reg.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "widget".to_owned(),
            owner: "owner".to_owned(),
            held_caps: BTreeSet::from(["cap.a".to_owned(), "cap.outside_ceiling".to_owned()]),
        });

        // Unauthorized actor refused.
        prop_assert_eq!(
            reg.attach("stranger", &entity_id, offer.clone()),
            Err(AttachRefusal::NotAuthorized { actor: "stranger".to_owned() })
        );

        // Capability widening outside (entity held ∩ world ceiling) is refused exhaustively.
        let wide_offer = LibraryOffer {
            library_id: lib_id.clone(),
            version: parsed,
            requirements: BTreeSet::from([
                "cap.a".to_owned(),
                "cap.b".to_owned(),
                "cap.outside_ceiling".to_owned(),
            ]),
            declares_migration: false,
        };
        prop_assert_eq!(
            reg.attach("owner", &entity_id, wide_offer),
            Err(AttachRefusal::CapabilityWidening {
                widening: BTreeSet::from([
                    "cap.b".to_owned(),
                    "cap.outside_ceiling".to_owned(),
                ]),
            })
        );

        // Valid attach takes effect on begin_tick.
        prop_assert!(reg.attach("author", &entity_id, offer.clone()).is_ok());
        prop_assert_eq!(
            reg.attach("author", &entity_id, offer),
            Err(AttachRefusal::AlreadyAttached { version: parsed })
        );
        prop_assert_eq!(
            reg.put_state(&entity_id, &lib_id, payload.clone()),
            Err(StateWriteRefusal::NotAttached)
        );

        let snap = reg.begin_tick();
        prop_assert!(snap.is_attached(&entity_id, &lib_id));
        prop_assert_eq!(snap.resolve(&entity_id, &lib_id).unwrap().version, parsed);

        // Live state write/read round-trip while attached.
        prop_assert!(reg.put_state(&entity_id, &lib_id, payload.clone()).is_ok());
        prop_assert_eq!(reg.get_state(&entity_id, &lib_id), Some(payload.as_slice()));

        // Detach takes effect on next tick and parks state inert.
        prop_assert_eq!(
            reg.detach("stranger", &entity_id, &lib_id),
            Err(DetachRefusal::NotAuthorized { actor: "stranger".to_owned() })
        );
        prop_assert!(reg.detach("owner", &entity_id, &lib_id).is_ok());
        let snap2 = reg.begin_tick();
        prop_assert!(!snap2.is_attached(&entity_id, &lib_id));
        prop_assert_eq!(reg.get_state(&entity_id, &lib_id), None);
        let inert = reg.inert_entries(&entity_id, &lib_id, parsed.major);
        prop_assert_eq!(inert.len(), 1);
        prop_assert_eq!(inert[0].bytes.as_slice(), payload.as_slice());
        prop_assert_eq!(reg.drop_inert("owner", &entity_id, &lib_id, parsed.major), Ok(1));
    }
}
