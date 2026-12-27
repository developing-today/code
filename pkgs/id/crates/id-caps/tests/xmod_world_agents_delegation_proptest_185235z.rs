#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `id_caps::world_agents` and
//! `id_caps::agent_delegation` (Refs #4403, Refs #25105).
//!
//! Verifies role lifetime bounds, owner-signed role bindings, delegation
//! attenuation and renewal, join verification refusals, edge scope parsing,
//! and `WorldAgents` concurrency cap configuration.

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join,
};
use id_caps::world_agents::{ConcurrencyCaps, WorldAgents};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,12}"
}

fn arb_world_scope() -> impl Strategy<Value = WorldScopes> {
    prop_oneof![
        Just(WorldScopes::EMPTY),
        Just(WorldScopes::JOIN),
        Just(WorldScopes::CHAT),
        Just(WorldScopes::INPUT),
        Just(WorldScopes::GUEST),
        Just(WorldScopes::HISTORY),
        Just(WorldScopes::ALL),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `Role::new` enforces `[MIN_LIFETIME_SECS, MAX_LIFETIME_SECS]`, and
    /// `RoleBinding::bind` succeeds iff the role applies to the target world.
    #[test]
    fn role_lifetime_bounds_and_binding_world_enforcement(
        owner_seed in arb_seed(),
        agent_seed in arb_seed(),
        world_a in arb_ident(),
        world_b in arb_ident(),
        role_name in arb_ident(),
        lifetime_secs in 0u64..=(MAX_LIFETIME_SECS + 1_000),
        ceiling in arb_world_scope(),
    ) {
        prop_assume!(world_a != world_b);
        let role_res = Role::new(
            role_name.clone(),
            ceiling,
            vec![world_a.clone()],
            lifetime_secs,
        );
        let in_bounds = (MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&lifetime_secs);
        if !in_bounds {
            prop_assert_eq!(role_res, Err(DelegationRefusal::LifetimeOutOfBounds));
            return Ok(());
        }

        let Ok(role) = role_res else {
            prop_assert!(false, "in-bounds lifetime must construct Role");
            return Ok(());
        };
        prop_assert!(role.applies_to(&world_a));
        prop_assert!(!role.applies_to(&world_b));

        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        prop_assert_eq!(
            RoleBinding::bind(&owner_key, &world_b, &role, agent_id),
            Err(DelegationRefusal::RoleNotInWorld)
        );

        let bound = RoleBinding::bind(&owner_key, &world_a, &role, agent_id);
        prop_assert!(bound.is_ok());
        if let Ok(binding) = bound {
            prop_assert_eq!(binding.canonical_bytes(), binding.canonical_bytes());
            prop_assert_eq!(binding.verify_signature(), Ok(()));
        }
    }

    /// `Delegation::issue` enforces owner authority, ceiling containment, and
    /// lifetime bounds; `verify_join` enforces presence, expiry, depth, and
    /// signature integrity.
    #[test]
    fn delegation_issue_and_verify_join_invariants(
        owner_seed in arb_seed(),
        other_seed in arb_seed(),
        agent_seed in arb_seed(),
        world in arb_ident(),
        role_name in arb_ident(),
        ceiling in arb_world_scope(),
        requested in arb_world_scope(),
        now in 1_000u64..=1_000_000_000u64,
        lifetime_secs in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        probe_delta in 0u64..=20_000u64,
    ) {
        prop_assume!(owner_seed != other_seed);
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let Ok(role) = Role::new(role_name, ceiling, vec![world.clone()], lifetime_secs) else {
            prop_assert!(false, "valid role must construct");
            return Ok(());
        };
        let Ok(binding) = RoleBinding::bind(&owner_key, &world, &role, agent_id) else {
            prop_assert!(false, "valid binding must construct");
            return Ok(());
        };

        // Missing delegation always refuses with NoDelegation.
        prop_assert_eq!(
            verify_join(&binding, None, &world, now),
            Err(DelegationRefusal::NoDelegation)
        );

        // Non-owner issuance always refuses with NotOwner.
        prop_assert_eq!(
            Delegation::issue(&other_key, &binding, requested, now, lifetime_secs),
            Err(DelegationRefusal::NotOwner)
        );

        let issued = Delegation::issue(&owner_key, &binding, requested, now, lifetime_secs);
        if !ceiling.implied().contains(requested) {
            prop_assert_eq!(issued, Err(DelegationRefusal::WidenedBeyondCeiling));
            return Ok(());
        }

        let Ok(delegation) = issued else {
            prop_assert!(false, "attenuated delegation must succeed");
            return Ok(());
        };
        prop_assert_eq!(delegation.depth, DELEGATION_DEPTH);
        prop_assert_eq!(delegation.expires_at, now.saturating_add(lifetime_secs));

        let probe_now = now.saturating_add(probe_delta);
        let join_res = verify_join(&binding, Some(&delegation), &world, probe_now);
        if probe_now >= delegation.expires_at {
            prop_assert_eq!(join_res, Err(DelegationRefusal::Expired));
        } else {
            prop_assert!(join_res.is_ok());
            if let Ok(grant) = join_res {
                prop_assert_eq!(grant.agent, agent_id);
                prop_assert_eq!(grant.world.as_str(), world.as_str());
                prop_assert_eq!(grant.scopes, requested);
                prop_assert_eq!(grant.proof_ref, delegation.proof_ref());
            }
        }

        // Re-delegation (depth != DELEGATION_DEPTH) is always refused.
        let mut redelegated = delegation.clone();
        redelegated.depth = DELEGATION_DEPTH.saturating_add(1);
        prop_assert_eq!(
            verify_join(&binding, Some(&redelegated), &world, now),
            Err(DelegationRefusal::Redelegated)
        );

        // Renewal is strictly owner-only.
        prop_assert_eq!(
            delegation.renew(&binding, &other_key, now + 10, lifetime_secs),
            Err(DelegationRefusal::NotOwner)
        );
        prop_assert!(delegation.renew(&binding, &owner_key, now + 10, lifetime_secs).is_ok());
    }

    /// `EdgeScopes::parse` round-trips valid `world:<id> role:<name>` strings,
    /// and `authorize_edge` refuses missing or mismatched bindings.
    #[test]
    fn edge_scopes_parse_and_authorize_edge(
        owner_seed in arb_seed(),
        agent_seed in arb_seed(),
        world in arb_ident(),
        other_world in arb_ident(),
        role_name in arb_ident(),
    ) {
        prop_assume!(world != other_world);
        let scope_str = format!("world:{world} role:{role_name}");
        let parsed = EdgeScopes::parse(&scope_str);
        prop_assert_eq!(
            &parsed,
            &Ok(EdgeScopes {
                world: world.clone(),
                role: role_name.clone(),
            })
        );
        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world}")),
            Err(DelegationRefusal::BadEdgeScopes)
        );
        prop_assert_eq!(
            EdgeScopes::parse("extra:token world:a role:b"),
            Err(DelegationRefusal::BadEdgeScopes)
        );

        let Ok(edge) = parsed else {
            prop_assert!(false, "valid edge scope must parse");
            return Ok(());
        };
        prop_assert_eq!(
            authorize_edge(&edge, None, None, 10_000),
            Err(DelegationRefusal::NoRoleBinding)
        );

        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());
        let Ok(role) = Role::new(
            role_name.clone(),
            WorldScopes::GUEST,
            vec![world.clone(), other_world.clone()],
            MIN_LIFETIME_SECS,
        ) else {
            prop_assert!(false, "valid role must construct");
            return Ok(());
        };
        let Ok(wrong_binding) = RoleBinding::bind(&owner_key, &other_world, &role, agent_id) else {
            prop_assert!(false, "valid wrong_binding must construct");
            return Ok(());
        };
        prop_assert_eq!(
            authorize_edge(&edge, Some(&wrong_binding), None, 10_000),
            Err(DelegationRefusal::BadEdgeScopes)
        );

        let Ok(binding) = RoleBinding::bind(&owner_key, &world, &role, agent_id) else {
            prop_assert!(false, "valid binding must construct");
            return Ok(());
        };
        let Ok(delegation) =
            Delegation::issue(&owner_key, &binding, WorldScopes::JOIN, 10_000, MIN_LIFETIME_SECS)
        else {
            prop_assert!(false, "valid delegation must issue");
            return Ok(());
        };
        prop_assert!(authorize_edge(&edge, Some(&binding), Some(&delegation), 10_000).is_ok());
    }

    /// `ConcurrencyCaps` and `WorldAgents` preserve configured per-role caps
    /// and empty initial presence state across arbitrary world and role names.
    #[test]
    fn world_agents_concurrency_caps_and_initial_state(
        world in arb_ident(),
        role_a in arb_ident(),
        role_b in arb_ident(),
        cap_a in 0u32..=64u32,
        cap_b in 0u32..=64u32,
    ) {
        prop_assume!(role_a != role_b);
        let caps = ConcurrencyCaps::none()
            .with(role_a.clone(), cap_a)
            .with(role_b.clone(), cap_b);
        prop_assert_eq!(caps.cap(&role_a), Some(cap_a));
        prop_assert_eq!(caps.cap(&role_b), Some(cap_b));
        prop_assert_eq!(caps.cap("unconfigured-role"), None);

        let mut agents = WorldAgents::new(world.clone(), caps);
        prop_assert_eq!(agents.world(), world.as_str());
        prop_assert_eq!(agents.holding(&role_a), 0);
        prop_assert!(agents.presence().is_empty());
        prop_assert!(agents.events().is_empty());

        let updated = ConcurrencyCaps::none().with(role_a.clone(), cap_a.saturating_add(1));
        agents.set_caps(updated);
        prop_assert_eq!(agents.caps().cap(&role_a), Some(cap_a.saturating_add(1)));
        prop_assert_eq!(agents.caps().cap(&role_b), None);
    }
}
