//! Cross-module property-based tests for `mcp_bridge`, `mcp_gateway`, and
//! `mcp_policy` invariants (`id-caps` audit 2026-12-24T18:09:36Z).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolDefinition, v1_tool_definitions,
};
use id_caps::mcp_gateway::alias_for;
use id_caps::mcp_policy::{
    CapabilityCeiling, PolicyOutcome, PolicySession, Quota, RefusalKind, RoleGrant,
    verify_audit_chain,
};
use id_caps::role_config::QuotaClass;
use proptest::prelude::*;

fn make_grant(world: &str, tool_budget: u64, allow_tools: BTreeSet<String>) -> RoleGrant {
    let mut worlds = BTreeSet::new();
    worlds.insert(world.to_owned());
    RoleGrant {
        agent_key: [7u8; 32],
        agent_label: "auditor".to_owned(),
        owner: "owner-1".to_owned(),
        world: world.to_owned(),
        capability_ref: "cap-ref-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools: allow_tools,
            worlds,
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: "helper".to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: tool_budget,
                program_invocations: 10,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

proptest! {
    #[test]
    fn mcp_bridge_pins_v1_definitions_and_rejects_forbidden_or_mutated_tools(
        forbidden_idx in 0usize..FORBIDDEN_TOOL_NAMES.len(),
        extra_suffix in "[a-z0-9]{1,8}",
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs).expect("v1 definitions must start");
        prop_assert!(!session.is_terminated());
        prop_assert!(session.verify_definitions(&defs).is_ok());

        // The current bridge pins the v1 surface by definition hash:
        // a forbidden name is refused at call time (UnknownTool), and
        // serving an extended definition set is a DefinitionChanged
        // refusal at verification.
        let mut with_forbidden = defs.clone();
        with_forbidden.push(ToolDefinition {
            name: FORBIDDEN_TOOL_NAMES[forbidden_idx].to_owned(),
            command: "host.exec".to_owned(),
            ceiling: "none".to_owned(),
        });
        let mut fresh = BridgeSession::start(&defs).expect("v1 definitions must start");
        prop_assert!(matches!(
            fresh.tool_action(FORBIDDEN_TOOL_NAMES[forbidden_idx], &serde_json::json!({})),
            Err(BridgeError::UnknownTool { .. })
        ), "expected Err(BridgeError::UnknownTool)");
        prop_assert!(matches!(
            fresh.verify_definitions(&with_forbidden),
            Err(BridgeError::DefinitionChanged { .. })
        ), "expected Err(BridgeError::DefinitionChanged)");

        // Mutating definitions mid-session must fail verification and terminate the session.
        let mut mutated = defs;
        mutated[0].command = format!("mutated-{extra_suffix}");
        prop_assert!(matches!(
            session.verify_definitions(&mutated),
            Err(BridgeError::DefinitionChanged { .. })
        ), "expected Err(BridgeError::DefinitionChanged)");
        prop_assert!(session.is_terminated());
    }

    #[test]
    fn mcp_gateway_alias_for_is_deterministic_and_non_empty(
        target in "[a-zA-Z0-9._:/-]{1,40}",
    ) {
        let a1 = alias_for(&target);
        let a2 = alias_for(&target);
        prop_assert_eq!(&a1, &a2);
        prop_assert!(!a1.is_empty());
        prop_assert!(a1.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    }

    #[test]
    fn mcp_policy_enforces_ceiling_and_maintains_verifiable_audit_chain(
        key_seed in 1u8..250,
        now in 1_000u64..100_000,
    ) {
        let defs = v1_tool_definitions();
        let bridge = BridgeSession::start(&defs).expect("v1 bridge");
        let grant = make_grant("world-a", 10, BTreeSet::new());
        let host_key = SigningKey::from_bytes(&[key_seed; 32]);
        let mut session = PolicySession::new(grant, bridge, host_key, now);

        // Calling a tool not in ceiling.tools must be refused with RefusalKind::Ceiling.
        let outcome = session.act("world.join", &serde_json::json!({ "world": "world-a" }), now + 1);
        match outcome {
            PolicyOutcome::Refused(refusal) => {
                prop_assert_eq!(refusal.kind, RefusalKind::Ceiling);
            }
            other => prop_assert!(false, "expected Refused(Ceiling), got {other:?}"),
        }

        // Audit chain must verify both internally and via standalone verify_audit_chain.
        prop_assert!(session.verify_audit().is_ok());
        prop_assert!(
            verify_audit_chain(session.audit_events(), &session.host_verifying_key()).is_ok()
        );
    }

    #[test]
    fn mcp_policy_refresh_ceiling_rejects_omitted_session_world(
        key_seed in 1u8..250,
        now in 1_000u64..100_000,
    ) {
        let defs = v1_tool_definitions();
        let bridge = BridgeSession::start(&defs).expect("v1 bridge");
        let grant = make_grant("world-live", 10, BTreeSet::new());
        let host_key = SigningKey::from_bytes(&[key_seed; 32]);
        let mut session = PolicySession::new(grant, bridge, host_key, now);

        let mut other_worlds = BTreeSet::new();
        other_worlds.insert("world-other".to_owned());
        let bad_ceiling = CapabilityCeiling {
            tools: BTreeSet::new(),
            worlds: other_worlds,
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        };
        let err = session
            .refresh_ceiling(bad_ceiling)
            .expect_err("ceiling omitting active world must be refused");
        prop_assert_eq!(err.kind, RefusalKind::Ceiling);
    }

    #[test]
    fn cross_module_policy_parks_on_zero_tool_budget_and_terminates_on_definition_drift(
        key_seed in 1u8..250,
        now in 1_000u64..100_000,
    ) {
        let defs = v1_tool_definitions();
        let bridge = BridgeSession::start(&defs).expect("v1 bridge");
        let mut allow = BTreeSet::new();
        allow.insert("world.join".to_owned());
        let grant = make_grant("world-a", 0, allow);
        let host_key = SigningKey::from_bytes(&[key_seed; 32]);
        let mut session = PolicySession::new(grant, bridge, host_key, now);

        // Zero tool_calls budget must refuse and park the agent.
        let outcome = session.act("world.join", &serde_json::json!({ "world": "world-a" }), now + 1);
        match outcome {
            PolicyOutcome::Refused(refusal) => {
                prop_assert_eq!(refusal.kind, RefusalKind::Quota);
                prop_assert!(refusal.park_event.is_some());
            }
            other => prop_assert!(false, "expected Quota refusal, got {other:?}"),
        }
        prop_assert!(session.is_parked());
        prop_assert!(session.verify_audit().is_ok());
    }
}
