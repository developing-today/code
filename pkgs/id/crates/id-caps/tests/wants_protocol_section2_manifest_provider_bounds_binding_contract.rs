//! Contract tests for `WANTS_PROTOCOL.md` §2 (`## 2. Enforced Limits`).
//!
//! Verifies that `PROVIDER_REGISTRY` manifests across every §2.1 and §2.2
//! provider family bind the exact `ProviderBound` declarations referencing
//! the documented protocol limit constants (`world_caps.rs`, `catalog.rs`,
//! and `client.rs`).

use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOBS, MAX_CHAT_HISTORY_LINES,
    MAX_CLIENT_FILE_READ_BYTES, MAX_CLIENT_NOTIFY_RESPONSE_BYTES, MAX_EVENT_BYTES,
    MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES,
    MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES,
    MAX_TICK_INTERVALS, PROVIDER_REGISTRY, ProviderBound,
};

fn assert_bounds(name: &str, expected: &[ProviderBound]) {
    let manifest = PROVIDER_REGISTRY.get(name);
    assert!(manifest.is_some());
    if let Some(m) = manifest {
        assert_eq!(m.bounds, expected);
    }
}

#[test]
fn section2_1_subscription_and_form_manifests_bind_framing_limits() {
    assert_bounds(
        "time.tick",
        &[
            ProviderBound::Items(MAX_TICK_INTERVALS),
            ProviderBound::WorldLimit("min_tick_ms"),
        ],
    );
    assert_bounds("loc.watch", &[ProviderBound::Items(MAX_LOC_WATCHES)]);
    assert_bounds(
        "form.present",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_PENDING_FORMS),
        ],
    );
    assert_bounds(
        "form.result",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_PENDING_FORMS),
        ],
    );
    assert_bounds(
        "speech.capture",
        &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
    );
    assert_bounds(
        "ipc.subscribe",
        &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
    );
}

#[test]
fn section2_2_chat_records_kv_and_blob_manifests_bind_provider_limits() {
    assert_bounds(
        "chat.say",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::WorldLimit("chat_bytes"),
        ],
    );
    assert_bounds(
        "chat.history",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_CHAT_HISTORY_LINES),
        ],
    );
    assert_bounds(
        "records.read",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_RECORDS_RESULT_PAGE_BYTES),
        ],
    );
    assert_bounds(
        "kv.get",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
            ProviderBound::ResponseBytes(MAX_KV_VALUE_BYTES),
        ],
    );
    assert_bounds(
        "kv.set",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
            ProviderBound::Items(MAX_KV_ENTRIES),
        ],
    );
    assert_bounds(
        "kv.delete",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
        ],
    );
    assert_bounds(
        "blob.put",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::Items(MAX_BLOBS),
        ],
    );
    assert_bounds(
        "blob.get",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
            ProviderBound::ResponseBytes(MAX_BLOB_ENCODED_BYTES),
        ],
    );
    assert_bounds(
        "blob.delete",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
        ],
    );
}

#[test]
fn section2_2_http_notify_schedule_and_client_manifests_bind_provider_limits() {
    assert_bounds(
        "http.fetch",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
            ProviderBound::ResponseBytes(MAX_HTTP_FETCH_RESPONSE_BYTES),
        ],
    );
    assert_bounds(
        "notify",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::WorldLimit("chat_bytes"),
        ],
    );
    assert_bounds(
        "schedule.at",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
            ProviderBound::Items(MAX_PENDING_SCHEDULES),
            ProviderBound::HorizonMillis(MAX_SCHEDULE_HORIZON_MS),
        ],
    );
    assert_bounds(
        "schedule.cancel",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
        ],
    );
    assert_bounds(
        "client.file.read",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_FILE_READ_BYTES),
        ],
    );
    assert_bounds(
        "client.notify",
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_CLIENT_NOTIFY_RESPONSE_BYTES),
        ],
    );
}
