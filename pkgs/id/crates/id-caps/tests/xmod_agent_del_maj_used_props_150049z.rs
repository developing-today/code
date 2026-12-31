//! Cross-module property-based tests for `agent_delegation`, `agent_majority`,
//! and `used_caps` invariants (`id-caps` audit 2026-12-24T15:00:49Z).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join, verify_join_audited,
};
use id_caps::agent_majority::{
    EVENT_PROFILE_SET, ProfileStore, VisitorAct, VisitorError, Visitors, WorldProfile,
    starter_visitor_role,
};
use id_caps::role_config::RoleRegistry;
use id_caps::used_caps::{UsedCaps, UsedCapsError};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, ProviderRegistry};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn catalog() -> ProviderRegistry {
    ProviderRegistry::new(PRODUCTION_CATALOG_ENTRIES)
}

fn catalog_names() -> Vec<String> {
    catalog()
        .ordered_names()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn signing_key_from_byte(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

proptest! {
    #[test]
    fn agent_delegation_lifetime_and_join_verification_bounds(
        owner_seed in 1u8..120,
        agent_seed in 121u8..240,
        now in 1_000u64..1_000_000,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        delta in 0u64..=MAX_LIFETIME_SECS,
    ) {
        let owner = signing_key_from_byte(owner_seed);
        let other = signing_key_from_byte(owner_seed.wrapping_add(1));
        let agent = signing_key_from_byte(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());

        prop_assert_eq!(
            Role::new("helper", WorldScopes::GUEST, vec!["w1".to_owned()], MIN_LIFETIME_SECS - 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );
        prop_assert_eq!(
            Role::new("helper", WorldScopes::GUEST, vec!["w1".to_owned()], MAX_LIFETIME_SECS + 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );

        let role = Role::new("helper", WorldScopes::GUEST, vec!["w1".to_owned()], lifetime)
            .expect("in-range lifetime must succeed");
        let binding = RoleBinding::bind(&owner, "w1", &role, agent_id)
            .expect("role applies to w1");
        prop_assert!(binding.verify_signature().is_ok());

        // Widening beyond ceiling must be refused.
        prop_assert_eq!(
            Delegation::issue(&owner, &binding, WorldScopes::ALL, now, lifetime),
            Err(DelegationRefusal::WidenedBeyondCeiling)
        );

        let delegation = Delegation::issue(&owner, &binding, WorldScopes::JOIN, now, lifetime)
            .expect("subset of ceiling must issue");

        // Non-owner cannot renew.
        prop_assert_eq!(
            delegation.renew(&binding, &other, now, lifetime),
            Err(DelegationRefusal::NotOwner)
        );

        let check_at = now.saturating_add(delta);
        let (res, audit) = verify_join_audited(&binding, Some(&delegation), "w1", check_at);
        if check_at < delegation.expires_at {
            let grant = res.expect("valid delegation before expiry must grant");
            prop_assert_eq!(grant.agent, agent_id);
            prop_assert_eq!(grant.scopes, WorldScopes::JOIN);
            prop_assert_eq!(audit.outcome, "granted");
        } else {
            prop_assert_eq!(res, Err(DelegationRefusal::Expired));
            prop_assert_ne!(audit.outcome, "granted");
        }
    }

    #[test]
    fn agent_delegation_rejects_redelegation_and_tampering(
        owner_seed in 1u8..100,
        agent_seed in 101u8..200,
        bad_depth in 2u8..=10,
    ) {
        let owner = signing_key_from_byte(owner_seed);
        let agent = signing_key_from_byte(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());
        let role = Role::new(
            "worker",
            WorldScopes::GUEST,
            vec!["w1".to_owned()],
            MIN_LIFETIME_SECS,
        )
        .expect("valid role");
        let binding = RoleBinding::bind(&owner, "w1", &role, agent_id).expect("valid binding");
        let delegation =
            Delegation::issue(&owner, &binding, WorldScopes::JOIN, 5_000, MIN_LIFETIME_SECS)
                .expect("valid delegation");

        prop_assert_eq!(
            verify_join(&binding, None, "w1", 5_100),
            Err(DelegationRefusal::NoDelegation)
        );

        let mut redeg = delegation.clone();
        redeg.depth = bad_depth;
        prop_assert_ne!(redeg.depth, DELEGATION_DEPTH);
        prop_assert_eq!(
            verify_join(&binding, Some(&redeg), "w1", 5_100),
            Err(DelegationRefusal::Redelegated)
        );

        let mut bad_sig = delegation.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_join(&binding, Some(&bad_sig), "w1", 5_100),
            Err(DelegationRefusal::BadDelegationSignature)
        );

        prop_assert_eq!(
            verify_join(&binding, Some(&delegation), "other-world", 5_100),
            Err(DelegationRefusal::WorldMismatch)
        );
    }

    #[test]
    fn agent_majority_profile_store_and_visitor_lifecycle(
        visitor_key in prop::array::uniform32(any::<u8>()),
        now in 100u64..100_000,
        use_agent_majority in any::<bool>(),
    ) {
        let mut registry = RoleRegistry::new("w-maj");
        let visitor_role = starter_visitor_role();
        let role_name = visitor_role.name.clone();
        registry.upsert(visitor_role, "owner-1", now);

        let mut store = ProfileStore::new("w-maj", "owner-1");
        prop_assert_eq!(store.version(), 0);
        let profile = if use_agent_majority {
            WorldProfile::agent_majority()
        } else {
            WorldProfile::ordinary()
        };

        // Non-owner cannot change world profile.
        prop_assert_eq!(
            store.set(&registry, "intruder", profile.clone(), now),
            Err(VisitorError::NotOwner)
        );
        prop_assert_eq!(store.version(), 0);

        let v1 = store
            .set(&registry, "owner-1", profile, now + 1)
            .expect("owner update must succeed");
        prop_assert_eq!(v1, 1);
        prop_assert!(store.events().iter().all(|e| e.kind == EVENT_PROFILE_SET));

        let mut visitors = Visitors::new("w-maj", "owner-1");
        prop_assert_eq!(
            visitors.grant(&registry, "intruder", visitor_key, &role_name, now + 2),
            Err(VisitorError::NotOwner)
        );
        prop_assert!(
            visitors
                .grant(&registry, "owner-1", visitor_key, &role_name, now + 3)
                .is_ok()
        );
        prop_assert!(visitors.is_visitor(&visitor_key));

        // Override is never a visitor's act.
        let override_act = VisitorAct::Override {
            board: "main".to_owned(),
            item: 1,
        };
        prop_assert!(visitors.act(&registry, &visitor_key, &override_act, now + 4).is_err());

        prop_assert_eq!(
            visitors.revoke("intruder", &visitor_key, now + 5),
            Err(VisitorError::NotOwner)
        );
        prop_assert!(visitors.revoke("owner-1", &visitor_key, now + 6).is_ok());
        prop_assert!(!visitors.is_visitor(&visitor_key));
    }

    #[test]
    fn used_caps_sealing_roundtrip_and_pairing_invariants(
        used_mask in prop::collection::vec(any::<bool>(), 1..=8),
        decl_mask in prop::collection::vec(any::<bool>(), 1..=8),
        partial in any::<bool>(),
    ) {
        let names = catalog_names();
        let used: BTreeSet<String> = used_mask
            .iter()
            .enumerate()
            .filter_map(|(i, keep)| keep.then(|| names[i % names.len()].clone()))
            .collect();
        let declared: BTreeSet<String> = decl_mask
            .iter()
            .enumerate()
            .filter_map(|(i, keep)| keep.then(|| names[i % names.len()].clone()))
            .collect();
        let mut entries = BTreeSet::new();
        entries.insert("main".to_owned());

        // Public constructor must never mint certified = true (#25003).
        let sealed = UsedCaps::new(used.clone(), true, entries.clone(), partial, BTreeSet::new());
        prop_assert!(matches!(sealed, Err(UsedCapsError::InvalidRecord(_))));

        let record = UsedCaps::new(used.clone(), false, entries, partial, BTreeSet::new())
            .expect("uncertified valid record must construct");
        let serialized = record.to_record_string("world-alpha");
        let (subj, parsed) = UsedCaps::parse_record(&serialized).expect("roundtrip must parse");
        prop_assert_eq!(subj, "world-alpha");
        prop_assert_eq!(parsed, record.clone());

        let pairing = record.pair_with_declared(&declared);
        let expected_under: BTreeSet<String> = used.difference(&declared).cloned().collect();
        prop_assert_eq!(pairing.under_declared, expected_under);
        prop_assert!(!pairing.unknown_use);
        prop_assert!(pairing.over_declared.is_none());
        prop_assert_eq!(pairing.partial, partial);
    }

    #[test]
    fn cross_module_edge_authorization_and_used_caps_purity_partition(
        owner_seed in 1u8..100,
        agent_seed in 101u8..200,
        cap_mask in prop::collection::vec(any::<bool>(), 1..=8),
    ) {
        let reg = catalog();
        let names = catalog_names();
        let used: BTreeSet<String> = cap_mask
            .iter()
            .enumerate()
            .filter_map(|(i, keep)| keep.then(|| names[i % names.len()].clone()))
            .collect();
        let mut entries = BTreeSet::new();
        entries.insert("program".to_owned());
        let uc = UsedCaps::new(used.clone(), false, entries, false, BTreeSet::new())
            .expect("valid UsedCaps");

        let part = uc.partition_by_purity_with(&reg);
        // Pure and impure sets are disjoint and cover `used`.
        prop_assert!(part.used_pure.is_disjoint(&part.used_impure));
        let union: BTreeSet<String> = part.used_pure.union(&part.used_impure).cloned().collect();
        prop_assert_eq!(union, used);
        prop_assert!(!part.certified_pure);

        // Hosted-edge authorization requires matching binding + delegation.
        let owner = signing_key_from_byte(owner_seed);
        let agent = signing_key_from_byte(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());
        let role = Role::new("runner", WorldScopes::GUEST, vec!["w-edge".to_owned()], MIN_LIFETIME_SECS)
            .expect("valid role");
        let binding = RoleBinding::bind(&owner, "w-edge", &role, agent_id).expect("valid binding");
        let delegation =
            Delegation::issue(&owner, &binding, WorldScopes::JOIN, 10_000, MIN_LIFETIME_SECS)
                .expect("valid delegation");

        let edge = EdgeScopes::parse("world:w-edge role:runner").expect("valid edge scopes");
        prop_assert_eq!(
            authorize_edge(&edge, None, Some(&delegation), 10_100),
            Err(DelegationRefusal::NoRoleBinding)
        );
        let grant = authorize_edge(&edge, Some(&binding), Some(&delegation), 10_100)
            .expect("matching binding and delegation must authorize");
        prop_assert_eq!(grant.world, "w-edge");
        prop_assert_eq!(grant.role, "runner");
        prop_assert_eq!(grant.scopes, WorldScopes::JOIN);
    }
}
