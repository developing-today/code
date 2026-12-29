//! Property-based tests covering `fuel_budget`, `world_caps::client`, and
//! `mcp_gateway` invariants plus a cross-module capability/fuel/MCP bridge.
//!
//! Producer Run 128 (`145514z`), base `cbb038a86035ccda7227e40c4f7b0c291c1eaf05`.
//! Refs #20785, Refs #4403.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpResolution, RemovabilityPolicy,
};
use id_caps::mcp_gateway::{
    ATTACH_TOOL, DETACH_TOOL, McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS,
    STATUS_TOOL, alias_for,
};
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_MANIFEST, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_MANIFEST, CLIENT_NOTIFY_NAME, DefaultCeiling, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, PROVIDER_REGISTRY, ProviderBound, ProviderKind, ProviderSide,
    RequiredScope, catalog_names, default_ceiling_names, is_known, validate_ceiling_names,
    validate_grant_names,
};
use proptest::prelude::*;
use serde_json::{Value, json};

#[derive(Clone, Debug)]
struct StaticResolver {
    endpoints: BTreeMap<String, String>,
}

impl McpPublicationResolver for StaticResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        match self.endpoints.get(target) {
            Some(endpoint) => McpResolution::Mcp {
                endpoint: endpoint.clone(),
            },
            None => McpResolution::NotMcp,
        }
    }
}

#[derive(Clone, Debug)]
struct StaticEndpointClient {
    tools_by_endpoint: BTreeMap<String, Vec<Value>>,
    echo_prefix: String,
}

impl McpEndpointClient for StaticEndpointClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        self.tools_by_endpoint
            .get(endpoint)
            .cloned()
            .ok_or_else(|| format!("unknown endpoint: {endpoint}"))
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        if !self.tools_by_endpoint.contains_key(endpoint) {
            return Err(McpUpstreamError::Transport(format!(
                "missing endpoint: {endpoint}"
            )));
        }
        Ok(json!({
            "prefix": self.echo_prefix,
            "endpoint": endpoint,
            "tool": tool,
            "args": arguments,
        }))
    }
}

fn make_effect_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn make_root_grant(
    grant_id: &str,
    payer: &str,
    executor: Option<&str>,
    effects: &[&str],
    expires_at_ms: u64,
) -> BudgetGrant {
    BudgetGrant {
        grant_id: grant_id.to_owned(),
        parent: None,
        payer: payer.to_owned(),
        executor: executor.map(str::to_owned),
        effect_classes: make_effect_set(effects),
        expires_at_ms,
        revoked: false,
    }
}

fn make_quote(
    quote_id: &str,
    payer: &str,
    executor: &str,
    effects: &[&str],
    max_guest_units: u64,
    max_host_units: u64,
    trap_guest_charge: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: String::from("sha256:app-digest-r128"),
        executor: executor.to_owned(),
        payer: payer.to_owned(),
        effect_classes: make_effect_set(effects),
        max_guest_units,
        max_host_units,
        trap_guest_charge,
        schedule_version: 1,
        expires_at_ms,
    }
}

proptest! {
    #[test]
    fn prop_fuel_budget_reserve_settle_conservation_and_idempotency(
        grant_amount in 1_000u64..1_000_000u64,
        max_guest in 1u64..400u64,
        max_host in 0u64..400u64,
        trap_ratio in 0u64..=100u64,
        measured_guest_ratio in 0u64..=100u64,
        measured_host_ratio in 0u64..=100u64,
        outcome_idx in 0u8..3u8,
        now_ms in 1_000u64..100_000u64,
    ) {
        let trap_guest_charge = (max_guest * trap_ratio) / 100;
        let measured_guest = (max_guest * measured_guest_ratio) / 100;
        let measured_host = (max_host * measured_host_ratio) / 100;
        let outcome = match outcome_idx {
            0 => ExecutionOutcome::Succeeded,
            1 => ExecutionOutcome::Trapped,
            _ => ExecutionOutcome::NotStarted,
        };

        let mut ledger = FuelLedger::new();
        let grant = make_root_grant(
            "g-root",
            "payer-a",
            Some("exec-1"),
            &["net.fetch", "kv.write"],
            now_ms.saturating_add(10_000),
        );
        prop_assert_eq!(ledger.issue(grant.clone(), grant_amount), Ok(()));
        prop_assert_eq!(
            ledger.issue(grant, grant_amount),
            Err(BudgetRefusal::DuplicateGrant(String::from("g-root")))
        );

        let mut bad_root = make_root_grant(
            "g-bad-root",
            "payer-a",
            Some("exec-1"),
            &["net.fetch"],
            now_ms.saturating_add(10_000),
        );
        bad_root.parent = Some(String::from("g-root"));
        prop_assert_eq!(ledger.issue(bad_root, 10), Err(BudgetRefusal::Widening));

        let quote = make_quote(
            "q-1",
            "payer-a",
            "exec-1",
            &["net.fetch"],
            max_guest,
            max_host,
            trap_guest_charge,
            now_ms.saturating_add(5_000),
        );

        prop_assert_eq!(ledger.reserve("inv-1", "g-root", &quote, now_ms), Ok(()));
        prop_assert!(ledger.has_open_reservation("inv-1"));
        prop_assert_eq!(ledger.open_reservation_count(), 1);

        // Idempotent reserve with identical parameters succeeds without double-reserving.
        prop_assert_eq!(ledger.reserve("inv-1", "g-root", &quote, now_ms), Ok(()));
        let reserved_total = max_guest + max_host;
        let bal_after_reserve = ledger.balance("g-root");
        prop_assert!(bal_after_reserve.is_some());
        if let Some(bal) = bal_after_reserve {
            prop_assert_eq!(bal.reserved, reserved_total);
            prop_assert_eq!(bal.available, grant_amount - reserved_total);
            prop_assert_eq!(bal.consumed, 0);
            prop_assert_eq!(bal.total(), u128::from(grant_amount));
        }

        // Reusing invocation_id with a different quote must be refused with Conflict.
        let mut alt_quote = quote.clone();
        alt_quote.quote_id = String::from("q-conflict");
        prop_assert_eq!(
            ledger.reserve("inv-1", "g-root", &alt_quote, now_ms),
            Err(BudgetRefusal::Conflict(String::from("inv-1")))
        );

        // OverReserve refusal on Succeeded must not mutate ledger balances.
        let over_measurement = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: max_guest + 1,
            host_units: measured_host,
            effect_receipts: vec![String::from("rcpt-over")],
        };
        prop_assert_eq!(
            ledger.settle("inv-1", &over_measurement),
            Err(BudgetRefusal::OverReserve)
        );
        prop_assert!(ledger.has_open_reservation("inv-1"));

        let measurement = Measurement {
            outcome,
            guest_units: measured_guest,
            host_units: measured_host,
            effect_receipts: vec![String::from("rcpt-1")],
        };
        let settle_res = ledger.settle("inv-1", &measurement);
        prop_assert!(settle_res.is_ok());
        if let Ok(receipt) = settle_res {
            let (exp_guest, exp_host) = match outcome {
                ExecutionOutcome::Succeeded => (measured_guest, measured_host),
                ExecutionOutcome::Trapped => (trap_guest_charge, measured_host),
                ExecutionOutcome::NotStarted => (0, 0),
            };
            prop_assert_eq!(receipt.debited_guest, exp_guest);
            prop_assert_eq!(receipt.debited_host, exp_host);
            prop_assert_eq!(receipt.reserved_total(), u128::from(reserved_total));
            prop_assert_eq!(
                receipt.debited_total() + u128::from(receipt.released),
                receipt.reserved_total()
            );

            // Idempotent settle returns the exact committed receipt.
            prop_assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt.clone()));
            prop_assert_eq!(ledger.receipt("inv-1"), Some(&receipt));

            // Conflicting settle on an already-settled invocation returns Conflict.
            let mut diff_measurement = measurement;
            diff_measurement.effect_receipts.push(String::from("rcpt-extra"));
            prop_assert_eq!(
                ledger.settle("inv-1", &diff_measurement),
                Err(BudgetRefusal::Conflict(String::from("inv-1")))
            );
        }

        // Strict conservation across available + reserved + consumed.
        if let Some(final_bal) = ledger.balance("g-root") {
            prop_assert_eq!(final_bal.reserved, 0);
            prop_assert_eq!(final_bal.total(), u128::from(grant_amount));
        }
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.settled_count(), 1);
    }

    #[test]
    fn prop_fuel_budget_split_narrowing_and_ancestor_revocation(
        parent_amount in 500u64..100_000u64,
        split_ratio in 1u64..=100u64,
        now_ms in 1_000u64..50_000u64,
        parent_ttl in 2_000u64..20_000u64,
        extra_ttl in 1u64..5_000u64,
    ) {
        let split_amount = ((parent_amount * split_ratio) / 100).max(1);
        let parent_expiry = now_ms + parent_ttl;

        let mut ledger = FuelLedger::new();
        let parent = make_root_grant(
            "g-parent",
            "payer-1",
            Some("exec-a"),
            &["kv.read", "kv.write"],
            parent_expiry,
        );
        prop_assert_eq!(ledger.issue(parent, parent_amount), Ok(()));

        // Widening expiry is refused.
        let wider_expiry_child = BudgetGrant {
            grant_id: String::from("g-wide-exp"),
            parent: Some(String::from("g-parent")),
            payer: String::from("payer-1"),
            executor: Some(String::from("exec-a")),
            effect_classes: make_effect_set(&["kv.read"]),
            expires_at_ms: parent_expiry + extra_ttl,
            revoked: false,
        };
        prop_assert_eq!(
            ledger.split(wider_expiry_child, split_amount, now_ms),
            Err(BudgetRefusal::Widening)
        );

        // Unauthorized effect class is refused.
        let bad_effect_child = BudgetGrant {
            grant_id: String::from("g-bad-eff"),
            parent: Some(String::from("g-parent")),
            payer: String::from("payer-1"),
            executor: Some(String::from("exec-a")),
            effect_classes: make_effect_set(&["http.fetch"]),
            expires_at_ms: parent_expiry,
            revoked: false,
        };
        prop_assert_eq!(
            ledger.split(bad_effect_child, split_amount, now_ms),
            Err(BudgetRefusal::EffectNotAllowed(String::from("http.fetch")))
        );

        // Wrong payer is refused.
        let wrong_payer_child = BudgetGrant {
            grant_id: String::from("g-wrong-payer"),
            parent: Some(String::from("g-parent")),
            payer: String::from("payer-other"),
            executor: Some(String::from("exec-a")),
            effect_classes: make_effect_set(&["kv.read"]),
            expires_at_ms: parent_expiry,
            revoked: false,
        };
        prop_assert_eq!(
            ledger.split(wrong_payer_child, split_amount, now_ms),
            Err(BudgetRefusal::WrongPayer)
        );

        // Valid narrowed split preserves aggregate units across parent and child.
        let valid_child = BudgetGrant {
            grant_id: String::from("g-child"),
            parent: Some(String::from("g-parent")),
            payer: String::from("payer-1"),
            executor: Some(String::from("exec-a")),
            effect_classes: make_effect_set(&["kv.read"]),
            expires_at_ms: parent_expiry - 1,
            revoked: false,
        };
        prop_assert_eq!(ledger.split(valid_child, split_amount, now_ms), Ok(()));
        prop_assert_eq!(ledger.grant_count(), 2);

        let p_bal = ledger.balance("g-parent");
        let c_bal = ledger.balance("g-child");
        prop_assert!(p_bal.is_some() && c_bal.is_some());
        if let (Some(pb), Some(cb)) = (p_bal, c_bal) {
            prop_assert_eq!(pb.total() + cb.total(), u128::from(parent_amount));
            prop_assert_eq!(cb.available, split_amount);
            prop_assert_eq!(pb.available, parent_amount - split_amount);
        }

        // Revoking the parent cascades to block reserves against the child.
        prop_assert_eq!(ledger.revoke("g-parent"), Ok(()));
        let child_quote = make_quote(
            "q-child",
            "payer-1",
            "exec-a",
            &["kv.read"],
            1,
            0,
            0,
            parent_expiry - 1,
        );
        prop_assert_eq!(
            ledger.reserve("inv-child", "g-child", &child_quote, now_ms),
            Err(BudgetRefusal::Revoked(String::from("g-parent")))
        );
        prop_assert_eq!(ledger.open_reservation_count(), 0);
    }

    #[test]
    fn prop_fuel_budget_invalid_quote_and_expiry_refusals_are_atomic(
        grant_amount in 100u64..10_000u64,
        max_guest in 1u64..500u64,
        excess_trap in 1u64..100u64,
        expiry_ms in 1_000u64..50_000u64,
        past_delta in 0u64..5_000u64,
    ) {
        let mut ledger = FuelLedger::new();
        let grant = make_root_grant(
            "g-atomic",
            "payer-x",
            None,
            &["kv.read"],
            expiry_ms,
        );
        prop_assert_eq!(ledger.issue(grant, grant_amount), Ok(()));
        let initial_bal = ledger.balance("g-atomic");

        // trap_guest_charge > max_guest_units -> InvalidQuote.
        let bad_trap = make_quote(
            "q-bad-trap",
            "payer-x",
            "exec-any",
            &["kv.read"],
            max_guest,
            0,
            max_guest.saturating_add(excess_trap),
            expiry_ms,
        );
        prop_assert_eq!(
            ledger.reserve("inv-bad-trap", "g-atomic", &bad_trap, expiry_ms - 1),
            Err(BudgetRefusal::InvalidQuote)
        );

        // Overflowing max_guest + max_host -> InvalidQuote.
        let overflow_quote = make_quote(
            "q-overflow",
            "payer-x",
            "exec-any",
            &["kv.read"],
            u64::MAX,
            1,
            0,
            expiry_ms,
        );
        prop_assert_eq!(
            ledger.reserve("inv-overflow", "g-atomic", &overflow_quote, expiry_ms - 1),
            Err(BudgetRefusal::InvalidQuote)
        );

        // At or past expiry_ms -> Expired.
        let expired_quote = make_quote(
            "q-expired",
            "payer-x",
            "exec-any",
            &["kv.read"],
            1,
            0,
            0,
            expiry_ms,
        );
        prop_assert_eq!(
            ledger.reserve(
                "inv-expired",
                "g-atomic",
                &expired_quote,
                expiry_ms.saturating_add(past_delta)
            ),
            Err(BudgetRefusal::Expired)
        );

        // Refusals change nothing.
        prop_assert_eq!(ledger.balance("g-atomic"), initial_bal);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.settled_count(), 0);
    }

    #[test]
    fn prop_world_caps_client_catalog_side_and_default_exclusion(
        entry_idx in 0usize..CLIENT_CATALOG_ENTRIES.len(),
    ) {
        let entry = &CLIENT_CATALOG_ENTRIES[entry_idx];
        let defaults = default_ceiling_names();
        let all_caps = catalog_names();

        prop_assert_eq!(entry.version, 1);
        prop_assert_eq!(entry.kind, ProviderKind::Request);
        prop_assert_eq!(entry.required_scope, RequiredScope::Join);
        prop_assert_eq!(entry.default_ceiling, DefaultCeiling::Excluded);
        prop_assert_eq!(entry.side, ProviderSide::Client);
        prop_assert!(entry.name.starts_with("client."));
        prop_assert_eq!(entry.side_contract_violation(), None);

        // Present in the process-wide catalog, strictly excluded from default ceilings.
        prop_assert!(is_known(entry.name));
        prop_assert!(all_caps.contains(entry.name));
        prop_assert!(!defaults.contains(entry.name));
        prop_assert_eq!(PROVIDER_REGISTRY.get(entry.name), Some(entry));

        // Explicit response byte bounds match exported constants.
        prop_assert!(
            CLIENT_FILE_READ_MANIFEST
                .bounds
                .contains(&ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES))
        );
        prop_assert!(
            CLIENT_NOTIFY_MANIFEST
                .bounds
                .contains(&ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES))
        );
    }

    #[test]
    fn prop_world_caps_client_grant_and_ceiling_validation(
        include_file_read in any::<bool>(),
        include_notify in any::<bool>(),
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let mut names = Vec::new();
        if include_file_read {
            names.push(CLIENT_FILE_READ_NAME.to_owned());
        }
        if include_notify {
            names.push(CLIENT_NOTIFY_NAME.to_owned());
        }

        // Valid subsets of client capabilities pass both grant and ceiling validation.
        prop_assert!(validate_grant_names(&names).is_ok());
        prop_assert!(validate_ceiling_names(&names).is_ok());

        // Wildcard `*` is accepted for grants, never for ceilings.
        let mut with_wildcard = names.clone();
        with_wildcard.push(String::from("*"));
        prop_assert!(validate_grant_names(&with_wildcard).is_ok());
        prop_assert!(validate_ceiling_names(&with_wildcard).is_err());

        // Unknown `client.unknown_<suffix>` is refused by both validators.
        let unknown_name = format!("client.unknown_{unknown_suffix}");
        prop_assert!(!is_known(&unknown_name));
        let mut with_unknown = names;
        with_unknown.push(unknown_name);
        prop_assert!(validate_grant_names(&with_unknown).is_err());
        prop_assert!(validate_ceiling_names(&with_unknown).is_err());
    }

    #[test]
    fn prop_mcp_gateway_alias_for_sanitization_and_bounds(
        raw in "[\\x20-\\x7E]{0,64}",
    ) {
        let alias = alias_for(&raw);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(
            alias
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        );
        prop_assert!(!alias.trim_matches('_').is_empty());

        // Idempotence: sanitizing an already-sanitized alias yields the exact same alias.
        prop_assert_eq!(alias_for(&alias), alias);
    }

    #[test]
    fn prop_mcp_gateway_jsonrpc_protocol_and_error_codes(
        req_id in 1i64..10_000i64,
        version_idx in 0usize..PROTOCOL_VERSIONS.len(),
        unknown_method in "x_[a-z]{3,10}",
        unsupported_ver in "2020-01-[0-2][0-9]",
    ) {
        let resolver = StaticResolver {
            endpoints: BTreeMap::new(),
        };
        let client = StaticEndpointClient {
            tools_by_endpoint: BTreeMap::new(),
            echo_prefix: String::from("ok"),
        };
        let mut gateway = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(resolver),
            Box::new(client),
            false,
        );

        // Parse error (-32700) on invalid JSON.
        let parse_err = gateway.handle_line("{not valid json");
        prop_assert!(parse_err.is_some());
        if let Some(resp) = parse_err {
            prop_assert_eq!(resp["error"]["code"].as_i64(), Some(-32700));
        }

        // Invalid request (-32600) on non-object JSON.
        let non_obj = gateway.handle_line("[1, 2, 3]");
        prop_assert!(non_obj.is_some());
        if let Some(resp) = non_obj {
            prop_assert_eq!(resp["error"]["code"].as_i64(), Some(-32600));
        }

        // Notifications (no `id`) yield None.
        let notif_line = json!({
            "jsonrpc": "2.0",
            "method": unknown_method,
        })
        .to_string();
        prop_assert_eq!(gateway.handle_line(&notif_line), None);

        // Supported protocolVersion is echoed verbatim on initialize.
        let supported = PROTOCOL_VERSIONS[version_idx];
        let init_supported = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "initialize",
            "params": { "protocolVersion": supported },
        })
        .to_string();
        let init_resp = gateway.handle_line(&init_supported);
        prop_assert!(init_resp.is_some());
        if let Some(resp) = init_resp {
            prop_assert_eq!(resp["id"].as_i64(), Some(req_id));
            prop_assert_eq!(resp["result"]["protocolVersion"].as_str(), Some(supported));
        }

        // Unsupported protocolVersion falls back to PROTOCOL_VERSIONS[0].
        let init_fallback = json!({
            "jsonrpc": "2.0",
            "id": req_id + 1,
            "method": "initialize",
            "params": { "protocolVersion": unsupported_ver },
        })
        .to_string();
        let fallback_resp = gateway.handle_line(&init_fallback);
        prop_assert!(fallback_resp.is_some());
        if let Some(resp) = fallback_resp {
            prop_assert_eq!(
                resp["result"]["protocolVersion"].as_str(),
                Some(PROTOCOL_VERSIONS[0])
            );
        }

        // Unknown method with an `id` returns -32601.
        let unk_req = json!({
            "jsonrpc": "2.0",
            "id": req_id + 2,
            "method": unknown_method,
        })
        .to_string();
        let unk_resp = gateway.handle_line(&unk_req);
        prop_assert!(unk_resp.is_some());
        if let Some(resp) = unk_resp {
            prop_assert_eq!(resp["error"]["code"].as_i64(), Some(-32601));
        }
    }

    #[test]
    fn prop_mcp_gateway_tick_routing_and_notification_lifecycle(
        seg in "[a-z][a-z0-9]{2,8}",
        tool_name in "[a-z][a-z0-9_]{2,8}",
        admin_tools in any::<bool>(),
    ) {
        let target = format!("ns/tools/{seg}");
        let endpoint = format!("ep://{seg}");
        let mut endpoints = BTreeMap::new();
        endpoints.insert(target.clone(), endpoint.clone());

        let mut tools_by_endpoint = BTreeMap::new();
        tools_by_endpoint.insert(
            endpoint.clone(),
            vec![json!({
                "name": tool_name,
                "description": "test tool",
                "inputSchema": { "type": "object" }
            })],
        );

        let resolver = StaticResolver {
            endpoints: endpoints.clone(),
        };
        let client = StaticEndpointClient {
            tools_by_endpoint,
            echo_prefix: String::from("routed"),
        };

        let mut gateway = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(resolver.clone()),
            Box::new(client),
            admin_tools,
        );

        // Baseline tick emits no list_changed notification.
        prop_assert_eq!(gateway.take_notification(), None);

        // Admin tools are present iff admin_tools == true.
        let initial_list = gateway.list();
        let listed_names: Vec<&str> = initial_list["tools"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t["name"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        prop_assert_eq!(listed_names.contains(&ATTACH_TOOL), admin_tools);
        prop_assert_eq!(listed_names.contains(&DETACH_TOOL), admin_tools);
        prop_assert_eq!(listed_names.contains(&STATUS_TOOL), admin_tools);

        // Stage attach and advance tick.
        let report = gateway
            .registry_mut()
            .attach([target.as_str()], AttachOrigin::AdminRuntime, &resolver);
        prop_assert_eq!(report.staged, vec![target.clone()]);

        let changed = gateway.tick();
        prop_assert!(changed);

        let merged_name = format!("{}_{tool_name}", alias_for(&target));
        let route_opt = gateway.route(&merged_name);
        prop_assert!(route_opt.is_some());
        if let Some(route) = route_opt {
            prop_assert_eq!(route.target.as_str(), target.as_str());
            prop_assert_eq!(route.endpoint.as_str(), endpoint.as_str());
            prop_assert_eq!(route.original.as_str(), tool_name.as_str());
            prop_assert_eq!(route.tick, gateway.snapshot().tick);

            let call_res = gateway.call_route(&route, json!({ "k": 1 }));
            prop_assert!(call_res.is_ok());
            if let Ok(val) = call_res {
                prop_assert_eq!(val["endpoint"].as_str(), Some(endpoint.as_str()));
                prop_assert_eq!(val["tool"].as_str(), Some(tool_name.as_str()));
            }
        }

        // Notification is suppressed before notifications/initialized, then delivered once.
        prop_assert_eq!(gateway.take_notification(), None);
        let initialized_msg = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized",
        })
        .to_string();
        prop_assert_eq!(gateway.handle_line(&initialized_msg), None);

        let notif = gateway.take_notification();
        prop_assert!(notif.is_some());
        if let Some(val) = notif {
            prop_assert_eq!(
                val["method"].as_str(),
                Some("notifications/tools/list_changed")
            );
        }
        prop_assert_eq!(gateway.take_notification(), None);
    }

    #[test]
    fn prop_xmod_fuel_budget_client_caps_and_mcp_gateway_bridge(
        entry_idx in 0usize..CLIENT_CATALOG_ENTRIES.len(),
        grant_amount in 1_000u64..50_000u64,
        max_guest in 10u64..300u64,
        max_host in 10u64..300u64,
        used_guest_ratio in 0u64..=100u64,
        used_host_ratio in 0u64..=100u64,
        now_ms in 10_000u64..90_000u64,
    ) {
        let manifest = &CLIENT_CATALOG_ENTRIES[entry_idx];
        prop_assert_eq!(manifest.side, ProviderSide::Client);
        prop_assert_eq!(manifest.default_ceiling, DefaultCeiling::Excluded);

        // Attach an MCP endpoint scoped to the client capability name.
        let target = format!("cap/{}", manifest.name);
        let endpoint = format!("client-ep://{}", manifest.name);
        let mut endpoints = BTreeMap::new();
        endpoints.insert(target.clone(), endpoint.clone());

        let mut tools_by_endpoint = BTreeMap::new();
        tools_by_endpoint.insert(
            endpoint.clone(),
            vec![json!({
                "name": "invoke",
                "description": "invoke client capability",
                "inputSchema": { "type": "object" }
            })],
        );

        let resolver = StaticResolver { endpoints };
        let client = StaticEndpointClient {
            tools_by_endpoint,
            echo_prefix: String::from("client-cap"),
        };

        let mut registry = McpAttachRegistry::new(RemovabilityPolicy::default());
        let report = registry.attach([target.as_str()], AttachOrigin::Flag, &resolver);
        prop_assert_eq!(report.staged.len(), 1);

        let gateway = McpGateway::new(
            registry,
            Box::new(resolver),
            Box::new(client),
            false,
        );
        let merged_tool = format!("{}_invoke", alias_for(&target));
        let route_opt = gateway.route(&merged_tool);
        prop_assert!(route_opt.is_some());

        // Meter the client capability invocation through FuelLedger.
        let mut ledger = FuelLedger::new();
        let grant = make_root_grant(
            "g-client-bridge",
            "payer-bridge",
            Some("exec-bridge"),
            &[manifest.name],
            now_ms + 20_000,
        );
        prop_assert_eq!(ledger.issue(grant, grant_amount), Ok(()));

        let quote = make_quote(
            "q-client-bridge",
            "payer-bridge",
            "exec-bridge",
            &[manifest.name],
            max_guest,
            max_host,
            max_guest / 2,
            now_ms + 10_000,
        );
        prop_assert_eq!(
            ledger.reserve("inv-bridge", "g-client-bridge", &quote, now_ms),
            Ok(())
        );

        if let Some(route) = route_opt {
            let call_out = gateway.call_route(&route, json!({ "cap": manifest.name }));
            prop_assert!(call_out.is_ok());
        }

        let used_guest = (max_guest * used_guest_ratio) / 100;
        let used_host = (max_host * used_host_ratio) / 100;
        let settle = ledger.settle(
            "inv-bridge",
            &Measurement {
                outcome: ExecutionOutcome::Succeeded,
                guest_units: used_guest,
                host_units: used_host,
                effect_receipts: vec![format!("mcp:{merged_tool}")],
            },
        );
        prop_assert!(settle.is_ok());
        if let Ok(receipt) = settle {
            prop_assert_eq!(receipt.debited_guest, used_guest);
            prop_assert_eq!(receipt.debited_host, used_host);
            prop_assert_eq!(
                receipt.debited_total() + u128::from(receipt.released),
                u128::from(max_guest + max_host)
            );
        }
        if let Some(bal) = ledger.balance("g-client-bridge") {
            prop_assert_eq!(bal.reserved, 0);
            prop_assert_eq!(bal.total(), u128::from(grant_amount));
        }
    }
}
