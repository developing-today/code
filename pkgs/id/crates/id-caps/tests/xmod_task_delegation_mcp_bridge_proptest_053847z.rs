//! Cross-module property-based tests for `id_caps::task_delegation` and
//! `id_caps::mcp_bridge`.
//!
//! Verifies that MCP bridge session pinning, frame translation, and
//! fail-closed tool refusals compose cleanly with `TaskDelegation` lifecycle
//! transitions, `AgentQuotaLedger` charging, and owner-release bounds.
//!
//! Refs #4403, #25105.
//!
//! ABI.md drift audit (Run 20270101-072435, base 20e737cd579b):
//! Pure Rust `id-caps` cross-module property-based test suite for
//! `task_delegation` and `mcp_bridge`; no `extern "C"`, `#[no_mangle]`, or
//! Roc host/WASM linear-memory FFI surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_quota_ledger::AgentQuotaLedger;
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, RoleRegistry};
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, DelegationError, MAX_REASON_BYTES, TASK_ACT_CHARGE,
    TaskDelegation, delegation_board,
};
use id_caps::work_surfaces::{ItemDraft, Priority, SurfaceActor, WorkSurfaces};
use proptest::prelude::*;
use serde_json::json;

fn setup_world(
    world_name: &str,
    board_name: &str,
    agent_byte: u8,
    now: u64,
) -> Result<
    (
        RoleRegistry,
        WorkSurfaces,
        SurfaceActor,
        SurfaceActor,
        AgentId,
    ),
    TestCaseError,
> {
    let mut registry = RoleRegistry::new(world_name);
    registry.install_starters("owner", now);
    let agent_id = AgentId([agent_byte; 32]);
    let grant = registry.grant("participant", agent_id, "owner", now);
    prop_assert!(grant.decision.is_ok());

    let owner = SurfaceActor::Owner {
        label: "owner".to_owned(),
    };
    let agent_actor = SurfaceActor::Agent {
        agent: agent_id.to_hex(),
        role: "participant".to_owned(),
    };

    let mut surfaces = WorkSurfaces::new(world_name);
    let def_res = surfaces.define_board(&owner, delegation_board(board_name), now);
    prop_assert!(def_res.is_ok());

    Ok((registry, surfaces, owner, agent_actor, agent_id))
}

fn open_ledger(
    agent_id: AgentId,
    world_name: &str,
    budget_units: u64,
    now: u64,
) -> AgentQuotaLedger {
    AgentQuotaLedger::open(
        agent_id.0,
        world_name,
        "participant",
        QuotaClass {
            budget: Quota {
                frames: budget_units,
                tool_calls: budget_units,
                program_invocations: budget_units,
            },
            replenishment: None,
        },
        now,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn bridge_join_and_delegation_lifecycle_preserve_monotone_versions_and_audit_trail(
        world_suffix in "[a-z0-9]{1,8}",
        board_suffix in "[a-z0-9]{1,8}",
        title in "[a-zA-Z0-9 _-]{1,24}".prop_filter(
            "title must not be blank",
            |s| !s.trim().is_empty(),
        ),
        agent_byte in 1_u8..=250_u8,
        base_ts in 1_000_u64..100_000_u64,
    ) {
        let world_name = format!("world-{world_suffix}");
        let board_name = format!("board-{board_suffix}");
        let (registry, mut surfaces, owner, agent_actor, agent_id) =
            setup_world(&world_name, &board_name, agent_byte, base_ts)?;

        let defs = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&defs) else {
            return Err(TestCaseError::fail("BridgeSession::start should accept v1 definitions"));
        };
        prop_assert!(!session.is_terminated());
        prop_assert!(!session.is_joined());
        prop_assert!(session.verify_definitions(&defs).is_ok());

        // world.join now requires a capability string argument.
        let join_res = session.tool_action("world.join", &json!({ "capability": "cap-join" }));
        prop_assert!(matches!(join_res, Ok(ToolAction::SendFrame(_))));
        prop_assert!(session.is_joined());

        let mut td = TaskDelegation::new(&world_name);
        let draft = ItemDraft {
            title: title.clone(),
            description: format!("task on {board_name}"),
            priority: Priority::Normal,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        let Ok(item_id) = td.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            &board_name,
            draft,
            Assignee::role("participant"),
            base_ts + 1,
        ) else {
            return Err(TestCaseError::fail("owner create should succeed"));
        };
        prop_assert!(td.assignment(&board_name, item_id).is_some());

        let Ok(board_view) = surfaces.board(&registry, &owner, &board_name, base_ts + 1) else {
            return Err(TestCaseError::fail("owner board read should succeed"));
        };
        let Some(v0) = board_view.items.iter().find(|i| i.id == item_id).map(|i| i.version) else {
            return Err(TestCaseError::fail("created item must be present on board"));
        };

        let mut ledger = open_ledger(agent_id, &world_name, 10_000, base_ts);
        let claim_res = td.claim(
            &mut surfaces,
            &registry,
            &agent_actor,
            Some(&mut ledger),
            &board_name,
            item_id,
            v0,
            base_ts + 2,
        );
        prop_assert!(claim_res.is_ok());

        let Ok(post_claim_view) = surfaces.board(&registry, &agent_actor, &board_name, base_ts + 2) else {
            return Err(TestCaseError::fail("agent board read should succeed"));
        };
        let Some(v1) = post_claim_view.items.iter().find(|i| i.id == item_id).map(|i| i.version) else {
            return Err(TestCaseError::fail("claimed item must remain on board"));
        };
        prop_assert!(v1 > v0);

        let Ok(v2) = td.transition(
            &mut surfaces,
            &registry,
            &agent_actor,
            Some(&mut ledger),
            &board_name,
            item_id,
            DELEGATION_STATES[1],
            v1,
            base_ts + 3,
        ) else {
            return Err(TestCaseError::fail("claimant transition to in-progress should succeed"));
        };
        prop_assert!(v2 > v1);

        let chat_res = session.tool_action("chat.post", &json!({ "text": format!("claimed #{item_id}") }));
        prop_assert!(matches!(chat_res, Ok(ToolAction::SendFrame(_))));

        // Two agent actions (claim + transition) must each have recorded TASK_ACT_CHARGE.
        let charged_events = td
            .events()
            .iter()
            .filter(|e| e.outcome == "executed" && e.charged == TASK_ACT_CHARGE)
            .count();
        prop_assert_eq!(charged_events, 2);

        let leave_res = session.tool_action("world.leave", &json!({}));
        prop_assert_eq!(leave_res, Ok(ToolAction::Close));
        prop_assert!(!session.is_joined());
    }

    #[test]
    fn bridge_definition_tampering_terminates_while_delegation_rejects_bad_assignee_and_ledger(
        tamper_idx in 0_usize..7_usize,
        bad_agent in "[g-z]{4,16}",
        agent_byte in 1_u8..=250_u8,
        base_ts in 1_000_u64..100_000_u64,
    ) {
        let defs = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&defs) else {
            return Err(TestCaseError::fail("start must accept v1 definitions"));
        };
        let pinned = session.pinned_definition_hash();

        let mut tampered = defs.clone();
        tampered[tamper_idx].ceiling.push_str(".escalated");
        let verify_err = session.verify_definitions(&tampered);
        prop_assert!(matches!(
            verify_err,
            Err(BridgeError::DefinitionChanged { expected, actual }) if expected == pinned && actual != pinned
        ), "expected DefinitionChanged");
        prop_assert!(session.is_terminated());

        // Re-presenting the original definitions must never un-terminate the session.
        prop_assert!(matches!(
            session.verify_definitions(&defs),
            Err(BridgeError::DefinitionChanged { .. })
        ), "expected DefinitionChanged");
        prop_assert_eq!(
            session.tool_action("world.join", &json!({})),
            Err(BridgeError::Terminated)
        );

        let (registry, mut surfaces, owner, agent_actor, agent_id) =
            setup_world("world-sec", "board-sec", agent_byte, base_ts)?;
        let mut td = TaskDelegation::new("world-sec");
        let draft = ItemDraft {
            title: "security check".to_owned(),
            description: "invalid assignee".to_owned(),
            priority: Priority::High,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };

        // Non-hex / wrong-length Agent assignee must be rejected with NotAssignee.
        let bad_res = td.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "board-sec",
            draft.clone(),
            Assignee::Agent {
                agent: bad_agent,
                role: "participant".to_owned(),
            },
            base_ts + 1,
        );
        prop_assert_eq!(bad_res, Err(DelegationError::NotAssignee));

        // Unknown role must be rejected with UnknownRole.
        let unknown_role_res = td.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "board-sec",
            draft.clone(),
            Assignee::role("nonexistent-role"),
            base_ts + 2,
        );
        prop_assert_eq!(unknown_role_res, Err(DelegationError::UnknownRole));

        // Agent acting without its own ledger must fail with LedgerMismatch.
        let wrong_world_ledger_res = td.create(
            &mut surfaces,
            &registry,
            &agent_actor,
            None,
            "board-sec",
            draft.clone(),
            Assignee::role("participant"),
            base_ts + 3,
        );
        prop_assert_eq!(wrong_world_ledger_res, Err(DelegationError::LedgerMismatch));

        let mut other_world_ledger = open_ledger(agent_id, "other-world", 10_000, base_ts);
        let mismatch_res = td.create(
            &mut surfaces,
            &registry,
            &agent_actor,
            Some(&mut other_world_ledger),
            "board-sec",
            draft,
            Assignee::role("participant"),
            base_ts + 4,
        );
        prop_assert_eq!(mismatch_res, Err(DelegationError::LedgerMismatch));
    }

    #[test]
    fn forbidden_bridge_tools_and_owner_release_reason_bounds_fail_closed(
        forbidden_idx in 0_usize..FORBIDDEN_TOOL_NAMES.len(),
        extra_bytes in 1_usize..=64_usize,
        agent_byte in 1_u8..=250_u8,
        base_ts in 1_000_u64..100_000_u64,
    ) {
        let defs = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&defs) else {
            return Err(TestCaseError::fail("start must accept v1 definitions"));
        };

        // Unjoined calls to session-requiring tools must fail with NotJoined.
        prop_assert_eq!(
            session.tool_action("chat.post", &json!({ "text": "hello" })),
            Err(BridgeError::NotJoined { tool: "chat.post" })
        );

        let forbidden = FORBIDDEN_TOOL_NAMES[forbidden_idx];
        prop_assert_eq!(
            session.tool_action(forbidden, &json!({})),
            Err(BridgeError::UnknownTool {
                name: forbidden.to_owned(),
            })
        );

        let (registry, mut surfaces, owner, agent_actor, agent_id) =
            setup_world("world-rel", "board-rel", agent_byte, base_ts)?;
        let mut td = TaskDelegation::new("world-rel");
        let draft = ItemDraft {
            title: "release check".to_owned(),
            description: "reason length bounds".to_owned(),
            priority: Priority::Normal,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        let Ok(item_id) = td.create(
            &mut surfaces,
            &registry,
            &owner,
            None,
            "board-rel",
            draft,
            Assignee::role("participant"),
            base_ts + 1,
        ) else {
            return Err(TestCaseError::fail("owner create should succeed"));
        };
        let Ok(view) = surfaces.board(&registry, &owner, "board-rel", base_ts + 1) else {
            return Err(TestCaseError::fail("board read should succeed"));
        };
        let Some(v0) = view.items.iter().find(|i| i.id == item_id).map(|i| i.version) else {
            return Err(TestCaseError::fail("item must exist"));
        };
        let mut ledger = open_ledger(agent_id, "world-rel", 10_000, base_ts);
        prop_assert!(
            td.claim(
                &mut surfaces,
                &registry,
                &agent_actor,
                Some(&mut ledger),
                "board-rel",
                item_id,
                v0,
                base_ts + 2,
            )
            .is_ok()
        );

        // Non-owner release must be refused with NotOwner.
        let non_owner_res = td.owner_release(
            &mut surfaces,
            &registry,
            &agent_actor,
            "board-rel",
            item_id,
            "valid reason",
            base_ts + 3,
        );
        prop_assert_eq!(non_owner_res, Err(DelegationError::NotOwner));

        // Empty or > MAX_REASON_BYTES reasons must be refused with BadReason.
        let empty_res = td.owner_release(
            &mut surfaces,
            &registry,
            &owner,
            "board-rel",
            item_id,
            "   ",
            base_ts + 4,
        );
        prop_assert_eq!(empty_res, Err(DelegationError::BadReason));

        let oversize_reason = "x".repeat(MAX_REASON_BYTES + extra_bytes);
        let oversize_res = td.owner_release(
            &mut surfaces,
            &registry,
            &owner,
            "board-rel",
            item_id,
            &oversize_reason,
            base_ts + 5,
        );
        prop_assert_eq!(oversize_res, Err(DelegationError::BadReason));

        // Exact MAX_REASON_BYTES reason must succeed and clear claimant.
        let max_reason = "r".repeat(MAX_REASON_BYTES);
        prop_assert!(
            td.owner_release(
                &mut surfaces,
                &registry,
                &owner,
                "board-rel",
                item_id,
                &max_reason,
                base_ts + 6,
            )
            .is_ok()
        );
        prop_assert!(
            td.assignment("board-rel", item_id)
                .is_some_and(|a| a.claimant.is_none())
        );
    }
}
