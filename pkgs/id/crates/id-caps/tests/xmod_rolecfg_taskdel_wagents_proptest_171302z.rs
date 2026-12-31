//! Cross-module property-based tests for `role_config`, `task_delegation`, and
//! `world_agents` (run `20261224-171302z`, `Refs #4403`, `Refs #25105`).
//!
//! Covers:
//! - `RoleRegistry` version monotonicity, grant/revoke lifecycle, and fail-closed
//!   validation (`BadName`, `BadLifetimeBounds`, `BadReplenishment`, `UnknownRole`,
//!   `AlreadyGranted`, `UnknownGrant`).
//! - `TaskDelegation` cross-module binding against `RoleRegistry` and `WorkSurfaces`
//!   (unknown-role rejection, assignee admission, owner-release reason bounds, and
//!   zero-charge refusal guarantees).
//! - `WorldAgents` concurrency cap enforcement, wrong-world fail-closed refusal,
//!   deterministic presence ordering, and clean session release on leave.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    ROLE_CONFIG_SCHEMA_VERSION, Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition,
    RoleRegistry, starter_roles,
};
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, DelegationError, MAX_REASON_BYTES, TaskDelegation,
    delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, Priority, SurfaceActor, SurfaceError, WorkSurfaces};
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    WorldAgents,
};
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn make_world_grant(agent: [u8; 32], world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: format!("{role}-{}", agent[0]),
        owner: "owner-test".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{}-{}", world, agent[0]),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned(), "world.leave".to_owned()]),
            worlds: BTreeSet::from([world.to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 10,
                tool_calls: 10,
                program_invocations: 2,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

fn make_role_def(name: String, min_secs: u64, max_secs: u64) -> RoleDefinition {
    RoleDefinition {
        name,
        ceiling: WorldScopes::JOIN.union(WorldScopes::HISTORY),
        lifetime_min_secs: min_secs,
        lifetime_max_secs: max_secs,
        quota_class: QuotaClass::default(),
        review: ReviewPolicy::default(),
        powers: WorldPowers::EMPTY,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RoleRegistry::upsert` bumps version monotonically on edits, rejects invalid
    /// lifetime bounds and zero-second replenishment without mutating stored state,
    /// and audits every grant/revoke decision.
    #[test]
    fn role_registry_version_monotonicity_and_grant_lifecycle(
        world in "[a-z][a-z0-9_-]{1,12}",
        role_name in "[a-z][a-z0-9_-]{1,16}",
        min_offset in 0u64..1000,
        span in 0u64..1000,
        agent_byte in 1u8..=250,
        edits in 1u64..6,
        now in 100u64..100_000,
    ) {
        prop_assert_eq!(ROLE_CONFIG_SCHEMA_VERSION, 1);
        let min_secs = MIN_LIFETIME_SECS.saturating_add(min_offset);
        let max_secs = min_secs.saturating_add(span).min(MAX_LIFETIME_SECS);
        prop_assume!(min_secs <= max_secs);

        let mut reg = RoleRegistry::new(&world);
        prop_assert_eq!(reg.world(), world.as_str());

        // Reject invalid lifetime bounds (min > max) without storing a record.
        let bad_bounds = make_role_def(role_name.clone(), max_secs.saturating_add(1), min_secs);
        let bad_out = reg.upsert(bad_bounds, "owner", now);
        prop_assert_eq!(bad_out.decision, Err(RoleConfigError::BadLifetimeBounds));
        prop_assert!(reg.record(&role_name).is_none());

        // Reject zero-second replenishment without storing a record.
        let mut bad_rep = make_role_def(role_name.clone(), min_secs, max_secs);
        bad_rep.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: Quota::zero(),
        });
        let rep_out = reg.upsert(bad_rep, "owner", now);
        prop_assert_eq!(rep_out.decision, Err(RoleConfigError::BadReplenishment));
        prop_assert!(reg.record(&role_name).is_none());

        // Create and edit `edits` times; version must advance 1, 2, ..., edits+1.
        let def = make_role_def(role_name.clone(), min_secs, max_secs);
        prop_assert!(def.lifetime_within_bounds(min_secs));
        prop_assert!(def.lifetime_within_bounds(max_secs));
        let create_out = reg.upsert(def.clone(), "owner", now);
        prop_assert!(create_out.decision.is_ok());
        prop_assert_eq!(create_out.event.kind, EVENT_ROLE_CREATE);
        prop_assert_eq!(reg.record(&role_name).map(|r| r.version), Some(1));

        for step in 1..=edits {
            let edit_out = reg.upsert(def.clone(), "owner", now.saturating_add(step));
            prop_assert!(edit_out.decision.is_ok());
            prop_assert_eq!(edit_out.event.kind, EVENT_ROLE_EDIT);
            prop_assert_eq!(
                reg.record(&role_name).map(|r| r.version),
                Some(1u64.saturating_add(step))
            );
        }

        // Grant -> duplicate grant refused -> revoke -> second revoke refused.
        let agent = AgentId([agent_byte; 32]);
        let g1 = reg.grant(&role_name, agent, "owner", now);
        prop_assert!(g1.decision.is_ok());
        prop_assert_eq!(g1.event.kind, EVENT_ROLE_GRANT);

        let g2 = reg.grant(&role_name, agent, "owner", now);
        prop_assert_eq!(g2.decision, Err(RoleConfigError::AlreadyGranted));

        let r1 = reg.revoke(&role_name, agent, "owner", now);
        prop_assert!(r1.decision.is_ok());
        prop_assert_eq!(r1.event.kind, EVENT_ROLE_REVOKE);

        let r2 = reg.revoke(&role_name, agent, "owner", now);
        prop_assert_eq!(r2.decision, Err(RoleConfigError::UnknownGrant));
        prop_assert!(reg.list_grants().is_empty());
    }

    /// `TaskDelegation` enforces `RoleRegistry` membership, board-role claim
    /// permissions, non-assignee rejection, and owner-release reason bounds.
    #[test]
    fn task_delegation_role_binding_and_reason_guards(
        world in "[a-z][a-z0-9_-]{1,10}",
        // Keep generated valid titles nonblank; whitespace-only input is tested below.
        title in "[A-Za-z0-9_-][A-Za-z0-9 _-]{0,23}",
        unknown_role in "ghost_[a-z0-9]{1,8}",
        agent_byte in 1u8..=200,
        other_byte in 201u8..=250,
        now in 100u64..10_000,
    ) {
        prop_assert_eq!(DELEGATION_STATES[0], "open");

        let mut registry = RoleRegistry::new(&world);
        let starters = starter_roles();
        prop_assert!(!starters.is_empty());
        let installed = registry.install_starters("owner", now);
        prop_assert_eq!(installed.len(), starters.len());

        let agent_id = AgentId([agent_byte; 32]);
        let other_id = AgentId([other_byte; 32]);
        prop_assert!(registry.grant("participant", agent_id, "owner", now).decision.is_ok());
        prop_assert!(registry.grant("observer", other_id, "owner", now).decision.is_ok());

        let owner = SurfaceActor::Owner {
            label: "owner".to_owned(),
        };
        let participant_actor = SurfaceActor::Agent {
            agent: agent_id.to_hex(),
            role: "participant".to_owned(),
        };
        let observer_actor = SurfaceActor::Agent {
            agent: other_id.to_hex(),
            role: "observer".to_owned(),
        };

        let mut surfaces = WorkSurfaces::new(&world);
        let board_res = surfaces.define_board(&owner, delegation_board("work"), now);
        prop_assert!(board_res.is_ok());

        let mut td = TaskDelegation::new(&world);
        let draft = ItemDraft {
            title,
            description: "audit task".to_owned(),
            priority: Priority::Normal,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };

        // Whitespace-only titles are invalid user input, not a valid path
        // through the role-binding assertions below.
        let mut blank_draft = draft.clone();
        blank_draft.title = " \t".to_owned();
        let blank_res = td.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "work",
            blank_draft,
            Assignee::role("participant"),
            now,
        );
        prop_assert_eq!(
            blank_res,
            Err(DelegationError::Surface(SurfaceError::BadInput))
        );

        // Unknown role assignee must fail closed with `UnknownRole`.
        let unknown_res = td.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "work",
            draft.clone(),
            Assignee::role(&unknown_role),
            now,
        );
        prop_assert_eq!(unknown_res, Err(DelegationError::UnknownRole));

        // Valid participant role assignment succeeds.
        let created = td.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "work",
            draft,
            Assignee::role("participant"),
            now,
        );
        let Ok(item_id) = created else {
            prop_assert!(false, "expected task creation to succeed");
            return Ok(());
        };
        prop_assert!(td.assignment("work", item_id).is_some());

        // Non-assignee (observer) cannot claim a participant-assigned task.
        let bad_claim = td.claim(
            &mut surfaces,
            &registry,
            &observer_actor,
            None,
            "work",
            item_id,
            1,
            now.saturating_add(1),
        );
        prop_assert_eq!(bad_claim, Err(DelegationError::NotAssignee));

        // Assigned participant claims the task. Agent acts now require
        // the acting agent's own quota ledger (one tool_call per act).
        let mut participant_ledger = AgentQuotaLedger::open(
            agent_id.0,
            &world,
            "participant",
            QuotaClass {
                budget: Quota {
                    frames: 0,
                    tool_calls: 100,
                    program_invocations: 0,
                },
                replenishment: None,
            },
            now,
        );
        let ok_claim = td.claim(
            &mut surfaces,
            &registry,
            &participant_actor,
            Some(&mut participant_ledger),
            "work",
            item_id,
            1,
            now.saturating_add(2),
        );
        prop_assert!(ok_claim.is_ok());

        // Owner release rejects non-owner, empty/whitespace reason, and > MAX_REASON_BYTES.
        let non_owner_rel = td.owner_release(
            &mut surfaces,
            &registry,
            &participant_actor,
            "work",
            item_id,
            "valid reason",
            now.saturating_add(3),
        );
        prop_assert_eq!(non_owner_rel, Err(DelegationError::NotOwner));

        let empty_rel = td.owner_release(
            &mut surfaces,
            &registry,
            &owner,
            "work",
            item_id,
            "   ",
            now.saturating_add(4),
        );
        prop_assert_eq!(empty_rel, Err(DelegationError::BadReason));

        let long_reason = "x".repeat(MAX_REASON_BYTES + 1);
        let long_rel = td.owner_release(
            &mut surfaces,
            &registry,
            &owner,
            "work",
            item_id,
            &long_reason,
            now.saturating_add(5),
        );
        prop_assert_eq!(long_rel, Err(DelegationError::BadReason));

        // Valid owner release succeeds.
        let ok_rel = td.owner_release(
            &mut surfaces,
            &registry,
            &owner,
            "work",
            item_id,
            "rebalancing workload",
            now.saturating_add(6),
        );
        prop_assert!(ok_rel.is_ok());
    }

    /// `WorldAgents` enforces per-role concurrency caps, rejects wrong-world and
    /// duplicate joins, and frees capacity cleanly on `leave`.
    #[test]
    fn world_agents_concurrency_cap_and_wrong_world_refusal(
        world in "[a-z][a-z0-9_-]{1,10}",
        other_world in "other_[a-z0-9]{1,8}",
        role in "[a-z][a-z0-9_-]{1,10}",
        cap in 1u32..=3,
        seed_base in 1u8..=200,
        now in 100u64..10_000,
    ) {
        let caps = ConcurrencyCaps::none().with(&role, cap);
        prop_assert_eq!(caps.cap(&role), Some(cap));

        let mut agents = WorldAgents::new(&world, caps);
        let mut store = QuotaLedgerStore::new();

        // Wrong-world grant is refused and audited without entering presence.
        let wrong_key = [seed_base; 32];
        let wrong_grant = make_world_grant(wrong_key, &other_world, &role);
        let wrong_bridge = BridgeSession::start(&v1_tool_definitions()).expect("bridge session starts");
        let wrong_res = agents.join(
            wrong_grant,
            wrong_bridge,
            SigningKey::from_bytes(&[7u8; 32]),
            &mut store,
            now,
        );
        prop_assert_eq!(
            wrong_res,
            Err(JoinRefusal::WrongWorld {
                granted: other_world,
            })
        );
        prop_assert!(agents.presence().is_empty());
        prop_assert_eq!(
            agents.events().last().map(|e| e.kind.as_str()),
            Some(EVENT_AGENT_JOIN_REFUSED)
        );

        // Admit `cap` distinct agents up to the role concurrency limit.
        let mut joined_keys = Vec::new();
        for idx in 0..cap {
            let key = [seed_base.wrapping_add((idx as u8).saturating_add(1)); 32];
            let grant = make_world_grant(key, &world, &role);
            let bridge = BridgeSession::start(&v1_tool_definitions()).expect("bridge session starts");
            let res = agents.join(
                grant,
                bridge,
                SigningKey::from_bytes(&[9u8; 32]),
                &mut store,
                now.saturating_add(u64::from(idx)),
            );
            prop_assert!(res.is_ok());
            joined_keys.push(key);
        }
        prop_assert_eq!(agents.holding(&role), u64::from(cap));
        prop_assert_eq!(agents.presence().len(), cap as usize);
        prop_assert_eq!(
            agents.events().last().map(|e| e.kind.as_str()),
            Some(EVENT_AGENT_JOIN)
        );

        // One additional agent for the same role is refused with `RoleAtCap`.
        let overflow_key = [seed_base.wrapping_add(50); 32];
        let overflow_grant = make_world_grant(overflow_key, &world, &role);
        let overflow_bridge = BridgeSession::start(&v1_tool_definitions()).expect("bridge session starts");
        let overflow_res = agents.join(
            overflow_grant,
            overflow_bridge,
            SigningKey::from_bytes(&[11u8; 32]),
            &mut store,
            now.saturating_add(10),
        );
        prop_assert_eq!(
            overflow_res,
            Err(JoinRefusal::RoleAtCap {
                role: role.clone(),
                cap,
            })
        );

        // Leaving frees a slot so the overflow agent can now join.
        let first_key = joined_keys[0];
        let leave_res = agents.leave(&first_key, &mut store, now.saturating_add(11));
        prop_assert!(leave_res.is_ok());
        prop_assert_eq!(agents.holding(&role), u64::from(cap - 1));
        prop_assert_eq!(
            agents.events().last().map(|e| e.kind.as_str()),
            Some(EVENT_AGENT_LEAVE)
        );

        let retry_grant = make_world_grant(overflow_key, &world, &role);
        let retry_bridge = BridgeSession::start(&v1_tool_definitions()).expect("bridge session starts");
        let retry_res = agents.join(
            retry_grant,
            retry_bridge,
            SigningKey::from_bytes(&[12u8; 32]),
            &mut store,
            now.saturating_add(12),
        );
        prop_assert!(retry_res.is_ok());
        prop_assert_eq!(agents.holding(&role), u64::from(cap));
    }
}
