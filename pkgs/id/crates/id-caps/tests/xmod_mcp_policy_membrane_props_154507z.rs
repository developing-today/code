//! Cross-module property-based tests for `mcp_policy` and `membrane`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T15:45:07Z
//! - Run timestamp (America/Chicago): 2026-12-27T09:45:07-06:00
//! - Randomization seed: Gemini|2026-12-27T15:45:07Z|2026-12-27T09:45:07-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::mcp_bridge::{BridgeSession, ToolAction, v1_tool_definitions};
use id_caps::mcp_policy::{
    CapabilityCeiling, PolicyOutcome, PolicySession, Quota, RoleGrant, verify_audit_chain,
};
use id_caps::membrane::{Boundary, Membrane, MembraneError};
use id_caps::role_config::QuotaClass;
use proptest::prelude::*;
use serde_json::json;

const TEST_NOW: u64 = 1_700_000_000;

fn make_grant(tool_budget: u64, allow_world_join: bool) -> RoleGrant {
    let mut tools: BTreeSet<String> = v1_tool_definitions()
        .iter()
        .map(|d| d.name.clone())
        .collect();
    if !allow_world_join {
        tools.remove("world.join");
    }
    RoleGrant {
        agent_key: [3; 32],
        agent_label: "archivist".to_owned(),
        owner: "drew".to_owned(),
        world: "tic-tac-toe".to_owned(),
        capability_ref: "grant-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools,
            worlds: BTreeSet::from(["tic-tac-toe".to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::from(["scorekeeper".to_owned()]),
        },
        role: "archivist".to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 8,
                tool_calls: tool_budget,
                program_invocations: 1,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

proptest! {
    #[test]
    fn membrane_subtree_revocation_is_atomic_irreversible_and_isolated(
        depth in 1usize..=6usize,
        revoke_at in 0usize..=5usize,
    ) {
        let mut membrane = Membrane::new();
        let root = membrane.grant("world.enter");
        let sibling = membrane.grant("layout.self");

        let mut chain = vec![root];
        for step in 1..=depth {
            let parent = *chain.last().unwrap();
            let boundary = if step % 2 == 0 {
                Boundary::ExternalBridge
            } else {
                Boundary::Embed
            };
            let child = membrane
                .derive(parent, boundary, &format!("cap.{step}"))
                .unwrap();
            prop_assert_eq!(membrane.parent(child), Some(parent));
            prop_assert_eq!(membrane.depth(child), Some(step));
            chain.push(child);
        }

        let cut = revoke_at.min(chain.len() - 1);
        let target = chain[cut];
        let revoked = membrane.revoke(target).unwrap();
        let expected: BTreeSet<_> = chain[cut..].iter().copied().collect();
        prop_assert_eq!(revoked, expected);

        // Ancestors above `cut` and unrelated sibling remain live; cut.. are dead.
        prop_assert!(membrane.is_live(sibling));
        for h in &chain[..cut] {
            prop_assert!(membrane.is_live(*h));
            prop_assert!(membrane.check(*h).is_ok());
        }
        for h in &chain[cut..] {
            prop_assert!(!membrane.is_live(*h));
            prop_assert_eq!(membrane.check(*h), Err(MembraneError::Revoked(*h)));
        }

        // Second revoke is a no-op and derivation from a revoked handle fails closed.
        prop_assert!(membrane.revoke(target).unwrap().is_empty());
        prop_assert_eq!(
            membrane.derive(target, Boundary::Embed, "cap.new"),
            Err(MembraneError::Revoked(target))
        );
        prop_assert_eq!(
            membrane.live_count() + membrane.revoked_count(),
            membrane.len()
        );
    }

    #[test]
    fn mcp_policy_ceiling_and_membrane_revocation_keep_audit_chain_valid(
        key_byte in 1u8..=250u8,
        allow_world_join in any::<bool>(),
        revoke_bridge in any::<bool>(),
    ) {
        let mut membrane = Membrane::new();
        let root = membrane.grant("world.join");
        let bridge_handle = membrane
            .derive(root, Boundary::ExternalBridge, "mcp.session")
            .unwrap();
        if revoke_bridge {
            membrane.revoke(bridge_handle).unwrap();
        }

        let grant = make_grant(8, allow_world_join);
        let bridge = BridgeSession::start(&v1_tool_definitions()).unwrap();
        let mut session = PolicySession::new(
            grant,
            bridge,
            SigningKey::from_bytes(&[key_byte; 32]),
            TEST_NOW,
        );

        if membrane.check(bridge_handle).is_ok() {
            let outcome = session.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW);
            if allow_world_join {
                prop_assert!(matches!(
                    outcome,
                    PolicyOutcome::Executed(ToolAction::SendFrame(_))
                ));
            } else {
                prop_assert!(matches!(outcome, PolicyOutcome::Refused(_)));
            }
            prop_assert!(session.verify_audit().is_ok());
            prop_assert!(
                verify_audit_chain(session.audit_events(), &session.host_verifying_key()).is_ok()
            );
        } else {
            prop_assert!(revoke_bridge);
            prop_assert!(session.audit_events().is_empty());
            prop_assert!(session.verify_audit().is_ok());
        }
    }
}
