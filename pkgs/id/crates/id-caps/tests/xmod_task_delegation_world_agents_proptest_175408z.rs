//! Cross-module property-based tests for [`id_caps::task_delegation`] and
//! [`id_caps::world_agents`].
//!
//! Verifies role concurrency caps, wrong-world join refusals, delegation task
//! creation and quota charging, owner-release guardrails, and ledger checkout
//! exclusivity across `WorldAgents` and `TaskDelegation`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, Quota, RoleGrant};
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::task_delegation::{
    Assignee, DelegationError, TASK_ACT_CHARGE, TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, SurfaceError, WorkSurfaces};
use id_caps::world_agents::{ConcurrencyCaps, JoinRefusal, WorldAgents};
use proptest::prelude::*;

const WORLD: &str = "studio";
const BOARD: &str = "work";
const NOW: u64 = 1_800_000_000;

fn make_grant(agent_byte: u8, world: &str, role: &str) -> RoleGrant {
    RoleGrant {
        agent_key: [agent_byte; 32],
        agent_label: format!("{role}-{agent_byte}"),
        owner: "owner".to_owned(),
        world: world.to_owned(),
        capability_ref: format!("grant-{agent_byte}"),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from([
                "world.join".to_owned(),
                "world.leave".to_owned(),
                "screen.read".to_owned(),
            ]),
            worlds: BTreeSet::from([world.to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 16,
                tool_calls: 16,
                program_invocations: 0,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

fn setup_delegation() -> (RoleRegistry, WorkSurfaces, TaskDelegation) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", NOW);
    for byte in 1u8..=3u8 {
        let _ = registry.grant("participant", AgentId([byte; 32]), "owner", NOW);
    }
    let mut surfaces = WorkSurfaces::new(WORLD);
    let _ = surfaces.define_board(&SurfaceActor::owner("owner"), delegation_board(BOARD), NOW);
    (registry, surfaces, TaskDelegation::new(WORLD))
}

proptest! {
    #[test]
    fn world_agents_enforces_concurrency_cap_and_wrong_world(
        cap in 0u32..=4u32,
        other_world in "[a-z]{3,8}",
    ) {
        prop_assume!(other_world != WORLD);

        let mut agents = WorldAgents::new(WORLD, ConcurrencyCaps::none().with("participant", cap));
        let mut store = QuotaLedgerStore::new();
        let defs = v1_tool_definitions();

        // Wrong world is always refused before touching the store.
        if let Ok(bridge) = BridgeSession::start(&defs) {
            let res = agents.join(
                make_grant(99, &other_world, "participant"),
                bridge,
                SigningKey::from_bytes(&[7; 32]),
                &mut store,
                NOW,
            );
            prop_assert!(matches!(res, Err(JoinRefusal::WrongWorld { .. })), "expected WrongWorld");
        }

        for idx in 1u8..=(cap as u8) {
            if let Ok(bridge) = BridgeSession::start(&defs) {
                let res = agents.join(
                    make_grant(idx, WORLD, "participant"),
                    bridge,
                    SigningKey::from_bytes(&[7; 32]),
                    &mut store,
                    NOW,
                );
                prop_assert!(res.is_ok());
            }
        }
        prop_assert_eq!(agents.holding("participant"), u64::from(cap));

        // One more agent beyond the cap must be refused with RoleAtCap.
        if let Ok(bridge) = BridgeSession::start(&defs) {
            let over = agents.join(
                make_grant(50, WORLD, "participant"),
                bridge,
                SigningKey::from_bytes(&[7; 32]),
                &mut store,
                NOW,
            );
            prop_assert!(matches!(over, Err(JoinRefusal::RoleAtCap { .. })), "expected RoleAtCap");
        }

        // Leaving frees a slot.
        if cap > 0 {
            let leave_res = agents.leave(&[1u8; 32], &mut store, NOW + 1);
            prop_assert!(leave_res.is_ok());
            prop_assert_eq!(agents.holding("participant"), u64::from(cap - 1));
        }
    }

    #[test]
    fn delegation_create_enforces_quota_ledger_and_owner_release(
        title in "[a-zA-Z0-9 ]{1,24}",
        tool_calls in 0u64..=3u64,
    ) {
        let (registry, mut surfaces, mut delegation) = setup_delegation();
        let actor = SurfaceActor::agent(AgentId([1u8; 32]), "participant");
        let mut ledger = AgentQuotaLedger::open(
            [1u8; 32],
            WORLD,
            "participant",
            QuotaClass {
                budget: Quota {
                    frames: 0,
                    tool_calls,
                    program_invocations: 0,
                },
                replenishment: None,
            },
            NOW,
        );
        // create_item rejects trim-empty titles with SurfaceError::BadInput
        // (uncharged); the strategy admits all-space titles.
        let title_blank = title.trim().is_empty();
        let draft = ItemDraft {
            title,
            ..ItemDraft::default()
        };

        let created = delegation.create(
            &mut surfaces,
            &registry,
            &actor,
            Some(&mut ledger),
            BOARD,
            draft,
            Assignee::role("participant"),
            NOW,
        );

        if tool_calls >= TASK_ACT_CHARGE.tool_calls && title_blank {
            prop_assert_eq!(
                created,
                Err(DelegationError::Surface(SurfaceError::BadInput))
            );
            prop_assert_eq!(ledger.spend(NOW).tool_calls, 0);
        } else if tool_calls >= TASK_ACT_CHARGE.tool_calls {
            prop_assert!(created.is_ok());
            if let Ok(item_id) = created {
                prop_assert!(delegation.assignment(BOARD, item_id).is_some());
                prop_assert_eq!(ledger.spend(NOW).tool_calls, TASK_ACT_CHARGE.tool_calls);

                // Non-owner cannot call owner_release.
                let non_owner_release =
                    delegation.owner_release(&mut surfaces, &registry, &actor, BOARD, item_id, "cleanup", NOW + 1);
                prop_assert_eq!(non_owner_release, Err(DelegationError::NotOwner));

                // Owner cannot release with a blank reason.
                let bad_reason = delegation.owner_release(
                    &mut surfaces,
                    &registry,
                    &SurfaceActor::owner("owner"),
                    BOARD,
                    item_id,
                    "   ",
                    NOW + 1,
                );
                prop_assert_eq!(bad_reason, Err(DelegationError::BadReason));
            }
        } else {
            prop_assert!(matches!(created, Err(DelegationError::QuotaExhausted(_))));
            prop_assert_eq!(ledger.spend(NOW).tool_calls, 0);
        }
    }

    #[test]
    fn mismatched_ledger_is_refused_without_charging(
        title in "[a-z]{3,12}",
    ) {
        let (registry, mut surfaces, mut delegation) = setup_delegation();
        let actor = SurfaceActor::agent(AgentId([1u8; 32]), "participant");
        // Ledger belongs to agent 2, not agent 1.
        let mut wrong_ledger = AgentQuotaLedger::open(
            [2u8; 32],
            WORLD,
            "participant",
            QuotaClass {
                budget: Quota {
                    frames: 0,
                    tool_calls: 10,
                    program_invocations: 0,
                },
                replenishment: None,
            },
            NOW,
        );
        let res = delegation.create(
            &mut surfaces,
            &registry,
            &actor,
            Some(&mut wrong_ledger),
            BOARD,
            ItemDraft {
                title,
                ..ItemDraft::default()
            },
            Assignee::role("participant"),
            NOW,
        );
        prop_assert_eq!(res, Err(DelegationError::LedgerMismatch));
        prop_assert_eq!(wrong_ledger.spend(NOW).tool_calls, 0);
    }
}
