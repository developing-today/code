//! Cross-module property-based tests for [`id_caps::mcp_bridge`] and
//! [`id_caps::mcp_attach`].
//!
//! Verifies tick-boundary attach/detach visibility, per-origin removability
//! enforcement, pinned v1 tool-definition hash drift termination, and the
//! join/observe/screen-read/leave bridge session lifecycle.

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::mcp_bridge::{BridgeError, BridgeSession, ToolAction, v1_tool_definitions};
use proptest::prelude::*;
use serde_json::json;

struct MapResolver {
    prefix: String,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("notmcp/") {
            McpResolution::NotMcp
        } else if target.starts_with("missing/") {
            McpResolution::Unresolved {
                reason: "not found".to_owned(),
            }
        } else {
            McpResolution::Mcp {
                endpoint: format!("{}/{target}", self.prefix),
            }
        }
    }
}

fn origin_strategy() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn target_name_strategy() -> impl Strategy<Value = String> {
    "ns/[a-z][a-z0-9_-]{0,12}"
}

proptest! {
    #[test]
    fn attach_detach_respects_tick_boundaries_and_removability_policy(
        origin in origin_strategy(),
        removable in any::<bool>(),
        target in target_name_strategy(),
    ) {
        let policy = RemovabilityPolicy::default().with(origin, removable);
        let mut registry = McpAttachRegistry::new(policy);
        let resolver = MapResolver {
            prefix: "mcp://world".to_owned(),
        };

        let report = registry.attach([target.as_str()], origin, &resolver);
        prop_assert_eq!(report.staged, vec![target.clone()]);
        prop_assert!(registry.has_staged());

        // Visible only after begin_tick.
        let snap1 = registry.begin_tick();
        prop_assert!(snap1.list_changed);
        prop_assert_eq!(snap1.tick, 1);
        prop_assert!(snap1.get(&target).is_some());
        prop_assert!(!registry.has_staged());

        // Idle tick emits list_changed == false.
        let snap2 = registry.begin_tick();
        prop_assert!(!snap2.list_changed);
        prop_assert_eq!(snap2.tick, 2);

        // Detach enforces RemovabilityPolicy for the attachment's origin.
        let detach_res = registry.detach(&target);
        if removable {
            prop_assert_eq!(detach_res, Ok(()));
            let snap3 = registry.begin_tick();
            prop_assert!(snap3.list_changed);
            prop_assert!(snap3.get(&target).is_none());
        } else {
            prop_assert_eq!(
                detach_res,
                Err(McpDetachRefusal::NotRemovable { origin })
            );
            let snap3 = registry.begin_tick();
            prop_assert!(!snap3.list_changed);
            prop_assert!(snap3.get(&target).is_some());
        }
    }

    #[test]
    fn pinned_bridge_terminates_on_definition_drift(
        target in target_name_strategy(),
        suffix in "[a-z0-9]{1,8}",
    ) {
        let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let resolver = MapResolver {
            prefix: "mcp://bridge".to_owned(),
        };
        let _ = registry.attach([target.as_str()], AttachOrigin::Flag, &resolver);
        let snap = registry.begin_tick();
        prop_assert!(snap.get(&target).is_some());

        let defs = v1_tool_definitions();
        let session_res = BridgeSession::start(&defs);
        prop_assert!(session_res.is_ok());
        if let Ok(mut session) = session_res {
            prop_assert!(!session.is_terminated());
            prop_assert!(session.verify_definitions(&defs).is_ok());

            let mut drifted = defs;
            if let Some(first) = drifted.first_mut() {
                first.ceiling.push_str(&suffix);
            }

            let drift_err = session.verify_definitions(&drifted);
            prop_assert!(
                matches!(
                    drift_err,
                    Err(BridgeError::DefinitionChanged { .. })
                ),
                "expected DefinitionChanged"
            );
            prop_assert!(session.is_terminated());

            let post_term = session.tool_action(
                "world.join",
                &json!({ "capability": "cap-token" }),
            );
            prop_assert_eq!(post_term, Err(BridgeError::Terminated));
        }
    }

    #[test]
    fn bridge_session_join_observe_read_and_leave_lifecycle(
        cap_token in "[a-z0-9_-]{4,16}",
        screen_body in "[a-zA-Z0-9 ]{1,32}",
        rev in 1u64..=10_000u64,
    ) {
        let defs = v1_tool_definitions();
        let session_res = BridgeSession::start(&defs);
        prop_assert!(session_res.is_ok());
        if let Ok(mut session) = session_res {
            // Non-join tools fail closed before joining.
            let pre_read = session.tool_action("screen.read", &json!({}));
            prop_assert_eq!(
                pre_read,
                Err(BridgeError::NotJoined {
                    tool: "screen.read"
                })
            );

            let join_res = session.tool_action(
                "world.join",
                &json!({ "capability": cap_token }),
            );
            prop_assert!(matches!(join_res, Ok(ToolAction::SendFrame(_))));
            prop_assert!(session.is_joined());

            let dup_join = session.tool_action(
                "world.join",
                &json!({ "capability": "second" }),
            );
            prop_assert_eq!(dup_join, Err(BridgeError::AlreadyJoined));

            session.observe_frame(&json!({
                "type": "view",
                "view_revision": rev,
                "data": screen_body,
            }));
            prop_assert_eq!(session.view_revision(), rev);
            prop_assert_eq!(session.screen_text(), Some(screen_body.as_str()));

            session.observe_frame(&json!({
                "type": "semantic_diff",
                "view_revision": rev.saturating_add(1),
                "changes": [{
                    "kind": "object_changed",
                    "entity_ref": "obj-1",
                    "value": 42
                }]
            }));
            prop_assert_eq!(session.pending_changes().len(), 1);

            let read_out = session.screen_read();
            prop_assert!(read_out.contains(&screen_body));
            prop_assert!(session.pending_changes().is_empty());

            let leave_res = session.tool_action("world.leave", &json!({}));
            prop_assert_eq!(leave_res, Ok(ToolAction::Close));
            prop_assert!(!session.is_joined());
            prop_assert!(!session.is_subscribed());
        }
    }
}
