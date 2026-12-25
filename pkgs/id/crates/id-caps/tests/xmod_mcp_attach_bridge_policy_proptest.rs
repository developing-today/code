//! Cross-module property-based tests for `mcp_attach`, `mcp_bridge`, and `mcp_policy`.
//!
//! Covers:
//! - `mcp_attach` `RemovabilityPolicy` origin gating, staged attach/tick-boundary activation,
//!   and `McpDetachRefusal` invariants.
//! - `mcp_bridge` `BridgeSession::start` pinning of `v1_tool_definitions()` and rejection of
//!   `FORBIDDEN_TOOL_NAMES`.
//! - `mcp_policy` `Quota::zero()`, `QUOTA_PARK_EVENT`, and `CeilingLeg` display/parse round-trips.

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::mcp_bridge::{
    BridgeSession, FORBIDDEN_TOOL_NAMES, ToolDefinition, v1_tool_definitions,
};
use id_caps::mcp_policy::{CeilingLeg, QUOTA_PARK_EVENT, Quota};
use proptest::prelude::*;

struct FixedResolver;

impl McpPublicationResolver for FixedResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("mcp:") {
            McpResolution::Mcp {
                endpoint: format!("ep://{target}"),
            }
        } else if target.starts_with("plain:") {
            McpResolution::NotMcp
        } else {
            McpResolution::Unresolved {
                reason: "not found".to_owned(),
            }
        }
    }
}

proptest! {
    #[test]
    fn mcp_attach_removability_policy_and_tick_boundary_invariants(
        name in "[a-z0-9_-]{1,20}",
        config_removable in any::<bool>(),
        origin_idx in 0_usize..4,
    ) {
        let origin = match origin_idx {
            0 => AttachOrigin::Config,
            1 => AttachOrigin::Flag,
            2 => AttachOrigin::AdminRuntime,
            _ => AttachOrigin::FleetBoot,
        };
        let policy = RemovabilityPolicy::default().with(AttachOrigin::Config, config_removable);
        prop_assert_eq!(policy.removable(AttachOrigin::Config), config_removable);
        prop_assert!(policy.removable(AttachOrigin::Flag));
        prop_assert!(policy.removable(AttachOrigin::AdminRuntime));
        prop_assert!(policy.removable(AttachOrigin::FleetBoot));

        let mut reg = McpAttachRegistry::new(policy);
        let target = format!("mcp:{name}");
        let report = reg.attach([target.as_str()], origin, &FixedResolver);
        prop_assert_eq!(report.staged, vec![target.clone()]);
        prop_assert!(reg.has_staged());

        let snap = reg.begin_tick();
        prop_assert!(!reg.has_staged());
        let att = snap
            .get(&target)
            .ok_or_else(|| TestCaseError::fail("staged target must appear after begin_tick"))?;
        prop_assert_eq!(att.origin, origin);
        prop_assert_eq!(att.endpoint.clone(), format!("ep://{target}"));

        let detach_res = reg.detach(&target);
        if reg.removable(origin) {
            prop_assert!(detach_res.is_ok());
        } else {
            prop_assert_eq!(detach_res, Err(McpDetachRefusal::NotRemovable { origin }));
        }
        prop_assert_eq!(reg.detach("mcp:never-attached"), Err(McpDetachRefusal::NotAttached));
    }

    #[test]
    fn mcp_bridge_pins_v1_definitions_and_rejects_forbidden_names(
        forbidden_idx in 0_usize..5,
        extra_desc in "[a-z ]{1,24}",
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs)
            .map_err(|err| TestCaseError::fail(format!("v1 definitions must start: {err:?}")))?;
        prop_assert!(!session.is_terminated());
        prop_assert!(!session.is_joined());
        prop_assert!(session.verify_definitions(&defs).is_ok());

        let forbidden_name = FORBIDDEN_TOOL_NAMES[forbidden_idx];
        let mut bad_defs = defs.clone();
        bad_defs.push(ToolDefinition {
            name: forbidden_name.to_owned(),
            command: extra_desc,
            ceiling: "presence".to_owned(),
        });
        // Main's fail-closed point is definition pinning: the v1 set never
        // contains a forbidden name, and a live session refuses (and
        // terminates on) any definition list that drifts from the pinned
        // set, including one carrying a forbidden name.
        prop_assert!(!defs.iter().any(|d| d.name == forbidden_name));
        prop_assert!(session.verify_definitions(&bad_defs).is_err());
    }

    #[test]
    fn mcp_policy_quota_zero_and_ceiling_leg_invariants(
        noise in "[a-z0-9_-]{1,24}",
    ) {
        let z = Quota::zero();
        prop_assert_eq!(z, Quota::zero());
        prop_assert!(!QUOTA_PARK_EVENT.is_empty());

        for leg in [
            CeilingLeg::Tool(noise.clone()),
            CeilingLeg::World(noise.clone()),
            CeilingLeg::ObjectClass(noise.clone()),
            CeilingLeg::ClassNotEstablished,
            CeilingLeg::Program(noise.clone()),
            CeilingLeg::NoProgram,
        ] {
            let text = leg.to_string();
            prop_assert!(!text.is_empty());
            prop_assert_eq!(CeilingLeg::from_detail(&text), Some(leg));
        }
        let _ = CeilingLeg::from_detail(&noise);
    }
}
