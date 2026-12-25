//! Cross-module property tests for `agent_delegation`, `role_config`, and
//! `task_delegation` capability, role-registry, and non-transfer invariants.
//!
//! Producer Run 63 (`2026-12-24T21:04:02Z` / `2026-12-24T15:04:02-06:00`),
//! Rank #1 slice (`agent_delegation × task_delegation × role_config`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, EdgeScopes,
    MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join,
};
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, RoleConfigError, RoleRegistry};
use id_caps::task_delegation::{
    Assignee, DelegationError, MAX_REASON_BYTES, TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const WORLD: &str = "atlas-r63";
const BOARD: &str = "deleg-board";
const T0: u64 = 1_800_000_000;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn starter_registry(world: &str) -> RoleRegistry {
    let mut reg = RoleRegistry::new(world);
    reg.install_starters("owner", T0);
    reg
}

fn open_ledger(byte: u8, role: &str, tool_calls: u64) -> AgentQuotaLedger {
    AgentQuotaLedger::open(
        [byte; 32],
        WORLD,
        role,
        QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls,
                program_invocations: 0,
            },
            replenishment: None,
        },
        T0,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Starter role ceilings from `role_config` compose with `agent_delegation`
    /// `RoleBinding::bind`, `Delegation::issue`, `verify_join`, `authorize_edge`,
    /// expiry boundaries, and owner-only renewal.
    #[test]
    fn role_config_starter_ceilings_compose_with_agent_delegation_and_edge_auth(
        owner_seed in 1u8..=100,
        agent_seed in 101u8..=200,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        elapsed in 0u64..MIN_LIFETIME_SECS,
        extra_past_expiry in 0u64..=3_600,
    ) {
        let reg = starter_registry(WORLD);
        let participant_def = reg.record("participant").unwrap().definition.clone();
        prop_assert!(participant_def.validate().is_ok());
        prop_assert!(participant_def.lifetime_within_bounds(lifetime));

        let owner_key = key_from_seed(owner_seed);
        let agent_key = key_from_seed(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let role = Role::new(
            participant_def.name.clone(),
            participant_def.ceiling,
            vec![WORLD.to_owned()],
            lifetime,
        )
        .unwrap();
        let binding = RoleBinding::bind(&owner_key, WORLD, &role, agent_id).unwrap();
        prop_assert!(binding.verify_signature().is_ok());

        let delegated_scopes = WorldScopes::JOIN.union(WorldScopes::CHAT);
        let delegation =
            Delegation::issue(&owner_key, &binding, delegated_scopes, T0, lifetime).unwrap();

        // Valid before expiry on both verify_join and authorize_edge.
        let now_valid = T0.saturating_add(elapsed);
        let join_grant = verify_join(&binding, Some(&delegation), WORLD, now_valid).unwrap();
        prop_assert_eq!(join_grant.scopes, delegated_scopes);
        prop_assert_eq!(join_grant.expires_at, T0.saturating_add(lifetime));

        let edge_str = format!("world:{WORLD}:role:participant");
        let edge = EdgeScopes::parse(&edge_str).unwrap();
        let edge_grant =
            authorize_edge(&edge, Some(&binding), Some(&delegation), now_valid).unwrap();
        prop_assert_eq!(edge_grant.proof_ref, delegation.proof_ref());

        // Expired at or after expires_at fails closed.
        let now_expired = T0.saturating_add(lifetime).saturating_add(extra_past_expiry);
        prop_assert_eq!(
            verify_join(&binding, Some(&delegation), WORLD, now_expired),
            Err(DelegationRefusal::Expired)
        );

        // Agent cannot self-renew; only owner key may renew.
        prop_assert_eq!(
            delegation.renew(&binding, &agent_key, now_valid, lifetime),
            Err(DelegationRefusal::NotOwner)
        );
        let renewed = delegation
            .renew(&binding, &owner_key, now_valid, DEFAULT_LIFETIME_SECS)
            .unwrap();
        prop_assert_eq!(renewed.scopes, delegation.scopes);
        prop_assert_eq!(renewed.depth, DELEGATION_DEPTH);
    }

    /// Mutating delegation depth, world, or role is always refused by `verify_join`,
    /// and mismatched `EdgeScopes` are refused with `BadEdgeScopes`.
    #[test]
    fn delegation_depth_and_confinement_tamper_fails_closed(
        owner_seed in 1u8..=80,
        agent_seed in 81u8..=160,
        bad_depth in 0u8..=u8::MAX,
    ) {
        prop_assume!(bad_depth != DELEGATION_DEPTH);

        let owner_key = key_from_seed(owner_seed);
        let agent_key = key_from_seed(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let role = Role::new(
            "participant",
            WorldScopes::GUEST,
            vec![WORLD.to_owned()],
            DEFAULT_LIFETIME_SECS,
        )
        .unwrap();
        let binding = RoleBinding::bind(&owner_key, WORLD, &role, agent_id).unwrap();
        let token = Delegation::issue(
            &owner_key,
            &binding,
            WorldScopes::JOIN,
            T0,
            DEFAULT_LIFETIME_SECS,
        )
        .unwrap();

        let mut bad_depth_tok = token.clone();
        bad_depth_tok.depth = bad_depth;
        prop_assert_eq!(
            verify_join(&binding, Some(&bad_depth_tok), WORLD, T0),
            Err(DelegationRefusal::Redelegated)
        );

        let mut bad_world_tok = token.clone();
        bad_world_tok.world = "other-world".to_owned();
        prop_assert_eq!(
            verify_join(&binding, Some(&bad_world_tok), WORLD, T0),
            Err(DelegationRefusal::WorldMismatch)
        );

        let mut bad_role_tok = token.clone();
        bad_role_tok.role = "observer".to_owned();
        prop_assert_eq!(
            verify_join(&binding, Some(&bad_role_tok), WORLD, T0),
            Err(DelegationRefusal::RoleMismatch)
        );

        let wrong_edge = EdgeScopes::parse(&format!("world:{WORLD}:role:observer")).unwrap();
        prop_assert_eq!(
            authorize_edge(&wrong_edge, Some(&binding), Some(&token), T0),
            Err(DelegationRefusal::BadEdgeScopes)
        );
    }

    /// `RoleRegistry` grant/revoke audit invariants and `TaskDelegation`
    /// non-transfer invariant: assigning and claiming tasks never alters grants.
    #[test]
    fn role_registry_grants_and_task_delegation_preserve_non_transfer(
        agent_byte in 1u8..=200,
        task_count in 1u8..=6,
    ) {
        let mut reg = starter_registry(WORLD);
        let agent_id = AgentId([agent_byte; 32]);

        prop_assert!(reg.grant("participant", agent_id, "owner", T0).decision.is_ok());
        prop_assert_eq!(
            reg.grant("participant", agent_id, "owner", T0 + 1).decision,
            Err(RoleConfigError::AlreadyGranted)
        );
        prop_assert_eq!(
            reg.grant("no-such-role", agent_id, "owner", T0 + 2).decision,
            Err(RoleConfigError::UnknownRole)
        );

        let grants_before: Vec<_> = reg.list_grants().into_iter().cloned().collect();

        let owner_actor = SurfaceActor::owner("owner");
        let agent_actor = SurfaceActor::agent(agent_id, "participant");
        let mut surfaces = WorkSurfaces::new(WORLD);
        surfaces
            .define_board(&owner_actor, delegation_board(BOARD), T0)
            .unwrap();

        let mut tasks = TaskDelegation::new(WORLD);
        let mut ledger = open_ledger(agent_byte, "participant", u64::from(task_count) * 4 + 4);

        for idx in 0..task_count {
            let draft = ItemDraft {
                title: format!("audit-task-{idx}"),
                ..ItemDraft::default()
            };
            let item_id = tasks
                .create(
                    &mut surfaces,
                    &reg,
                    &agent_actor,
                    Some(&mut ledger),
                    BOARD,
                    draft,
                    Assignee::role("participant"),
                    T0 + u64::from(idx),
                )
                .unwrap();
            prop_assert!(tasks.assignment(BOARD, item_id).is_some());
        }

        // World-state task creation/assignment never mutates role grants.
        let grants_after: Vec<_> = reg.list_grants().into_iter().cloned().collect();
        prop_assert_eq!(grants_before, grants_after);

        // Revoking removes the grant; double revoke fails closed with UnknownGrant.
        prop_assert!(reg.revoke("participant", agent_id, "owner", T0 + 100).decision.is_ok());
        prop_assert_eq!(
            reg.revoke("participant", agent_id, "owner", T0 + 101).decision,
            Err(RoleConfigError::UnknownGrant)
        );
    }

    /// `TaskDelegation::owner_release` refuses non-owner callers with `NotOwner`
    /// and refuses empty or oversized reasons with `BadReason`.
    #[test]
    fn task_delegation_owner_release_enforces_owner_and_reason_bounds(
        agent_byte in 1u8..=200,
        oversize_extra in 1usize..=64,
    ) {
        let mut reg = starter_registry(WORLD);
        let agent_id = AgentId([agent_byte; 32]);
        prop_assert!(reg.grant("participant", agent_id, "owner", T0).decision.is_ok());

        let owner_actor = SurfaceActor::owner("owner");
        let agent_actor = SurfaceActor::agent(agent_id, "participant");
        let mut surfaces = WorkSurfaces::new(WORLD);
        surfaces
            .define_board(&owner_actor, delegation_board(BOARD), T0)
            .unwrap();

        let mut tasks = TaskDelegation::new(WORLD);
        let mut ledger = open_ledger(agent_byte, "participant", 16);
        let item_id = tasks
            .create(
                &mut surfaces,
                &reg,
                &agent_actor,
                Some(&mut ledger),
                BOARD,
                ItemDraft {
                    title: "release-guard".to_owned(),
                    ..ItemDraft::default()
                },
                Assignee::role("participant"),
                T0,
            )
            .unwrap();

        prop_assert_eq!(
            tasks.owner_release(&mut surfaces, &reg, &agent_actor, BOARD, item_id, "valid", T0 + 1),
            Err(DelegationError::NotOwner)
        );
        prop_assert_eq!(
            tasks.owner_release(&mut surfaces, &reg, &owner_actor, BOARD, item_id, "   ", T0 + 2),
            Err(DelegationError::BadReason)
        );
        let too_long = "x".repeat(MAX_REASON_BYTES + oversize_extra);
        prop_assert_eq!(
            tasks.owner_release(&mut surfaces, &reg, &owner_actor, BOARD, item_id, &too_long, T0 + 3),
            Err(DelegationError::BadReason)
        );
    }
}
