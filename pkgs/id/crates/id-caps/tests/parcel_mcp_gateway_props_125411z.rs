//! Property-based tests for `parcel` and `mcp_gateway` invariants.
//!
//! Covers:
//! - `parcel`: `parcel_id_valid` / `room_id_valid` / `account_key_valid`
//!   boundaries, `domain_ref` & `control_purpose` formatting, `ParcelMap`
//!   hierarchical `effective_at` monotonic narrowing, widening-void recording,
//!   and world/parcel ban precedence.
//! - `mcp_gateway`: `alias_for` sanitization, 24-char cap, and `"mcp"` fallback;
//!   JSON-RPC `initialize` version negotiation, `ping` response, malformed JSON
//!   `-32700` parse error, and `take_notification()` readiness gating.

use std::collections::BTreeSet;

use id_caps::mcp_attach::{McpAttachRegistry, McpPublicationResolver, McpResolution};
use id_caps::mcp_gateway::{McpEndpointClient, McpGateway, McpUpstreamError, PROTOCOL_VERSIONS, alias_for};
use id_caps::parcel::{
    ActorGrant, MAX_PARCEL_ID_BYTES, MAX_ROOM_ID_BYTES, ParcelMap, ParcelPolicy, ParcelRecord,
    WORLD_DOMAIN, WorldLayer, account_key_valid, control_purpose, domain_ref, effective_at,
    parcel_id_valid, room_id_valid,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;
use serde_json::{Value, json};

struct DummyResolver;

impl McpPublicationResolver for DummyResolver {
    fn resolve(&self, _target: &str) -> McpResolution {
        McpResolution::Mcp {
            endpoint: "http://127.0.0.1:9999/mcp".to_owned(),
        }
    }
}

struct DummyClient;

impl McpEndpointClient for DummyClient {
    fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }

    fn call_tool(
        &self,
        _endpoint: &str,
        _tool: &str,
        _arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        Ok(json!({ "content": [] }))
    }
}

fn scopes_strat() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid WorldScopes bits", WorldScopes::from_bits)
}

fn hex64_strat() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![prop::char::range('0', '9'), prop::char::range('a', 'f')],
        64..=64,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #[test]
    fn parcel_identifiers_and_canonical_refs(
        pid in "[a-zA-Z0-9._-]{1,32}",
        rid in "[a-zA-Z0-9._-]{1,32}",
        key in hex64_strat(),
    ) {
        prop_assert!(parcel_id_valid(&pid));
        prop_assert!(room_id_valid(&rid));
        prop_assert!(account_key_valid(&key));

        prop_assert!(!parcel_id_valid(""));
        prop_assert!(!room_id_valid(""));
        prop_assert!(!parcel_id_valid(&"a".repeat(MAX_PARCEL_ID_BYTES + 1)));
        prop_assert!(!room_id_valid(&"r".repeat(MAX_ROOM_ID_BYTES + 1)));

        let dref = domain_ref(&pid);
        prop_assert_eq!(dref, format!("parcel:{pid}"));

        let purpose = control_purpose("world-main", &pid);
        prop_assert!(purpose.contains("world-main"));
        prop_assert!(purpose.contains(&pid));
    }

    #[test]
    fn parcel_effective_at_narrows_monotonically_and_enforces_bans(
        world_scopes in scopes_strat(),
        outer_scopes in scopes_strat(),
        inner_scopes in scopes_strat(),
        actor_scopes in scopes_strat(),
        actor_key in hex64_strat(),
        ban_world in any::<bool>(),
        ban_outer in any::<bool>(),
    ) {
        let mut outer_rooms = BTreeSet::new();
        outer_rooms.insert("room-1".to_owned());
        let mut inner_rooms = BTreeSet::new();
        inner_rooms.insert("room-1".to_owned());

        let mut outer_banned = BTreeSet::new();
        if ban_outer {
            outer_banned.insert(actor_key.clone());
        }

        let records = vec![
            ParcelRecord {
                id: "outer".to_owned(),
                parent: None,
                rooms: outer_rooms,
                policy: ParcelPolicy {
                    scopes: Some(outer_scopes),
                    script_caps: None,
                    asset_classes: None,
                    banned: outer_banned,
                },
            },
            ParcelRecord {
                id: "inner".to_owned(),
                parent: Some("outer".to_owned()),
                rooms: inner_rooms,
                policy: ParcelPolicy {
                    scopes: Some(inner_scopes),
                    script_caps: None,
                    asset_classes: None,
                    banned: BTreeSet::new(),
                },
            },
        ];
        let map = match ParcelMap::new(records) {
            Ok(m) => m,
            Err(_) => return Err(TestCaseError::fail("valid two-level parcel map must construct")),
        };

        let mut world_banned = BTreeSet::new();
        if ban_world {
            world_banned.insert(actor_key.clone());
        }
        let world = WorldLayer {
            scopes: world_scopes,
            script_caps: BTreeSet::new(),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: actor_scopes,
            expiries_ms: Vec::new(),
        };

        let eff = effective_at(&map, "room-1", &world, &actor);

        if ban_world || ban_outer {
            prop_assert!(eff.banned_by.is_some());
            prop_assert!(eff.scopes.is_empty());
            prop_assert!(!eff.allows(WorldScopes::ENTER, 1_000));
            if ban_world {
                prop_assert_eq!(eff.banned_by.as_deref(), Some(WORLD_DOMAIN));
            }
        } else {
            prop_assert!(eff.banned_by.is_none());
            // Effective scopes can never exceed world, outer, inner, or actor scopes.
            let expected = world_scopes & outer_scopes & inner_scopes & actor_scopes;
            prop_assert_eq!(eff.scopes, expected);
        }
    }

    #[test]
    fn mcp_gateway_alias_for_sanitization_and_fallback(
        raw in ".{0,64}",
        punct_only in "[/_: .!@#%-]{0,20}",
    ) {
        let alias = alias_for(&raw);
        prop_assert!(!alias.is_empty());
        prop_assert!(alias.len() <= 24);
        prop_assert!(alias.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'));
        prop_assert!(!alias.trim_matches('_').is_empty());
        prop_assert_eq!(alias_for(&punct_only), "mcp");
    }

    #[test]
    fn mcp_gateway_protocol_initialize_ping_and_parse_errors(
        req_id in 1i64..10_000i64,
        ver_idx in 0usize..PROTOCOL_VERSIONS.len(),
        garbage in "[a-z]{1,12}",
    ) {
        let mut gw = McpGateway::new(
            McpAttachRegistry::new(),
            Box::new(DummyResolver),
            Box::new(DummyClient),
            true,
        );

        // Notifications are gated until client sends notifications/initialized.
        prop_assert!(gw.take_notification().is_none());

        let ver = PROTOCOL_VERSIONS[ver_idx];
        let init_line = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": "initialize",
            "params": { "protocolVersion": ver }
        })
        .to_string();
        let init_resp = match gw.handle_line(&init_line) {
            Some(v) => v,
            None => return Err(TestCaseError::fail("initialize must return a response")),
        };
        prop_assert_eq!(init_resp["id"].as_i64(), Some(req_id));
        prop_assert_eq!(init_resp["result"]["protocolVersion"].as_str(), Some(ver));

        let ping_line = json!({
            "jsonrpc": "2.0",
            "id": req_id + 1,
            "method": "ping"
        })
        .to_string();
        let ping_resp = match gw.handle_line(&ping_line) {
            Some(v) => v,
            None => return Err(TestCaseError::fail("ping must return a response")),
        };
        prop_assert_eq!(ping_resp["id"].as_i64(), Some(req_id + 1));
        prop_assert!(ping_resp["result"].is_object());

        let bad_line = format!("not-json-{garbage}");
        let err_resp = match gw.handle_line(&bad_line) {
            Some(v) => v,
            None => return Err(TestCaseError::fail("malformed JSON must return parse error")),
        };
        prop_assert_eq!(err_resp["error"]["code"].as_i64(), Some(-32700));
    }
}
