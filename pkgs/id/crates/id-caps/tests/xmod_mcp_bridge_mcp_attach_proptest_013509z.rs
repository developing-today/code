//! Cross-module property-based tests for `mcp_bridge` and `mcp_attach`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-27T01:35:09Z
//! - Timestamp (America/Chicago): 2026-12-26T19:35:09-06:00
//! - Randomization seed: `Gemini|2026-12-27T01:35:09Z|2026-12-26T19:35:09-06:00`
//! - Refs: #4403, #25105

use std::collections::BTreeMap;

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use proptest::prelude::*;

struct MapResolver {
    outcomes: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.outcomes
            .get(target)
            .cloned()
            .unwrap_or_else(|| McpResolution::Unresolved {
                reason: "not found".to_owned(),
            })
    }
}

fn target_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,14}"
}

fn origin_strategy() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

proptest! {
    #[test]
    fn prop_bridge_session_definition_pinning_and_join_lifecycle(
        cap_token in "[a-zA-Z0-9._-]{4,24}",
        module_hash in "[0-9a-f]{16,32}",
        mutated_ceiling in "[a-z.]{3,12}",
    ) {
        let defs = v1_tool_definitions();
        prop_assert!(!defs.is_empty());
        for forbidden in FORBIDDEN_TOOL_NAMES {
            prop_assert!(defs.iter().all(|d| d.name != forbidden));
        }

        let Ok(mut session) = BridgeSession::start(&defs) else {
            prop_assert!(false, "v1_tool_definitions must start BridgeSession");
            return Ok(());
        };
        prop_assert!(!session.is_terminated());
        prop_assert!(!session.is_joined());
        prop_assert!(session.verify_definitions(&defs).is_ok());

        // Calling screen.read before join must fail with NotJoined.
        prop_assert_eq!(
            session.tool_action("screen.read", &serde_json::json!({})),
            Err(BridgeError::NotJoined {
                tool: "screen.read",
            })
        );

        // Join with capability and optional preflight module hash succeeds.
        let join_args = serde_json::json!({
            "capability": cap_token,
            "expected_module_hash": module_hash,
        });
        let join_res = session.tool_action("world.join", &join_args);
        prop_assert!(matches!(join_res, Ok(ToolAction::SendFrame(_))));
        prop_assert!(session.is_joined());

        // Second join fails with AlreadyJoined.
        prop_assert_eq!(
            session.tool_action("world.join", &join_args),
            Err(BridgeError::AlreadyJoined)
        );

        // Leave closes the session cleanly.
        prop_assert_eq!(
            session.tool_action("world.leave", &serde_json::json!({})),
            Ok(ToolAction::Close)
        );
        prop_assert!(!session.is_joined());

        // Mutating definitions terminates the session permanently.
        let mut altered = defs.clone();
        if altered[0].ceiling != mutated_ceiling {
            altered[0].ceiling = mutated_ceiling;
            let verify_err = session.verify_definitions(&altered);
            prop_assert!(matches!(
                verify_err,
                Err(BridgeError::DefinitionChanged { .. })
            ), "expected DefinitionChanged");
            prop_assert!(session.is_terminated());
            prop_assert_eq!(
                session.tool_action("world.join", &join_args),
                Err(BridgeError::Terminated)
            );
        }
    }

    #[test]
    fn prop_mcp_attach_partition_tick_staging_and_removability(
        targets in prop::collection::btree_set(target_strategy(), 1..=8),
        origin in origin_strategy(),
        config_removable in any::<bool>(),
    ) {
        let policy = RemovabilityPolicy::default().with(AttachOrigin::Config, config_removable);
        let mut reg = McpAttachRegistry::new(policy.clone());
        prop_assert_eq!(reg.removable(origin), policy.removable(origin));
        prop_assert!(!reg.has_staged());

        let mut outcomes = BTreeMap::new();
        let target_vec: Vec<String> = targets.into_iter().collect();
        for (idx, t) in target_vec.iter().enumerate() {
            let res = match idx % 3 {
                0 => McpResolution::Mcp {
                    endpoint: format!("mcp://{t}"),
                },
                1 => McpResolution::NotMcp,
                _ => McpResolution::Unresolved {
                    reason: "missing".to_owned(),
                },
            };
            outcomes.insert(t.clone(), res);
        }
        let resolver = MapResolver { outcomes };

        let mut req_list = target_vec.clone();
        req_list.push("   ".to_owned());
        let report = reg.attach(&req_list, origin, &resolver);

        // Every input target lands in exactly one report bucket.
        let total = report.staged.len()
            + report.already_attached.len()
            + report.not_mcp.len()
            + report.unresolved.len()
            + report.invalid.len();
        prop_assert_eq!(total, req_list.len());
        prop_assert_eq!(report.invalid.len(), 1);
        prop_assert_eq!(reg.has_staged(), !report.staged.is_empty());

        let snap1 = reg.begin_tick();
        prop_assert_eq!(snap1.tick, 1);
        prop_assert_eq!(snap1.list_changed, !report.staged.is_empty());
        prop_assert_eq!(snap1.entries.len(), report.staged.len());
        for staged_name in &report.staged {
            let entry = snap1.get(staged_name);
            prop_assert!(entry.is_some());
            if let Some(att) = entry {
                prop_assert_eq!(att.origin, origin);
                let expected_endpoint = format!("mcp://{staged_name}");
                prop_assert_eq!(att.endpoint.as_str(), expected_endpoint.as_str());
            }
        }

        // Second tick with no new mutations has list_changed == false.
        let snap2 = reg.begin_tick();
        prop_assert_eq!(snap2.tick, 2);
        prop_assert!(!snap2.list_changed);

        // Detach behavior obeys RemovabilityPolicy for each staged entry.
        if let Some(first_staged) = report.staged.first() {
            let detach_res = reg.detach(first_staged);
            if policy.removable(origin) {
                prop_assert!(detach_res.is_ok());
                let snap3 = reg.begin_tick();
                prop_assert!(snap3.list_changed);
                prop_assert!(snap3.get(first_staged).is_none());
            } else {
                prop_assert!(matches!(
                    detach_res,
                    Err(McpDetachRefusal::NotRemovable { .. })
                ), "expected NotRemovable");
            }
        }
    }
}
