//! Contract tests pinning `WANTS_PROTOCOL.md` §4 (`PRODUCTION_CATALOG_ENTRIES`,
//! `CLIENT_CATALOG_ENTRIES`, `ProviderBound` declarations, and
//! `ProviderManifest::side_contract_violation`).

use id_caps::http_request::MAX_HTTP_REQUEST_RESPONSE_BYTES;
use id_caps::portal::MAX_PORTAL_MESSAGE_BYTES;
use id_caps::world_caps::{
    ArgumentSchema, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, CLIENT_FILE_READ_NAME,
    CLIENT_NOTIFY_NAME, CLIENT_PROVIDER_NAMESPACE, DefaultCeiling, MAX_ARGS_BYTES,
    MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOBS, MAX_CHAT_HISTORY_LINES,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES,
    MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES,
    MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES,
    MAX_TICK_INTERVALS, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, ProviderBound,
    ProviderKind, ProviderManifest, ProviderSide, RequiredScope,
};
use id_caps::ws_connect::{
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
};

#[test]
fn section4_empty_bounds_partition_is_exact_platform_modules_plus_players() {
    let mut empty_bound_names = Vec::new();
    for entry in PRODUCTION_CATALOG_ENTRIES {
        if entry.bounds.is_empty() {
            empty_bound_names.push(entry.name);
        }
    }

    // 13 PlatformModule entries + the `players` subscription = 14 entries with empty bounds.
    assert_eq!(empty_bound_names.len(), 14);
    assert!(empty_bound_names.contains(&"players"));

    let mut platform_module_count = 0usize;
    for entry in PRODUCTION_CATALOG_ENTRIES {
        if entry.kind == ProviderKind::PlatformModule {
            platform_module_count += 1;
            assert!(
                entry.bounds.is_empty(),
                "PlatformModule {} must declare empty runtime bounds",
                entry.name
            );
        }
    }
    assert_eq!(platform_module_count, 13);
}

#[test]
fn section4_storage_schedule_and_messaging_provider_bounds_match_constants()
-> Result<(), &'static str> {
    let cases: &[(&str, &[ProviderBound])] = &[
        (
            "time.tick",
            &[
                ProviderBound::Items(MAX_TICK_INTERVALS),
                ProviderBound::WorldLimit("min_tick_ms"),
            ],
        ),
        (
            "chat.say",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::WorldLimit("chat_bytes"),
            ],
        ),
        (
            "chat.history",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::Items(MAX_CHAT_HISTORY_LINES),
            ],
        ),
        (
            "records.read",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::ResponseBytes(MAX_RECORDS_RESULT_PAGE_BYTES),
            ],
        ),
        (
            "kv.get",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
                ProviderBound::ResponseBytes(MAX_KV_VALUE_BYTES),
            ],
        ),
        (
            "kv.set",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
                ProviderBound::Items(MAX_KV_ENTRIES),
            ],
        ),
        (
            "kv.delete",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
            ],
        ),
        (
            "blob.put",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::Items(MAX_BLOBS),
            ],
        ),
        (
            "blob.get",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
                ProviderBound::ResponseBytes(MAX_BLOB_ENCODED_BYTES),
            ],
        ),
        (
            "blob.delete",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
            ],
        ),
        (
            "schedule.at",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
                ProviderBound::Items(MAX_PENDING_SCHEDULES),
                ProviderBound::HorizonMillis(MAX_SCHEDULE_HORIZON_MS),
            ],
        ),
        (
            "schedule.cancel",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
            ],
        ),
        (
            "form.present",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::Items(MAX_PENDING_FORMS),
            ],
        ),
        (
            "form.result",
            &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
        ),
        (
            "form.cancel",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::Items(MAX_PENDING_FORMS),
            ],
        ),
        ("loc.watch", &[ProviderBound::Items(MAX_LOC_WATCHES)]),
        (
            "speech.capture",
            &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
        ),
        (
            "notify",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::WorldLimit("chat_bytes"),
            ],
        ),
    ];

    for (name, expected_bounds) in cases {
        let Some(manifest) = PROVIDER_REGISTRY.get(name) else {
            return Err("expected production provider to be registered");
        };
        assert_eq!(
            manifest.bounds, *expected_bounds,
            "bounds drift for provider {name}"
        );
    }
    Ok(())
}

#[test]
fn section4_network_ipc_portal_and_client_provider_bounds_match_constants()
-> Result<(), &'static str> {
    let Ok(ws_msg_bytes) = usize::try_from(MAX_WS_CLIENT_MESSAGE_BYTES) else {
        return Err("MAX_WS_CLIENT_MESSAGE_BYTES must fit in usize");
    };
    let ws_send_args_bytes = 2 * ws_msg_bytes;
    let net_send_args_bytes = 2 * MAX_NET_SEND_BYTES;

    let cases: &[(&str, &[ProviderBound])] = &[
        (
            "http.fetch",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
                ProviderBound::ResponseBytes(MAX_HTTP_FETCH_RESPONSE_BYTES),
            ],
        ),
        (
            "http.request",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
                ProviderBound::ResponseBytes(MAX_HTTP_REQUEST_RESPONSE_BYTES),
            ],
        ),
        (
            "ws.connect",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
                ProviderBound::ResponseBytes(ws_msg_bytes),
                ProviderBound::Items(MAX_OUTBOUND_SOCKETS_PER_WORLD),
            ],
        ),
        (
            "ws.send",
            &[
                ProviderBound::ArgsBytes(ws_send_args_bytes),
                ProviderBound::ResponseBytes(ws_msg_bytes),
            ],
        ),
        ("ws.close", &[ProviderBound::ArgsBytes(MAX_ARGS_BYTES)]),
        (
            "net.send",
            &[
                ProviderBound::ArgsBytes(net_send_args_bytes),
                ProviderBound::ResponseBytes(MAX_NET_SEND_BYTES),
            ],
        ),
        ("net.close", &[ProviderBound::ArgsBytes(MAX_ARGS_BYTES)]),
        (
            "ipc.subscribe",
            &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
        ),
        (
            "portal.send",
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::ResponseBytes(MAX_PORTAL_MESSAGE_BYTES),
            ],
        ),
        (
            CLIENT_FILE_READ_NAME,
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
            ],
        ),
        (
            CLIENT_NOTIFY_NAME,
            &[
                ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
                ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
            ],
        ),
    ];

    for (name, expected_bounds) in cases {
        let Some(manifest) = PROVIDER_REGISTRY.get(name) else {
            return Err("expected network/client provider to be registered");
        };
        assert_eq!(
            manifest.bounds, *expected_bounds,
            "bounds drift for provider {name}"
        );
    }
    Ok(())
}

#[test]
fn section4_side_contract_violation_enforces_namespace_and_excluded_ceiling()
-> Result<(), &'static str> {
    assert_eq!(CLIENT_PROVIDER_NAMESPACE, "client.");
    assert_eq!(CLIENT_CATALOG_ENTRIES.len(), 2);

    // Every registered manifest in CATALOG_ENTRIES must satisfy its side contract.
    for entry in CATALOG_ENTRIES {
        assert_eq!(
            entry.side_contract_violation(),
            None,
            "registered manifest {} violated side contract",
            entry.name
        );
    }

    let Some(sample_host) = PROVIDER_REGISTRY.get("time.now") else {
        return Err("time.now must exist in PROVIDER_REGISTRY");
    };

    let client_outside_ns = ProviderManifest {
        name: "host.impostor",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Client,
        class: sample_host.class,
    };
    assert_eq!(
        client_outside_ns.side_contract_violation(),
        Some("client-side provider name is outside the client. namespace")
    );

    let client_included_ceiling = ProviderManifest {
        name: "client.bad_ceiling",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        side: ProviderSide::Client,
        class: sample_host.class,
    };
    assert_eq!(
        client_included_ceiling.side_contract_violation(),
        Some("client-side provider must default to an excluded ceiling")
    );

    let host_squatting_client_ns = ProviderManifest {
        name: "client.squatter",
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(&[]),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        side: ProviderSide::Host,
        class: sample_host.class,
    };
    assert_eq!(
        host_squatting_client_ns.side_contract_violation(),
        Some("host provider name squats in the reserved client. namespace")
    );
    Ok(())
}
