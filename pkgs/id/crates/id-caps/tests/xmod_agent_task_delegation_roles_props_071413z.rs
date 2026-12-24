#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, Delegation, DelegationRefusal, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role,
    RoleBinding, verify_join,
};
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, RoleRegistry, starter_roles};
use id_caps::task_delegation::{Assignee, DelegationError, TaskDelegation, delegation_board};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const WORLD: &str = "studio";
const OWNER: &str = "owner";
const T0: u64 = 1_800_000_000;

fn arb_recognized_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid recognized scope bits", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn starter_roles_bridge_to_agent_delegation_and_verify_join(
        role_idx in 0usize..=10,
        owner_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        requested_scopes in arb_recognized_scopes(),
        lifetime_secs in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        now in 1_000u64..=2_000_000_000,
    ) {
        let starters = starter_roles();
        prop_assert!(!starters.is_empty());
        let def = &starters[role_idx % starters.len()];
        prop_assert!(def.validate().is_ok());

        let owner_key = SigningKey::from_bytes(&owner_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let role_res = Role::new(
            def.name.clone(),
            def.ceiling,
            vec![WORLD.to_owned()],
            lifetime_secs,
        );
        prop_assert!(role_res.is_ok());
        if let Ok(role) = role_res {
            prop_assert!(role.applies_to(WORLD));
            prop_assert!(!role.applies_to("other-world"));

            let binding_res = RoleBinding::bind(&owner_key, WORLD, &role, agent_id);
            prop_assert!(binding_res.is_ok());
            if let Ok(binding) = binding_res {
                prop_assert_eq!(binding.verify_signature(), Ok(()));

                let del_res = Delegation::issue(
                    &owner_key,
                    &binding,
                    requested_scopes,
                    now,
                    lifetime_secs,
                );
                if def.ceiling.implied().contains(requested_scopes) {
                    prop_assert!(del_res.is_ok());
                    if let Ok(del) = del_res {
                        let join = verify_join(&binding, Some(&del), WORLD, now);
                        prop_assert!(join.is_ok());
                        if let Ok(grant) = join {
                            prop_assert_eq!(grant.scopes, requested_scopes);
                            prop_assert_eq!(grant.agent, agent_id);
                        }

                        // Expired at or after expires_at.
                        let expired = verify_join(&binding, Some(&del), WORLD, del.expires_at);
                        prop_assert_eq!(expired, Err(DelegationRefusal::Expired));

                        // Wrong world is refused.
                        let wrong_world = verify_join(&binding, Some(&del), "other-world", now);
                        prop_assert_eq!(wrong_world, Err(DelegationRefusal::WorldMismatch));

                        // Non-owner cannot renew.
                        if other_key.verifying_key() != owner_key.verifying_key() {
                            prop_assert_eq!(
                                del.renew(&binding, &other_key, now + 1, lifetime_secs),
                                Err(DelegationRefusal::NotOwner)
                            );
                        }
                    }
                } else {
                    prop_assert_eq!(del_res, Err(DelegationRefusal::WidenedBeyondCeiling));
                }
            }
        }
    }

    #[test]
    fn role_registry_grants_drive_task_delegation_lifecycle(
        agent_a_byte in 1u8..=100,
        agent_b_byte in 101u8..=200,
        title in "[a-zA-Z0-9 ]{1,30}".prop_filter("non-blank title", |s| !s.trim().is_empty()),
        reason in "[a-zA-Z0-9 ]{1,30}".prop_filter("non-blank reason", |s| !s.trim().is_empty()),
    ) {
        let mut registry = RoleRegistry::new(WORLD);
        registry.install_starters(OWNER, T0);
        let id_a = AgentId([agent_a_byte; 32]);
        let id_b = AgentId([agent_b_byte; 32]);
        prop_assert!(registry.grant("participant", id_a, OWNER, T0).decision.is_ok());
        prop_assert!(registry.grant("participant", id_b, OWNER, T0).decision.is_ok());

        let mut surfaces = WorkSurfaces::new(WORLD);
        let owner = SurfaceActor::owner(OWNER);
        prop_assert!(surfaces.define_board(&owner, delegation_board("tasks"), T0).is_ok());

        let actor_a = SurfaceActor::agent(id_a, "participant");
        let actor_b = SurfaceActor::agent(id_b, "participant");
        let mut ledger_a = AgentQuotaLedger::open(
            [agent_a_byte; 32],
            WORLD,
            "participant",
            QuotaClass {
                budget: Quota {
                    frames: 100,
                    tool_calls: 100,
                    program_invocations: 100,
                },
                replenishment: None,
            },
            T0,
        );
        let mut ledger_b = AgentQuotaLedger::open(
            [agent_b_byte; 32],
            WORLD,
            "participant",
            QuotaClass {
                budget: Quota {
                    frames: 100,
                    tool_calls: 100,
                    program_invocations: 100,
                },
                replenishment: None,
            },
            T0,
        );
        let mut tasks = TaskDelegation::new(WORLD);

        // Owner creates a task assigned to the participant role.
        let created = tasks.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "tasks",
            ItemDraft {
                title,
                ..ItemDraft::default()
            },
            Assignee::role("participant"),
            T0 + 1,
        );
        prop_assert!(created.is_ok());
        let item_id = created.unwrap_or(1);
        prop_assert!(
            tasks
                .assignment("tasks", item_id)
                .is_some_and(|a| a.claimant.is_none())
        );

        // Agent A claims the task.
        prop_assert_eq!(
            tasks.claim(
                &mut surfaces,
                &registry,
                &actor_a,
                Some(&mut ledger_a),
                "tasks",
                item_id,
                1,
                T0 + 2,
            ),
            Ok(())
        );
        prop_assert!(
            tasks
                .assignment("tasks", item_id)
                .is_some_and(|a| a.claimant.as_ref() == Some(&actor_a))
        );

        // Agent B cannot transition a task claimed by Agent A.
        let b_move = tasks.transition(
            &mut surfaces,
            &registry,
            &actor_b,
            Some(&mut ledger_b),
            "tasks",
            item_id,
            "in-progress",
            2,
            T0 + 3,
        );
        prop_assert!(b_move.is_err());

        // Agent A can transition its claimed task.
        let a_move = tasks.transition(
            &mut surfaces,
            &registry,
            &actor_a,
            Some(&mut ledger_a),
            "tasks",
            item_id,
            "in-progress",
            2,
            T0 + 4,
        );
        prop_assert!(a_move.is_ok());

        // Non-owner cannot invoke owner_release; blank reason is refused.
        prop_assert_eq!(
            tasks.owner_release(&mut surfaces, &registry, &actor_b, "tasks", item_id, &reason, T0 + 5),
            Err(DelegationError::NotOwner)
        );
        prop_assert_eq!(
            tasks.owner_release(&mut surfaces, &registry, &owner, "tasks", item_id, "   ", T0 + 5),
            Err(DelegationError::BadReason)
        );

        // Owner release with valid reason clears claimant while keeping assignment.
        prop_assert_eq!(
            tasks.owner_release(&mut surfaces, &registry, &owner, "tasks", item_id, &reason, T0 + 6),
            Ok(())
        );
        prop_assert!(
            tasks
                .assignment("tasks", item_id)
                .is_some_and(|a| a.claimant.is_none())
        );
    }

    #[test]
    fn role_revocation_blocks_subsequent_task_claim(
        agent_byte in 1u8..=250,
    ) {
        let mut registry = RoleRegistry::new(WORLD);
        registry.install_starters(OWNER, T0);
        let agent_id = AgentId([agent_byte; 32]);
        prop_assert!(registry.grant("participant", agent_id, OWNER, T0).decision.is_ok());

        let mut surfaces = WorkSurfaces::new(WORLD);
        let owner = SurfaceActor::owner(OWNER);
        prop_assert!(surfaces.define_board(&owner, delegation_board("tasks"), T0).is_ok());

        let mut tasks = TaskDelegation::new(WORLD);
        let item_id = tasks
            .create(
                &mut surfaces,
                &registry,
                &owner,
                None,
                "tasks",
                ItemDraft {
                    title: "revoked-check".to_owned(),
                    ..ItemDraft::default()
                },
                Assignee::role("participant"),
                T0 + 1,
            )
            .unwrap_or(1);

        // Revoke the agent's role grant before it claims.
        prop_assert!(registry.revoke("participant", agent_id, OWNER, T0 + 2).decision.is_ok());
        prop_assert!(registry.revoke("participant", agent_id, OWNER, T0 + 2).decision.is_err());

        let actor = SurfaceActor::agent(agent_id, "participant");
        let claim_res = tasks.claim(
            &mut surfaces,
            &registry,
            &actor,
            None,
            "tasks",
            item_id,
            1,
            T0 + 3,
        );
        prop_assert!(claim_res.is_err());
        prop_assert!(
            tasks
                .assignment("tasks", item_id)
                .is_some_and(|a| a.claimant.is_none())
        );
    }

    #[test]
    fn role_lifetime_bounds_match_agent_delegation_constants(
        lifetime_secs in 0u64..=30_000,
    ) {
        let role_res = Role::new(
            "worker",
            WorldScopes::JOIN,
            vec![WORLD.to_owned()],
            lifetime_secs,
        );
        let in_bounds = (MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&lifetime_secs);
        prop_assert_eq!(role_res.is_ok(), in_bounds);
        if !in_bounds {
            prop_assert_eq!(role_res, Err(DelegationRefusal::LifetimeOutOfBounds));
        }
    }
}
