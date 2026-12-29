//! Property-based tests for `preflight_text` and `task_delegation` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-27T22:32:35Z / 2026-12-27T16:32:35-06:00
//! - Seed: Gemini|2026-12-27T22:32:35Z|2026-12-27T16:32:35-06:00
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, TaskDelegation, delegation_board,
};
use proptest::prelude::*;

fn cap_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    let pool = vec![
        "chat.say".to_owned(),
        "chat.history".to_owned(),
        "fs.read".to_owned(),
        "time.tick".to_owned(),
        "kv.get".to_owned(),
    ];
    proptest::collection::btree_set(proptest::sample::select(pool), 0..=4)
}

proptest! {
    #[test]
    fn preflight_text_compatibility_render_is_deterministic_and_non_empty(
        declared_caps in cap_set_strategy(),
        scanned_caps in cap_set_strategy(),
        certified in any::<bool>(),
    ) {
        let declared = DeclaredSide {
            capabilities: declared_caps,
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: scanned_caps,
            certified,
        };
        let offered = OfferedSide::default();
        let report = preflight(&declared, &scanned, &offered);

        let text1 = render_compatibility(&report);
        let text2 = render_compatibility(&report);
        prop_assert_eq!(&text1, &text2);
        prop_assert!(!text1.is_empty());
        prop_assert!(text1.ends_with('\n'));
    }

    #[test]
    fn preflight_text_refusal_render_handles_nested_shortfalls(
        world_id in "[a-z0-9-]{1,16}",
        cap_name in "[a-z]+\\.[a-z]+",
        uncertified in any::<bool>(),
    ) {
        let node = ShortfallNode::Atom {
            cap: cap_name,
            param: None,
            reason: ShortfallReason::NotOfferedByHost,
            detail: "diagnostic".to_owned(),
        };
        let refusal = PreflightRefusal {
            world_id,
            release_digest: "sha256:test".to_owned(),
            client_platform: "test-shell".to_owned(),
            shortfall: Some(node),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: uncertified,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };

        let out1 = render_refusal(&refusal);
        let out2 = render_refusal(&refusal);
        prop_assert_eq!(&out1, &out2);
        prop_assert!(!out1.is_empty());
    }

    #[test]
    fn delegation_board_and_assignee_invariants(
        board_name in "[a-z][a-z0-9_-]{0,16}",
        role_name in "[a-z][a-z0-9_-]{0,16}",
        world_name in "[a-z][a-z0-9_-]{0,16}",
    ) {
        let board = delegation_board(&board_name);
        prop_assert_eq!(board.states.len(), DELEGATION_STATES.len());
        for state in DELEGATION_STATES {
            prop_assert!(board.states.iter().any(|s| s == state));
        }
        prop_assert_eq!(board.closing_states, vec!["done".to_owned()]);
        let Some(reviewer) = board.roles.get("reviewer") else {
            return Err(TestCaseError::fail("reviewer role must exist on delegation_board"));
        };
        prop_assert!(reviewer.read);
        prop_assert!(!reviewer.create);
        prop_assert!(reviewer.claim);
        prop_assert!(reviewer.move_items);
        prop_assert!(reviewer.close);

        let assignee = Assignee::role(&role_name);
        prop_assert_eq!(assignee.acting_role(), role_name.as_str());
        let json = serde_json::to_string(&assignee)
            .map_err(|e| TestCaseError::fail(format!("serialize assignee failed: {e}")))?;
        let parsed: Assignee = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize assignee failed: {e}")))?;
        prop_assert_eq!(parsed, assignee);

        let td = TaskDelegation::new(world_name);
        prop_assert!(td.events().is_empty());
        prop_assert!(td.assignment(&board_name, 1).is_none());
    }

    #[test]
    fn delegation_world_preflight_text_composes_cleanly(
        board_name in "[a-z][a-z0-9_-]{1,12}",
        caps in cap_set_strategy(),
    ) {
        let _board = delegation_board(&board_name);
        let report = preflight(
            &DeclaredSide {
                capabilities: caps.clone(),
                components: BTreeSet::new(),
            },
            &ScannedSide {
                capabilities: caps,
                certified: true,
            },
            &OfferedSide::default(),
        );
        let rendered = render_compatibility(&report);
        prop_assert!(!rendered.is_empty());
    }
}
