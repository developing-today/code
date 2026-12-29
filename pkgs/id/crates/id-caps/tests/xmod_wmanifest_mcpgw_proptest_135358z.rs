//! Cross-module property-based tests for `world_manifest` x `mcp_gateway`.
//!
//! Covers:
//! - `WorldManifest` TOML round-trips, `plan` / `apply` convergence and idempotence,
//!   atomic rollback on failing multi-step plans, `check_schedule_horizon` boundary checks,
//!   and `fold_reported_ceiling` normalization.
//! - `mcp_gateway::alias_for` length, alphabet, and fallback invariants on arbitrary UTF-8.
//! - `McpGateway` x `McpAttachRegistry` tick-boundary staging, sorted merged tool routing,
//!   `notifications/tools/list_changed` gating on `notifications/initialized`,
//!   `Config`-origin non-removability, and JSON-RPC error codes (`-32700`, `-32601`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS,
    alias_for,
};
use id_caps::role_config::{ROLE_CONFIG_SCHEMA_VERSION, starter_roles};
use id_caps::world_caps::{MAX_SCHEDULE_HORIZON_MS, default_ceiling_names};
use id_caps::world_limits::WorldExecutionProfile;
use id_caps::world_manifest::{
    ApplyStep, RoleConfigSection, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, parse, plan, round_trip,
};
use proptest::prelude::*;
use serde_json::{Value, json};

const VALID_CAPS: &[&str] = &[
    "time.now",
    "time.tick",
    "random.u64",
    "players",
    "chat.say",
    "records.read",
    "schedule.at",
    "world.info",
];

struct StaticResolver {
    map: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.map
            .get(target)
            .cloned()
            .unwrap_or(McpResolution::NotMcp)
    }
}

struct StaticClient {
    tools: BTreeMap<String, Vec<Value>>,
}

impl McpEndpointClient for StaticClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(self.tools.get(endpoint).cloned().unwrap_or_default())
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Ok(json!({
            "endpoint": endpoint,
            "tool": tool,
            "arguments": arguments,
        }))
    }
}

proptest! {
    #[test]
    fn prop_world_manifest_round_trip_and_plan_apply_converges(
        hash in "[0-9a-f]{8,32}",
        seed in any::<u64>(),
        grants in proptest::collection::btree_set(
            proptest::sample::select(VALID_CAPS).prop_map(str::to_owned),
            0..=5,
        ),
        sched_id in "[a-z][a-z0-9_-]{1,12}",
        fire_at in 1u64..=10_000_000u64,
        include_roles in any::<bool>(),
    ) {
        let mut schedules = BTreeMap::new();
        schedules.insert(sched_id, fire_at);

        let manifest = WorldManifest {
            module_hash: Some(hash),
            module_source: None,
            seed: Some(seed),
            grants: Some(grants.into_iter().collect()),
            ceiling: Some(vec!["time.now".to_owned(), "chat.say".to_owned()]),
            profile: WorldExecutionProfile::default(),
            presentation: None,
            schedules: Some(schedules),
            role_config: if include_roles {
                Some(RoleConfigSection {
                    schema_version: ROLE_CONFIG_SCHEMA_VERSION,
                    roles: starter_roles(),
                })
            } else {
                None
            },
            level: None,
        };

        let rt = round_trip(&manifest).expect("manifest TOML round-trip");
        prop_assert_eq!(&rt, &manifest);

        let mut state = WorldState::default();
        let steps1 = plan(&manifest, &state);
        prop_assert!(!steps1.is_empty());
        let changed = apply(&steps1, &mut state).expect("apply valid plan");
        prop_assert!(changed > 0);

        // Convergence & idempotence: re-planning after apply produces zero drift.
        let steps2 = plan(&manifest, &state);
        prop_assert!(steps2.is_empty());
        prop_assert_eq!(diff(&manifest, &state), "no drift");
    }

    #[test]
    fn prop_world_manifest_apply_is_atomic_and_horizon_enforced(
        valid_hash in "[0-9a-f]{16}",
        seed in any::<u64>(),
        now_ms in 0u64..=(u64::MAX - MAX_SCHEDULE_HORIZON_MS - 10),
    ) {
        let mut state = WorldState::default();
        let snapshot = state.clone();

        // First step is valid, second step has at_ms == 0 (invalid): state must stay untouched.
        let failing_plan = vec![
            ApplyStep::InstallModule {
                hash: Some(valid_hash),
                source: None,
                seed,
            },
            ApplyStep::ScheduleAt {
                id: "bad-zero".to_owned(),
                at_ms: 0,
            },
        ];
        prop_assert!(apply(&failing_plan, &mut state).is_err());
        prop_assert_eq!(state, snapshot);

        // Horizon boundary: exact horizon passes, horizon + 1 fails.
        let horizon = now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS);
        let at_limit = vec![ApplyStep::ScheduleAt {
            id: "on-time".to_owned(),
            at_ms: horizon,
        }];
        prop_assert!(check_schedule_horizon(&at_limit, now_ms).is_ok());

        let past_limit = vec![ApplyStep::ScheduleAt {
            id: "too-late".to_owned(),
            at_ms: horizon + 1,
        }];
        prop_assert!(check_schedule_horizon(&past_limit, now_ms).is_err());
    }

    #[test]
    fn prop_mcp_gateway_alias_for_invariants(target in "\\PC{0,64}") {
        let alias = alias_for(&target);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
        prop_assert!(!alias.trim_matches('_').is_empty());
    }

    #[test]
    fn prop_mcp_gateway_tick_staging_and_protocol_negotiation(
        seg in "[a-z][a-z0-9]{2,10}",
        tool_name in "[a-z][a-z0-9_]{2,10}",
        proto_idx in 0usize..PROTOCOL_VERSIONS.len(),
    ) {
        let target = format!("worlds/{seg}");
        let endpoint = format!("ep://{seg}");
        let mut res_map = BTreeMap::new();
        res_map.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: endpoint.clone(),
            },
        );
        let mut tool_map = BTreeMap::new();
        tool_map.insert(
            endpoint.clone(),
            vec![json!({ "name": tool_name, "description": "prop tool" })],
        );

        let registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let mut gw = McpGateway::new(
            registry,
            Box::new(StaticResolver { map: res_map }),
            Box::new(StaticClient { tools: tool_map }),
            true,
        );

        // Initialize with a supported protocol version.
        let asked_ver = PROTOCOL_VERSIONS[proto_idx];
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": asked_ver }
        });
        let init_resp = gw.handle_line(&init_req.to_string()).expect("initialize response");
        prop_assert_eq!(init_resp["result"]["protocolVersion"].as_str(), Some(asked_ver));

        // Stage attach via admin tool; route must NOT exist before tick().
        let attach_req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": ATTACH_TOOL,
                "arguments": { "targets": [target] }
            }
        });
        let attach_resp = gw.handle_line(&attach_req.to_string()).expect("attach response");
        prop_assert_eq!(attach_resp["result"]["isError"].as_bool(), Some(false));

        let merged_name = format!("{}_{tool_name}", alias_for(&target));
        prop_assert!(gw.route(&merged_name).is_none());

        // Before notifications/initialized, take_notification() returns None even after tick().
        prop_assert!(gw.tick());
        prop_assert!(gw.route(&merged_name).is_some());
        prop_assert!(gw.take_notification().is_none());

        // After notifications/initialized, exactly one list_changed notification is emitted.
        let notif_in = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        prop_assert!(gw.handle_line(&notif_in.to_string()).is_none());
        let emitted = gw.take_notification().expect("queued list_changed");
        prop_assert_eq!(emitted["method"].as_str(), Some("notifications/tools/list_changed"));
        prop_assert!(gw.take_notification().is_none());
    }
}

#[test]
fn fold_reported_ceiling_and_config_non_removability_and_rpc_errors() {
    let defaults: Vec<String> = default_ceiling_names().into_iter().rev().collect();
    assert_eq!(fold_reported_ceiling(defaults), None);
    assert!(parse("unknown_top_level_key = 1\n").is_err());

    let mut res_map = BTreeMap::new();
    res_map.insert(
        "worlds/pinned".to_owned(),
        McpResolution::Mcp {
            endpoint: "ep://pinned".to_owned(),
        },
    );
    let resolver = StaticResolver { map: res_map };
    let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
    let _ = registry.attach(["worlds/pinned"], AttachOrigin::Config, &resolver);

    let mut gw = McpGateway::new(
        registry,
        Box::new(resolver),
        Box::new(StaticClient {
            tools: BTreeMap::new(),
        }),
        true,
    );

    // Config-origin entry cannot be detached at runtime under default RemovabilityPolicy.
    let detach_req = json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/call",
        "params": {
            "name": DETACH_TOOL,
            "arguments": { "target": "worlds/pinned" }
        }
    });
    let detach_resp = gw
        .handle_line(&detach_req.to_string())
        .expect("detach response");
    assert_eq!(detach_resp["result"]["isError"].as_bool(), Some(true));

    // Malformed JSON -> -32700; unknown method -> -32601.
    let parse_err = gw.handle_line("{not-json").expect("parse error");
    assert_eq!(parse_err["error"]["code"].as_i64(), Some(-32700));
    let method_err = gw
        .handle_line(&json!({"jsonrpc": "2.0", "id": 11, "method": "no/such"}).to_string())
        .expect("method error");
    assert_eq!(method_err["error"]["code"].as_i64(), Some(-32601));
}
