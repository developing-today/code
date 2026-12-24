#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants for `agent_delegation` and
//! `task_delegation` (`work_surfaces` + `role_config`).
//!
//! Covers:
//! - End-to-end join grant -> `SurfaceActor::agent` -> `TaskDelegation` claim/transition.
//! - Mismatched agent/role refusal at both `verify_join`/`authorize_edge` and `TaskDelegation::claim`.
//! - `EdgeScopes::parse` round-trips and fail-closed `authorize_edge` without a role binding.
//! - Lifetime bounds and expiration boundary rejection (`now >= expires_at`).
//! - `TaskDelegation::owner_release` reason length/whitespace and non-owner refusal.

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join,
};
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::QuotaClass;
use id_caps::role_config::RoleRegistry;
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, DelegationError, MAX_REASON_BYTES, TaskDelegation,
    delegation_board,
};
use id_caps::work_surfaces::{BoardPermissions, ItemDraft, SurfaceActor, WorkSurfaces};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn setup_world_with_starter(
    world: &str,
    board_name: &str,
    now: u64,
) -> (
    WorkSurfaces,
    RoleRegistry,
    TaskDelegation,
    String,
    SurfaceActor,
) {
    let mut surfaces = WorkSurfaces::new(world);
    let mut registry = RoleRegistry::new(world);
    registry.install_starters("owner", now);
    let role_name = registry.records()[0].definition.name.clone();
    let owner = SurfaceActor::owner("owner");
    let mut board = delegation_board(board_name);
    board.roles.insert(
        role_name.clone(),
        BoardPermissions {
            read: true,
            create: true,
            claim: true,
            move_items: true,
            close: true,
        },
    );
    surfaces.define_board(&owner, board, now).unwrap();
    let td = TaskDelegation::new(world);
    (surfaces, registry, td, role_name, owner)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_verified_join_grant_drives_task_delegation_claim_and_transition(
        owner_seed in 1u8..=120,
        agent_seed in 121u8..=250,
        now in 1_000u64..1_000_000_000,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        target_state_idx in 1usize..DELEGATION_STATES.len(),
    ) {
        let world = "world-xmod-del";
        let board = "sprint";
        let (mut surfaces, mut registry, mut td, role_name, owner_actor) =
            setup_world_with_starter(world, board, now);

        let owner_key = key_from_seed(owner_seed);
        let agent_key = key_from_seed(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let role = Role::new(
            role_name.clone(),
            WorldScopes::ALL,
            vec![world.to_owned()],
            lifetime,
        )
        .unwrap();
        let binding = RoleBinding::bind(&owner_key, world, &role, agent_id).unwrap();
        let delegation =
            Delegation::issue(&owner_key, &binding, WorldScopes::GUEST, now, lifetime).unwrap();
        let grant = verify_join(&binding, Some(&delegation), world, now).unwrap();
        // TaskDelegation::transition checks the registry grant for the
        // acting role; register the agent's grant explicitly.
        let agent_id_for_grant = AgentId::from_verifying_key(&agent_key.verifying_key());
        let _ = registry.grant(&role_name, agent_id_for_grant, "owner", now);

        prop_assert_eq!(grant.agent, agent_id);
        prop_assert_eq!(grant.role.as_str(), role_name.as_str());
        prop_assert_eq!(grant.world.as_str(), world);

        let actor = SurfaceActor::agent(grant.agent, &grant.role);
        let assignee = Assignee::Agent {
            agent: grant.agent.to_hex(),
            role: grant.role.clone(),
        };
        let draft = ItemDraft {
            title: "Audit cross-module delegation".to_owned(),
            ..ItemDraft::default()
        };

        let item = td
            .create(&mut surfaces, &registry, &owner_actor, None, board, draft, assignee, now)
            .unwrap();
        // Current contract: an agent's claim/transition charges the
        // agent's own quota ledger; None is a LedgerMismatch.
        let mut agent_ledger = AgentQuotaLedger::open(
            agent_key.verifying_key().to_bytes(),
            world,
            &role_name,
            QuotaClass {
                budget: Quota {
                    frames: 100_000,
                    tool_calls: 100_000,
                    program_invocations: 100_000,
                },
                replenishment: None,
            },
            now,
        );
        td.claim(&mut surfaces, &registry, &actor, Some(&mut agent_ledger), board, item, 1, now + 1)
            .unwrap();

        let target_state = DELEGATION_STATES[target_state_idx];
        let next_ver = td
            .transition(
                &mut surfaces,
                &registry,
                &actor,
                Some(&mut agent_ledger),
                board,
                item,
                target_state,
                2,
                now + 2,
            )
            .unwrap();
        prop_assert!(next_ver > 2);
        prop_assert_eq!(
            td.assignment(board, item).and_then(|a| a.claimant.as_ref()),
            Some(&actor)
        );
        prop_assert!(td.events().iter().all(|e| e.outcome == "executed"));
    }

    #[test]
    fn prop_wrong_agent_refused_at_join_and_task_claim_with_zero_charge(
        owner_seed in 1u8..=80,
        agent_a_seed in 81u8..=160,
        agent_b_seed in 161u8..=250,
        now in 1_000u64..1_000_000_000,
    ) {
        let world = "world-xmod-mismatch";
        let board = "ops";
        let (mut surfaces, mut registry, mut td, role_name, owner_actor) =
            setup_world_with_starter(world, board, now);

        let owner_key = key_from_seed(owner_seed);
        let agent_a = AgentId::from_verifying_key(&key_from_seed(agent_a_seed).verifying_key());
        let agent_b = AgentId::from_verifying_key(&key_from_seed(agent_b_seed).verifying_key());

        let role = Role::new(
            role_name.clone(),
            WorldScopes::GUEST,
            vec![world.to_owned()],
            DEFAULT_LIFETIME_SECS,
        )
        .unwrap();
        let binding_a = RoleBinding::bind(&owner_key, world, &role, agent_a).unwrap();
        let binding_b = RoleBinding::bind(&owner_key, world, &role, agent_b).unwrap();
        let del_a = Delegation::issue(
            &owner_key,
            &binding_a,
            WorldScopes::GUEST,
            now,
            DEFAULT_LIFETIME_SECS,
        )
        .unwrap();

        // Presenting agent A's delegation against agent B's binding fails closed.
        prop_assert_eq!(
            verify_join(&binding_b, Some(&del_a), world, now),
            Err(DelegationRefusal::AgentMismatch)
        );

        // On TaskDelegation, agent B cannot claim a task assigned to agent A.
        let assignee_a = Assignee::Agent {
            agent: agent_a.to_hex(),
            role: role_name.clone(),
        };
        let draft = ItemDraft {
            title: "Agent A exclusive task".to_owned(),
            ..ItemDraft::default()
        };
        let item = td
            .create(&mut surfaces, &registry, &owner_actor, None, board, draft, assignee_a, now)
            .unwrap();
        let actor_b = SurfaceActor::agent(agent_b, &role_name);
        let err = td
            .claim(&mut surfaces, &registry, &actor_b, None, board, item, 1, now + 1)
            .unwrap_err();
        prop_assert_eq!(err, DelegationError::NotAssignee);
        let last = td.events().last().unwrap();
        prop_assert_eq!(last.charged, Quota::zero());
        prop_assert_eq!(last.outcome.as_str(), "refused:not_assignee");
    }

    #[test]
    fn prop_edge_scopes_round_trip_and_authority_rederivation(
        world_suffix in "[a-z0-9_-]{1,12}",
        role_suffix in "[a-z0-9_-]{1,12}",
        owner_seed in 1u8..=100,
        agent_seed in 101u8..=200,
        now in 1_000u64..1_000_000,
    ) {
        let world = format!("w-{world_suffix}");
        let role_name = format!("r-{role_suffix}");
        let formatted = format!("world:{world} role:{role_name}");
        let parsed = EdgeScopes::parse(&formatted).unwrap();
        prop_assert_eq!(parsed.world.as_str(), world.as_str());
        prop_assert_eq!(parsed.role.as_str(), role_name.as_str());

        // Transport token without a role binding must grant nothing.
        prop_assert_eq!(
            authorize_edge(&parsed, None, None, now),
            Err(DelegationRefusal::NoRoleBinding)
        );

        let owner_key = key_from_seed(owner_seed);
        let agent_id = AgentId::from_verifying_key(&key_from_seed(agent_seed).verifying_key());
        let role = Role::new(
            role_name,
            WorldScopes::GUEST,
            vec![world.clone()],
            DEFAULT_LIFETIME_SECS,
        )
        .unwrap();
        let binding = RoleBinding::bind(&owner_key, &world, &role, agent_id).unwrap();
        let delegation = Delegation::issue(
            &owner_key,
            &binding,
            WorldScopes::GUEST,
            now,
            DEFAULT_LIFETIME_SECS,
        )
        .unwrap();

        let edge_grant = authorize_edge(&parsed, Some(&binding), Some(&delegation), now).unwrap();
        let direct_grant = verify_join(&binding, Some(&delegation), &world, now).unwrap();
        prop_assert_eq!(edge_grant, direct_grant);
    }

    #[test]
    fn prop_lifetime_bounds_and_expiration_rejected(
        too_short in 0u64..MIN_LIFETIME_SECS,
        too_long in (MAX_LIFETIME_SECS + 1)..=(MAX_LIFETIME_SECS + 100_000),
        now in 10_000u64..10_000_000,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        skew in 0u64..10_000,
    ) {
        prop_assert_eq!(
            Role::new("r", WorldScopes::GUEST, vec!["w".to_owned()], too_short),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );
        prop_assert_eq!(
            Role::new("r", WorldScopes::GUEST, vec!["w".to_owned()], too_long),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );

        let owner_key = key_from_seed(5);
        let agent_id = AgentId::from_verifying_key(&key_from_seed(9).verifying_key());
        let role = Role::new("r", WorldScopes::GUEST, vec!["w".to_owned()], lifetime).unwrap();
        let binding = RoleBinding::bind(&owner_key, "w", &role, agent_id).unwrap();
        let delegation =
            Delegation::issue(&owner_key, &binding, WorldScopes::GUEST, now, lifetime).unwrap();

        let expired_at = delegation.expires_at.saturating_add(skew);
        prop_assert_eq!(
            verify_join(&binding, Some(&delegation), "w", expired_at),
            Err(DelegationRefusal::Expired)
        );
    }

    #[test]
    fn prop_owner_release_boundaries_and_non_owner_rejection(
        ws_len in 0usize..16,
        overflow_extra in 1usize..64,
        agent_seed in 1u8..=250,
    ) {
        let world = "world-release";
        let board = "sprint";
        let (mut surfaces, registry, mut td, role_name, owner) =
            setup_world_with_starter(world, board, 100);
        let agent_id = AgentId::from_verifying_key(&key_from_seed(agent_seed).verifying_key());
        let agent_actor = SurfaceActor::agent(agent_id, &role_name);

        let blank_reason = " ".repeat(ws_len);
        prop_assert_eq!(
            td.owner_release(&mut surfaces, &registry, &owner, board, 1, &blank_reason, 101),
            Err(DelegationError::BadReason)
        );
        let huge_reason = "a".repeat(MAX_REASON_BYTES + overflow_extra);
        prop_assert_eq!(
            td.owner_release(&mut surfaces, &registry, &owner, board, 1, &huge_reason, 102),
            Err(DelegationError::BadReason)
        );
        prop_assert_eq!(
            td.owner_release(&mut surfaces, &registry, &agent_actor, board, 1, "valid", 103),
            Err(DelegationError::NotOwner)
        );
    }
}
