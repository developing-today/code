//! Contract tests locking `WANTS_PROTOCOL.md` Section 2 (`## 2. Enforced Limits`)
//! against the `ProviderManifest::bounds` declarations in `PROVIDER_REGISTRY`.
//!
//! While `wants_protocol_section2_limits_contract.rs` pins the numeric values of
//! the Section 2.1/2.2 constants and `wants_protocol_section2_validators_contract.rs`
//! pins the standalone validator helpers, this test locks how every Section 2.1/2.2
//! limit constant is wired onto its provider manifest in `PROVIDER_REGISTRY`,
//! including client-side manifests (`world_caps::client`), `WorldLimit` keys, and
//! universal `ProviderKind` vs `bounds` invariants across all 92 registered entries.

use id_caps::world_caps::{
    CLIENT_FILE_READ_NAME, CLIENT_NOTIFY_NAME, MAX_ARGS_BYTES, MAX_BLOBS, MAX_BLOB_ENCODED_BYTES,
    MAX_BLOB_ID_BYTES, MAX_CHAT_HISTORY_LINES, MAX_CLIENT_FILE_READ_BYTES,
    MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES, MAX_HTTP_FETCH_RESPONSE_BYTES,
    MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES, MAX_KV_VALUE_BYTES,
    MAX_LOC_WATCHES, MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES, MAX_RECORDS_RESULT_PAGE_BYTES,
    MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES, MAX_TICK_INTERVALS, PROVIDER_REGISTRY,
    ProviderBound, ProviderKind, ProviderSide,
};

fn assert_provider_bounds(name: &str, expected: &[ProviderBound]) {
    let actual = PROVIDER_REGISTRY.get(name).map(|m| m.bounds);
    assert_eq!(
        actual,
        Some(expected),
        "ProviderManifest::bounds drift for `{name}`"
    );
}

#[test]
fn section_2_1_framing_subscription_and_form_manifest_bounds_are_wired() {
    assert_provider_bounds(
        "time.tick",
        &[
            ProviderBound::Items(MAX_TICK_INTERVALS),
            ProviderBound::WorldLimit("min_tick_ms"),
        ],
    );
    assert_provider_bounds("players", &[]);
    assert_provider_bounds("loc.position", &[ProviderBound::ArgsBytes(MAX_ARGS_BYTES)]);
    assert_provider_bounds("loc.watch", &[ProviderBound::Items(MAX_LOC_WATCHES)]);
    assert_provider_bounds(
        "speech.capture",
        &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
    );
    assert_provider_bounds(
        "ipc.subscribe",
        &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
    );
    assert_provider_bounds(
        "form.present",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_PENDING_FORMS),
        ],
    );
    assert_provider_bounds(
        "form.result",
        &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
    );
    assert_provider_bounds(
        "form.cancel",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_PENDING_FORMS),
        ],
    );
}

#[test]
fn section_2_2_chat_records_notify_and_stream_manifest_bounds_are_wired() {
    let chat_say_bounds = &[
        ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
        ProviderBound::WorldLimit("chat_bytes"),
    ];
    assert_provider_bounds("chat.say", chat_say_bounds);
    assert_provider_bounds("notify", chat_say_bounds);
    assert_provider_bounds("stream.post", chat_say_bounds);

    assert_provider_bounds(
        "chat.history",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_CHAT_HISTORY_LINES),
        ],
    );
    assert_provider_bounds(
        "records.read",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_RECORDS_RESULT_PAGE_BYTES),
        ],
    );
}

#[test]
fn section_2_2_kv_and_blob_manifest_bounds_are_wired() {
    assert_provider_bounds(
        "kv.get",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
            ProviderBound::ResponseBytes(MAX_KV_VALUE_BYTES),
        ],
    );
    assert_provider_bounds(
        "kv.set",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
            ProviderBound::Items(MAX_KV_ENTRIES),
        ],
    );
    assert_provider_bounds(
        "kv.delete",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
        ],
    );
    assert_provider_bounds(
        "blob.put",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_BLOBS),
        ],
    );
    assert_provider_bounds(
        "blob.get",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
            ProviderBound::ResponseBytes(MAX_BLOB_ENCODED_BYTES),
        ],
    );
    assert_provider_bounds(
        "blob.delete",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
        ],
    );
}

#[test]
fn section_2_2_schedule_http_fetch_and_client_manifest_bounds_are_wired() {
    assert_provider_bounds(
        "schedule.at",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
            ProviderBound::Items(MAX_PENDING_SCHEDULES),
            ProviderBound::HorizonMillis(MAX_SCHEDULE_HORIZON_MS),
        ],
    );
    assert_provider_bounds(
        "schedule.cancel",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
        ],
    );
    assert_provider_bounds(
        "http.fetch",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
            ProviderBound::ResponseBytes(MAX_HTTP_FETCH_RESPONSE_BYTES),
        ],
    );
    assert_provider_bounds(
        CLIENT_FILE_READ_NAME,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
        ],
    );
    assert_provider_bounds(
        CLIENT_NOTIFY_NAME,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
        ],
    );
    assert_eq!(
        PROVIDER_REGISTRY.get(CLIENT_FILE_READ_NAME).map(|m| m.side),
        Some(ProviderSide::Client)
    );
    assert_eq!(
        PROVIDER_REGISTRY.get(CLIENT_NOTIFY_NAME).map(|m| m.side),
        Some(ProviderSide::Client)
    );
}

#[test]
fn section_2_common_response_bounds_and_kind_invariants_hold_across_registry() {
    let common_response = &[
        ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
        ProviderBound::ResponseBytes(MAX_EVENT_BYTES),
    ];
    for name in [
        "net.connect",
        "exec.python",
        "ipc.call",
        "clipboard.read",
        "fs.sandbox.read",
    ] {
        assert_provider_bounds(name, common_response);
    }

    for entry in PROVIDER_REGISTRY.entries() {
        match entry.kind {
            ProviderKind::PlatformModule => {
                assert!(
                    entry.bounds.is_empty(),
                    "PlatformModule `{}` must declare empty bounds",
                    entry.name
                );
            }
            ProviderKind::Request => {
                assert!(
                    matches!(entry.bounds.first(), Some(ProviderBound::ArgsBytes(n)) if *n > 0),
                    "Request provider `{}` must start with a positive ArgsBytes bound",
                    entry.name
                );
            }
            ProviderKind::Subscription | ProviderKind::Event => {}
        }
    }
}
