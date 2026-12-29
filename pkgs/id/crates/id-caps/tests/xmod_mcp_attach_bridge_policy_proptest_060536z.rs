//! Cross-module property-based tests for `mcp_attach` × `mcp_bridge` × `mcp_policy`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T06:05:36Z
//! - Run America/Chicago: 2026-12-24T00:05:36-06:00
//! - Seed: Gemini|2026-12-24T06:05:36Z|2026-12-24T00:05:36-06:00

use id_caps::mcp_attach::{AttachOrigin, McpAttachRegistry, RemovabilityPolicy};
use id_caps::mcp_bridge::{BridgeSession, FORBIDDEN_TOOL_NAMES, v1_tool_definitions};
use id_caps::mcp_policy::{QUOTA_PARK_EVENT, Quota};
use proptest::prelude::*;

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

proptest! {
    #[test]
    fn removability_policy_with_updates_only_target_origin(
        origin in arb_origin(),
        flag in any::<bool>(),
        probe in arb_origin(),
    ) {
        let default_policy = RemovabilityPolicy::default();
        let updated = default_policy.clone().with(origin, flag);
        if probe == origin {
            prop_assert_eq!(updated.removable(probe), flag);
        } else {
            prop_assert_eq!(updated.removable(probe), default_policy.removable(probe));
        }
        // Display matches as_str().
        prop_assert_eq!(format!("{origin}"), origin.as_str());
    }

    #[test]
    fn bridge_session_pins_definition_hash_deterministically_and_starts_unjoined(
        extra_calls in 0usize..4,
    ) {
        let defs = v1_tool_definitions();
        let s1 = BridgeSession::start(&defs);
        let s2 = BridgeSession::start(&defs);
        prop_assert!(s1.is_ok());
        prop_assert!(s2.is_ok());
        if let (Ok(mut a), Ok(b)) = (s1, s2) {
            prop_assert_eq!(a.pinned_definition_hash(), b.pinned_definition_hash());
            prop_assert!(!a.is_terminated());
            prop_assert!(!a.is_joined());
            prop_assert!(!a.is_subscribed());
            prop_assert_eq!(a.view_revision(), 0);
            for _ in 0..extra_calls {
                prop_assert!(a.verify_definitions(&defs).is_ok());
            }
        }
    }
}

#[test]
fn mcp_attach_bridge_and_policy_defaults_are_consistent() {
    let policy = RemovabilityPolicy::default();
    assert!(!policy.removable(AttachOrigin::Config));
    assert!(policy.removable(AttachOrigin::Flag));
    assert!(policy.removable(AttachOrigin::AdminRuntime));
    assert!(policy.removable(AttachOrigin::FleetBoot));

    let _registry = McpAttachRegistry::new(policy);

    let defs = v1_tool_definitions();
    assert!(!defs.is_empty());
    for def in &defs {
        assert!(!FORBIDDEN_TOOL_NAMES.contains(&def.name.as_str()));
    }

    let zero = Quota::zero();
    assert_eq!(zero, Quota::zero());
    assert!(!QUOTA_PARK_EVENT.is_empty());
}
