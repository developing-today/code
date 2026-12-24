#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property tests spanning `mcp_gateway`, `world_caps::catalog`,
//! and `world_caps::client`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{McpEndpointClient, McpGateway, McpUpstreamError, alias_for};
use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME,
    CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY,
    ProviderSide,
};
use proptest::prelude::*;
use serde_json::{Value, json};

struct StaticResolver {
    endpoints: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.endpoints
            .get(target)
            .cloned()
            .unwrap_or(McpResolution::NotMcp)
    }
}

struct RecordingClient {
    tools: BTreeMap<String, Vec<Value>>,
    calls: Arc<Mutex<Vec<(String, String, Value)>>>,
}

impl McpEndpointClient for RecordingClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        self.tools
            .get(endpoint)
            .cloned()
            .ok_or_else(|| format!("missing endpoint: {endpoint}"))
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        self.calls
            .lock()
            .unwrap()
            .push((endpoint.to_owned(), tool.to_owned(), arguments.clone()));
        Ok(json!({ "endpoint": endpoint, "tool": tool, "args": arguments }))
    }
}

#[test]
fn catalog_and_client_provider_side_contract_holds_globally() {
    let mut seen = BTreeSet::new();
    let default_ceiling = PROVIDER_REGISTRY.default_ceiling_names();

    for entry in CATALOG_ENTRIES {
        assert!(
            seen.insert(entry.name),
            "duplicate provider manifest in CATALOG_ENTRIES: {}",
            entry.name
        );
        assert_eq!(
            entry.side_contract_violation(),
            None,
            "provider {} violated side contract",
            entry.name
        );
    }

    // Host production entries stay outside `client.` namespace.
    for entry in PRODUCTION_CATALOG_ENTRIES {
        assert_eq!(entry.side, ProviderSide::Host);
        assert!(!entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
    }

    // Client entries live under `client.`, are excluded from default ceilings,
    // and never appear in the legacy host CATALOG slice.
    let legacy_host_names: BTreeSet<&str> = CATALOG.iter().copied().collect();
    for entry in CLIENT_CATALOG_ENTRIES {
        assert_eq!(entry.side, ProviderSide::Client);
        assert!(entry.name.starts_with(CLIENT_PROVIDER_NAMESPACE));
        assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        assert!(!default_ceiling.contains(entry.name));
        assert!(!legacy_host_names.contains(entry.name));
        assert_eq!(PROVIDER_REGISTRY.get(entry.name), Some(entry));
    }
    assert!(PROVIDER_REGISTRY.get(CLIENT_FILE_READ_NAME).is_some());
    assert!(PROVIDER_REGISTRY.get(CLIENT_NOTIFY_NAME).is_some());
}

proptest! {
    #[test]
    fn alias_for_produces_bounded_sanitized_idempotent_identifiers(
        raw in ".*{0,80}"
    ) {
        let alias = alias_for(&raw);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(
            alias
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        );
        prop_assert!(alias.chars().any(|c| c != '_'));
        prop_assert_eq!(alias_for(&alias), alias);
    }

    #[test]
    fn gateway_routes_catalog_named_tools_deterministically_and_forwards_exact_args(
        target_suffix in "[a-z][a-z0-9]{2,10}",
        cap_indices in proptest::collection::btree_set(0usize..CATALOG_ENTRIES.len(), 1..=5),
        payload_num in any::<u64>(),
    ) {
        let target = format!("ns/{target_suffix}");
        let endpoint = format!("mcp://{target_suffix}");
        let tool_names: Vec<&'static str> = cap_indices
            .into_iter()
            .map(|i| CATALOG_ENTRIES[i].name)
            .collect();

        let mut endpoints = BTreeMap::new();
        endpoints.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: endpoint.clone(),
            },
        );
        let resolver = StaticResolver {
            endpoints: endpoints.clone(),
        };

        let mut tools = BTreeMap::new();
        tools.insert(
            endpoint.clone(),
            tool_names
                .iter()
                .map(|name| json!({ "name": name, "description": "catalog tool" }))
                .collect(),
        );
        let calls = Arc::new(Mutex::new(Vec::new()));
        let client = RecordingClient {
            tools,
            calls: Arc::clone(&calls),
        };

        let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let report = registry.attach([target.as_str()], AttachOrigin::AdminRuntime, &resolver);
        prop_assert_eq!(report.staged, vec![target.clone()]);

        let mut gateway = McpGateway::new(
            registry,
            Box::new(StaticResolver { endpoints }),
            Box::new(client),
            false,
        );

        let expected_alias = alias_for(&target);
        let tick = gateway.snapshot().tick;

        for original in &tool_names {
            let merged = format!("{expected_alias}__{original}");
            let route = gateway.route(&merged).expect("attached tool must route");
            prop_assert_eq!(route.tick, tick);
            prop_assert_eq!(&route.target, &target);
            prop_assert_eq!(&route.endpoint, &endpoint);
            prop_assert_eq!(&route.original, original);

            let args = json!({ "n": payload_num, "cap": original });
            let out = gateway.call_route(&route, args.clone()).unwrap();
            prop_assert_eq!(out["tool"].clone(), json!(original));
            prop_assert_eq!(out["args"].clone(), args);
        }

        // Detach removes routes on the next tick and emits one list_changed once initialized.
        let _ = gateway.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        gateway.registry_mut().detach(&target).unwrap();
        prop_assert!(gateway.tick());
        let notif = gateway.take_notification();
        prop_assert!(notif.is_some());
        prop_assert!(gateway.take_notification().is_none());

        for original in &tool_names {
            let merged = format!("{expected_alias}__{original}");
            prop_assert!(gateway.route(&merged).is_none());
        }
    }

    #[test]
    fn config_origin_attachments_resist_runtime_detach_under_default_policy(
        target_suffix in "[a-z][a-z0-9]{2,10}",
    ) {
        let target = format!("cfg/{target_suffix}");
        let endpoint = format!("mcp://cfg-{target_suffix}");
        let mut endpoints = BTreeMap::new();
        endpoints.insert(
            target.clone(),
            McpResolution::Mcp {
                endpoint: endpoint.clone(),
            },
        );
        let resolver = StaticResolver {
            endpoints: endpoints.clone(),
        };
        let mut tools = BTreeMap::new();
        tools.insert(
            endpoint,
            vec![json!({ "name": CLIENT_FILE_READ_NAME, "description": "client read" })],
        );
        let client = RecordingClient {
            tools,
            calls: Arc::new(Mutex::new(Vec::new())),
        };

        let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let report = registry.attach([target.as_str()], AttachOrigin::Config, &resolver);
        prop_assert_eq!(report.staged.len(), 1);

        let mut gateway = McpGateway::new(
            registry,
            Box::new(StaticResolver { endpoints }),
            Box::new(client),
            false,
        );
        prop_assert!(gateway.registry_mut().detach(&target).is_err());
        let merged = format!("{}__{}", alias_for(&target), CLIENT_FILE_READ_NAME);
        prop_assert!(gateway.route(&merged).is_some());
    }
}
