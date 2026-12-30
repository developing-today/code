//! Property-based tests for `cap_disclosure`, `task_delegation`, and `mcp_bridge`.
//!
//! Covers capability disclosure catalog validation and release target binding,
//! task delegation board/assignee/error-code invariants, and MCP bridge
//! definition pinning, termination fail-closed behavior, and forbidden-name exclusion.

use std::collections::BTreeSet;

use id_caps::cap_disclosure::{
    CapabilityDisclosure, DisclosureError, ReleaseAuditTarget, ReleaseCapabilityDisclosure,
    ReleaseDisclosureError,
};
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolDefinition, v1_tool_definitions,
};
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, DelegationError, TaskDelegation, delegation_board,
};
use proptest::prelude::*;

const KNOWN_CAPS: [&str; 6] = [
    "kv.get",
    "kv.set",
    "blob.get",
    "chat.say",
    "time.now",
    "world.info",
];

fn arb_known_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(
        (0usize..KNOWN_CAPS.len()).prop_map(|i| KNOWN_CAPS[i].to_owned()),
        0..=6,
    )
}

proptest! {
    #[test]
    fn cap_disclosure_accepts_known_sets_and_rejects_unknown(
        known in arb_known_cap_set(),
        unknown_suffix in "[a-z0-9_]{1,16}",
        release in any::<[u8; 32]>(),
        program in any::<[u8; 32]>(),
    ) {
        let ok = CapabilityDisclosure::from_scan(known.clone(), None);
        let Ok(disclosure) = ok else {
            prop_assert!(false, "known requested set with no scan must succeed");
            return Ok(());
        };
        prop_assert!(disclosure.requested_not_observed().is_none());

        let target = ReleaseAuditTarget { release, program };
        prop_assert!(ReleaseCapabilityDisclosure::from_bound_scan(target, known.clone(), None).is_ok());

        let mut bad = known;
        let unknown_name = format!("bogus_cap_{unknown_suffix}");
        bad.insert(unknown_name.clone());
        match CapabilityDisclosure::from_scan(bad.clone(), None) {
            Err(DisclosureError::UnknownRequested(set)) => {
                prop_assert!(set.contains(&unknown_name));
            }
            other => prop_assert!(false, "expected UnknownRequested, got {other:?}"),
        }
        match ReleaseCapabilityDisclosure::from_bound_scan(target, bad, None) {
            Err(ReleaseDisclosureError::Disclosure(DisclosureError::UnknownRequested(set))) => {
                prop_assert!(set.contains(&unknown_name));
            }
            other => prop_assert!(false, "expected ReleaseDisclosureError::Disclosure, got {other:?}"),
        }
    }

    #[test]
    fn task_delegation_board_assignees_and_empty_state(
        world in "[a-z0-9_-]{1,20}",
        board_name in "[a-z0-9_-]{1,20}",
        role in "[a-z0-9_-]{1,16}",
        agent in "[0-9a-f]{64}",
        item_id in any::<u64>(),
    ) {
        let board = delegation_board(&board_name);
        prop_assert_eq!(board.name, board_name.clone());
        for state in DELEGATION_STATES {
            prop_assert!(board.states.iter().any(|s| s == state));
        }

        let r_assignee = Assignee::role(&role);
        prop_assert_eq!(r_assignee.acting_role(), role.as_str());
        let a_assignee = Assignee::Agent {
            agent,
            role: role.clone(),
        };
        prop_assert_eq!(a_assignee.acting_role(), role.as_str());

        let td = TaskDelegation::new(world);
        prop_assert!(td.events().is_empty());
        prop_assert!(td.assignment(&board_name, item_id).is_none());

        for err in [
            DelegationError::UnknownRole,
            DelegationError::AssigneeCannotClaim,
            DelegationError::Unassigned,
            DelegationError::NotAssignee,
            DelegationError::NotPermitted,
            DelegationError::LedgerMismatch,
            DelegationError::NotOwner,
            DelegationError::BadReason,
        ] {
            prop_assert!(!err.code().is_empty());
        }
    }

    #[test]
    fn mcp_bridge_pins_definitions_and_fails_closed_on_drift_or_unknown_tool(
        extra_name in "custom_tool_[a-z0-9]{1,12}",
        unknown_tool in "unknown_tool_[a-z0-9]{1,12}",
    ) {
        let defs = v1_tool_definitions();
        prop_assert!(!defs.is_empty());
        for forbidden in FORBIDDEN_TOOL_NAMES {
            prop_assert!(!defs.iter().any(|d| d.name == forbidden));
        }

        let Ok(mut s1) = BridgeSession::start(&defs) else {
            prop_assert!(false, "v1 definitions must start cleanly");
            return Ok(());
        };
        let Ok(s2) = BridgeSession::start(&defs) else {
            prop_assert!(false, "v1 definitions must start cleanly");
            return Ok(());
        };
        prop_assert_eq!(s1.pinned_definition_hash(), s2.pinned_definition_hash());
        prop_assert!(!s1.is_terminated());
        prop_assert!(!s1.is_joined());
        prop_assert!(s1.verify_definitions(&defs).is_ok());

        // Unknown tool is refused with UnknownTool before termination.
        let empty_args = serde_json::json!({});
        prop_assert!(matches!(
            s1.tool_action(&unknown_tool, &empty_args),
            Err(BridgeError::UnknownTool { .. })
        ), "expected BridgeError");

        // Mutating definitions terminates the session and rejects all further actions.
        let mut drifted = defs;
        drifted.push(ToolDefinition {
            name: extra_name,
            command: "noop".to_owned(),
            ceiling: "kv.get".to_owned(),
        });
        prop_assert!(matches!(
            s1.verify_definitions(&drifted),
            Err(BridgeError::DefinitionChanged { .. })
        ), "expected BridgeError");
        prop_assert!(s1.is_terminated());
        prop_assert!(matches!(
            s1.tool_action("world.join", &empty_args),
            Err(BridgeError::Terminated)
        ));
    }
}
