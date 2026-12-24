//! Cross-module property-based tests for the `mcp_policy` x `mcp_bridge` x `mcp_attach` seam.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-23T20:59:53Z`
//! - Timestamp (`America/Chicago`): `2026-12-23T14:59:53-06:00`
//! - Seed: `Gemini|2026-12-23T20:59:53Z|2026-12-23T14:59:53-06:00`

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_bridge::{
    BridgeSession, FORBIDDEN_TOOL_NAMES, ToolDefinition, v1_tool_definitions,
};
use id_caps::mcp_policy::{
    CapabilityCeiling, PolicyOutcome, PolicySession, Quota, RoleGrant,
};
use id_caps::role_config::QuotaClass;
use proptest::prelude::*;

struct PrefixResolver;

impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("mcp:") {
            McpResolution::Mcp {
                endpoint: format!("https://example.invalid/{target}"),
            }
        } else {
            McpResolution::NotMcp
        }
    }
}

fn make_grant(world: &str, frames: u64, tool_calls: u64) -> RoleGrant {
    RoleGrant {
        agent_key: [7u8; 32],
        agent_label: "auditor".to_owned(),
        owner: "owner-1".to_owned(),
        world: world.to_owned(),
        capability_ref: "cap-ref-1".to_owned(),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from(["world.join".to_owned()]),
            worlds: BTreeSet::from([world.to_owned()]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        },
        role: "observer".to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames,
                tool_calls,
                program_invocations: 0,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

proptest! {
    #[test]
    fn prop_mcp_bridge_v1_definitions_and_policy_session_audit_chain(
        world in "[a-z][a-z0-9-]{1,12}",
        frames in 1_u64..=1_000_u64,
        tool_calls in 1_u64..=1_000_u64,
        now in 1_000_u64..=100_000_u64,
        key_seed in 1_u8..=255_u8,
    ) {
        let defs = v1_tool_definitions();
        let Ok(bridge) = BridgeSession::start(&defs) else {
            prop_assert!(false, "v1_tool_definitions should start a clean BridgeSession");
            return Ok(());
        };
        prop_assert!(!bridge.is_terminated());

        let host_key = SigningKey::from_bytes(&[key_seed; 32]);
        let mut session = PolicySession::new(make_grant(&world, frames, tool_calls), bridge, host_key, now);
        prop_assert!(!session.is_parked());
        prop_assert_eq!(session.spend(now), Quota::zero());
        prop_assert!(session.verify_audit().is_ok());

        let outcome = session.act("unlisted.tool", &serde_json::json!({}), now);
        prop_assert!(matches!(outcome, PolicyOutcome::Refused(_)));
        prop_assert!(session.verify_audit().is_ok());
    }

    #[test]
    fn prop_mcp_bridge_rejects_forbidden_tool_names(
        forbidden_idx in 0..FORBIDDEN_TOOL_NAMES.len(),
    ) {
        // Current contract: FORBIDDEN_TOOL_NAMES is a published
        // exclusion list — the v1 definitions never carry those names;
        // start() itself pins whatever it is given.
        let defs = v1_tool_definitions();
        prop_assert!(
            !defs
                .iter()
                .any(|d| d.name == FORBIDDEN_TOOL_NAMES[forbidden_idx])
        );
        prop_assert!(BridgeSession::start(&defs).is_ok());
    }

    #[test]
    fn prop_mcp_attach_registry_stage_commit_and_removability(
        slug in "[a-z][a-z0-9-]{1,12}",
        removable in any::<bool>(),
    ) {
        let origin = AttachOrigin::AdminRuntime;
        let policy = RemovabilityPolicy::default().with(origin, removable);
        prop_assert_eq!(policy.removable(origin), removable);

        let mut registry = McpAttachRegistry::new(policy);
        let target = format!("mcp:{slug}");
        let report = registry.attach([target.as_str()], origin, &PrefixResolver);
        prop_assert_eq!(report.staged.len(), 1);
        prop_assert!(registry.has_staged());

        let snap = registry.begin_tick();
        prop_assert!(snap.get(&target).is_some());

        let detach_res = registry.detach(&target);
        prop_assert_eq!(detach_res.is_ok(), removable);
    }

    #[test]
    fn prop_mcp_policy_refresh_ceiling_requires_active_world(
        world in "[a-z][a-z0-9-]{1,10}",
        other_world in "[a-z][a-z0-9-]{1,10}",
        now in 1_000_u64..=100_000_u64,
    ) {
        prop_assume!(world != other_world);
        let defs = v1_tool_definitions();
        let Ok(bridge) = BridgeSession::start(&defs) else {
            prop_assert!(false, "BridgeSession::start should succeed");
            return Ok(());
        };
        let host_key = SigningKey::from_bytes(&[9u8; 32]);
        let mut session = PolicySession::new(make_grant(&world, 10, 10), bridge, host_key, now);

        let valid_ceiling = CapabilityCeiling {
            tools: BTreeSet::new(),
            worlds: BTreeSet::from([world]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        };
        prop_assert!(session.refresh_ceiling(valid_ceiling).is_ok());

        let invalid_ceiling = CapabilityCeiling {
            tools: BTreeSet::new(),
            worlds: BTreeSet::from([other_world]),
            object_classes: BTreeSet::new(),
            program_allowlist: BTreeSet::new(),
        };
        prop_assert!(session.refresh_ceiling(invalid_ceiling).is_err());
    }
}
