//! Cross-module property-based tests for `agent_delegation` and `task_delegation`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-27T01:35:09Z
//! - Timestamp (America/Chicago): 2026-12-26T19:35:09-06:00
//! - Randomization seed: `Gemini|2026-12-27T01:35:09Z|2026-12-26T19:35:09-06:00`
//! - Refs: #4403, #25105
//!
//! # ABI Boundary Note
//!
//! Host-side Rust property tests exercising `agent_delegation` and
//! `task_delegation` strictly above the Roc host ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-world/platform.roc`.
//! No C/Wasm FFI symbols or Roc platform bindings are declared or crossed here.

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join,
};
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, MAX_REASON_BYTES, TaskDelegation, delegation_board,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn role_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

proptest! {
    #[test]
    fn prop_role_lifetime_bounds_and_world_membership(
        world in world_id_strategy(),
        other_world in world_id_strategy(),
        role_name in role_name_strategy(),
        lifetime_secs in 0u64..=(MAX_LIFETIME_SECS + 5_000),
        owner_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
    ) {
        let in_bounds = (MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&lifetime_secs);
        let role_res = Role::new(
            role_name.clone(),
            WorldScopes::GUEST,
            vec![world.clone()],
            lifetime_secs,
        );
        prop_assert_eq!(role_res.is_ok(), in_bounds);
        let Ok(role) = role_res else {
            prop_assert_eq!(role_res, Err(DelegationRefusal::LifetimeOutOfBounds));
            return Ok(());
        };

        prop_assert!(role.applies_to(&world));
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let bound = RoleBinding::bind(&owner_key, &world, &role, agent_id);
        prop_assert!(bound.is_ok());
        if let Ok(binding) = bound {
            prop_assert!(binding.verify_signature().is_ok());
            prop_assert_eq!(binding.world, world.clone());
            prop_assert_eq!(binding.role, role_name);
        }

        if other_world != world {
            prop_assert_eq!(
                RoleBinding::bind(&owner_key, &other_world, &role, agent_id),
                Err(DelegationRefusal::RoleNotInWorld)
            );
        }
    }

    #[test]
    fn prop_delegation_issue_verify_join_and_expiry_invariants(
        world in world_id_strategy(),
        role_name in role_name_strategy(),
        owner_seed in any::<[u8; 32]>(),
        impostor_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        now in 0u64..=10_000_000_000,
        lifetime_secs in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        ceiling_bits in 0u8..=0b0111_1111,
        req_bits in 0u8..=0b0111_1111,
    ) {
        let ceiling = WorldScopes::from_bits(ceiling_bits).unwrap_or(WorldScopes::EMPTY);
        let requested = WorldScopes::from_bits(req_bits).unwrap_or(WorldScopes::EMPTY);
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let impostor_key = SigningKey::from_bytes(&impostor_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let Ok(role) = Role::new(role_name.clone(), ceiling, vec![world.clone()], lifetime_secs) else {
            prop_assert!(false, "in-bounds lifetime must construct Role");
            return Ok(());
        };
        let Ok(binding) = RoleBinding::bind(&owner_key, &world, &role, agent_id) else {
            prop_assert!(false, "binding in role world must succeed");
            return Ok(());
        };

        // Impostor key cannot issue a delegation for owner's binding.
        if impostor_key.verifying_key().to_bytes() != owner_key.verifying_key().to_bytes() {
            prop_assert_eq!(
                Delegation::issue(&impostor_key, &binding, requested, now, lifetime_secs),
                Err(DelegationRefusal::NotOwner)
            );
        }

        let issued = Delegation::issue(&owner_key, &binding, requested, now, lifetime_secs);
        let within_ceiling = ceiling.implied().contains(requested);
        prop_assert_eq!(issued.is_ok(), within_ceiling);

        let Ok(delegation) = issued else {
            prop_assert_eq!(issued, Err(DelegationRefusal::WidenedBeyondCeiling));
            return Ok(());
        };

        prop_assert_eq!(delegation.depth, DELEGATION_DEPTH);
        prop_assert_eq!(delegation.expires_at, now.saturating_add(lifetime_secs));

        // Join succeeds strictly before expires_at and fails at expires_at.
        let grant = verify_join(&binding, Some(&delegation), &world, now);
        prop_assert!(grant.is_ok());
        if let Ok(g) = grant {
            prop_assert_eq!(g.agent, agent_id);
            prop_assert_eq!(g.scopes, requested);
            prop_assert_eq!(g.proof_ref, delegation.proof_ref());
        }
        prop_assert_eq!(
            verify_join(&binding, Some(&delegation), &world, delegation.expires_at),
            Err(DelegationRefusal::Expired)
        );
        prop_assert_eq!(
            verify_join(&binding, None, &world, now),
            Err(DelegationRefusal::NoDelegation)
        );

        // Edge scope round-trip & authorize_edge consistency.
        let edge_str = format!("world:{world} role:{role_name}");
        let Ok(edge) = EdgeScopes::parse(&edge_str) else {
            prop_assert!(false, "valid edge scope string must parse");
            return Ok(());
        };
        prop_assert!(authorize_edge(&edge, Some(&binding), Some(&delegation), now).is_ok());
        prop_assert_eq!(
            authorize_edge(&edge, None, Some(&delegation), now),
            Err(DelegationRefusal::NoRoleBinding)
        );
    }

    #[test]
    fn prop_task_delegation_board_and_assignee_role_consistency(
        world in world_id_strategy(),
        board_name in world_id_strategy(),
        role_name in role_name_strategy(),
        agent_seed in any::<[u8; 32]>(),
    ) {
        let board = delegation_board(&board_name);
        prop_assert_eq!(board.name.clone(), board_name);
        let expected_states: Vec<String> = DELEGATION_STATES.iter().map(|s| (*s).to_owned()).collect();
        prop_assert_eq!(board.states, expected_states);
        prop_assert_eq!(board.closing_states, vec!["done".to_owned()]);
        prop_assert!(board.roles.contains_key("reviewer"));

        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_hex = AgentId::from_verifying_key(&agent_key.verifying_key()).to_hex();
        prop_assert_eq!(agent_hex.len(), 64);

        let role_assignee = Assignee::role(&role_name);
        let agent_assignee = Assignee::Agent {
            agent: agent_hex,
            role: role_name.clone(),
        };
        prop_assert_eq!(role_assignee.acting_role(), role_name.as_str());
        prop_assert_eq!(agent_assignee.acting_role(), role_name.as_str());

        let td = TaskDelegation::new(world);
        prop_assert!(td.events().is_empty());
        prop_assert!(td.assignment(&board.name, 1).is_none());
        prop_assert!(MAX_REASON_BYTES >= 256);
    }
}
