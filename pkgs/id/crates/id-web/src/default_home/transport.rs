//! Split from `default_home.rs` for the production-line guard (#18189).

use super::*;

// =============================================================================
// Multi-Transport Asymmetric Carrier Contract (`/api/transport/*`)
// =============================================================================

pub(crate) fn transport_adapters_list() -> Vec<Value> {
    vec![
        json!({
            "name": "id-iroh-quic",
            "version": "1.0.0",
            "shape": "transport",
            "addressing": { "scheme": "node-id", "maps_to": "fleet-ca" },
            "levels": { "send": "sync-equivalent", "receive": "sync-equivalent" },
            "delivery": { "semantics": "at-least-once", "ordered": true, "causal_metadata": true, "latency_class": "interactive", "max_bytes": 16_777_216, "offline_queue": false },
            "identity_binding": "cryptographic",
            "capability_gating": { "write": "cap.sync.write", "revocation": "immediate-session" },
            "metering": { "counters": ["messages", "bytes", "actions"], "location": "local-node" }
        }),
        json!({
            "name": "id-mail-smtp",
            "version": "1.0.0",
            "shape": "transport",
            "addressing": { "scheme": "rfc5322", "maps_to": "ed25519-keyset" },
            "levels": { "send": "write-capable", "receive": "read" },
            "delivery": { "semantics": "at-least-once", "ordered": false, "causal_metadata": true, "latency_class": "store-and-forward", "max_bytes": 10_485_760, "offline_queue": true },
            "identity_binding": "cryptographic",
            "capability_gating": { "write": "cap.mail.write", "revocation": "receipt-time-check" },
            "metering": { "counters": ["messages", "bytes"], "location": "gateway" }
        }),
        json!({
            "name": "id-fax-receive",
            "version": "1.0.0",
            "shape": "transport",
            "addressing": { "scheme": "fax-route", "maps_to": "ed25519-keyset" },
            "levels": { "send": "read", "receive": "read" },
            "delivery": { "semantics": "at-most-once", "ordered": false, "causal_metadata": false, "latency_class": "batch", "max_bytes": 1_048_576, "offline_queue": true },
            "identity_binding": "mapped",
            "capability_gating": { "read": "cap.fax.read", "revocation": "receipt-time-check" },
            "metering": { "counters": ["messages", "bytes"], "location": "receiver" }
        }),
        json!({
            "name": "id-http-proxy",
            "version": "1.0.0",
            "shape": "proxy",
            "addressing": { "scheme": "https-bridge", "maps_to": "mapped-user" },
            "levels": { "send": "read", "receive": "read" },
            "delivery": { "semantics": "at-most-once", "ordered": true, "causal_metadata": false, "latency_class": "interactive", "max_bytes": 2_097_152, "offline_queue": false },
            "identity_binding": "mapped",
            "capability_gating": { "read": "cap.proxy.read", "revocation": "receipt-time-check" },
            "metering": { "counters": ["messages", "bytes", "actions"], "location": "proxy-edge" },
            "custody": {
                "credential_holder": "proxy-operator",
                "platform_trust_statement": "Proxy translates HTTP to ID envelopes; never holds user signing keys.",
                "translation_boundary": { "survives": ["body", "reply_route"], "lost": ["transport-tls-session"] },
                "scope_ceiling": "read",
                "writes_enabled_by_default": false
            }
        }),
    ]
}

pub(crate) const fn transport_level_rank(level: &str) -> u8 {
    match level.as_bytes() {
        b"bidirectional" => 2,
        b"write-capable" => 3,
        b"sync-equivalent" => 4,
        _ => 1,
    }
}

pub(crate) async fn api_transport_adapters(State(state): State<AppState>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "adapters": transport_adapters_list(),
            "carrierPubHex": state.default_home.carrier_pub_hex()
        })),
    )
}

#[derive(Debug, Deserialize)]
pub(crate) struct TransportSignRequest {
    pub(crate) payload: Option<Value>,
}

pub(crate) async fn api_transport_sign(
    State(state): State<AppState>,
    Json(req): Json<TransportSignRequest>,
) -> impl IntoResponse {
    let payload = req.payload.unwrap_or_else(|| json!({}));
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let sig = state.default_home.carrier_signing_key.sign(&bytes);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "sigHex": hex_encode_bytes(&sig.to_bytes()),
            "signerPubHex": state.default_home.carrier_pub_hex()
        })),
    )
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReplyRoute {
    pub(crate) adapter: String,
    pub(crate) address: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct TransportDispatchRequest {
    pub(crate) send_adapter: String,
    pub(crate) reply_route: Option<ReplyRoute>,
    pub(crate) required_level: Option<String>,
    pub(crate) payload: Option<Value>,
    #[serde(rename = "signatureHex")]
    pub(crate) signature_hex: Option<String>,
    pub(crate) capability_ref: Option<String>,
}

pub(crate) async fn api_transport_dispatch(
    State(state): State<AppState>,
    Json(env): Json<TransportDispatchRequest>,
) -> impl IntoResponse {
    let adapters = transport_adapters_list();
    let Some(send_ad) = adapters
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(env.send_adapter.as_str()))
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_adapter" })),
        );
    };
    let Some(reply_route) = env.reply_route else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_adapter" })),
        );
    };
    let Some(recv_ad) = adapters
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(reply_route.adapter.as_str()))
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_adapter" })),
        );
    };

    let req_level = env.required_level.as_deref().unwrap_or("read");
    if send_ad.get("shape").and_then(Value::as_str) == Some("proxy") {
        let ceiling = send_ad
            .pointer("/custody/scope_ceiling")
            .and_then(Value::as_str)
            .unwrap_or("read");
        let writes_enabled = send_ad
            .pointer("/custody/writes_enabled_by_default")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if transport_level_rank(req_level) > transport_level_rank(ceiling) && !writes_enabled {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "proxy_writes_disabled_by_default" })),
            );
        }
    }

    let send_level = send_ad
        .pointer("/levels/send")
        .and_then(Value::as_str)
        .unwrap_or("read");
    if transport_level_rank(req_level) > transport_level_rank(send_level) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "downgrade_rejected",
                "requiredLevel": req_level,
                "pathLevel": send_level
            })),
        );
    }

    let payload = env.payload.unwrap_or_else(|| json!({}));
    let payload_bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let pub_hex = state.default_home.carrier_pub_hex();
    let sig_valid = env
        .signature_hex
        .as_deref()
        .is_some_and(|hex_sig| verify_ed25519_hex(&pub_hex, hex_sig, &payload_bytes));
    if !sig_valid {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "spoofed_carrier_identity_rejected" })),
        );
    }

    if let Some(cap_ref) = env.capability_ref.as_deref() {
        let revoked = state
            .default_home
            .revoked_caps
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        if revoked.contains(cap_ref) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "ok": false,
                    "error": "capability_revoked_at_receipt",
                    "capability_ref": cap_ref
                })),
            );
        }
    }

    let send_name = send_ad
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&env.send_adapter);
    let recv_name = recv_ad
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&reply_route.adapter);

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "dispatched": true,
            "asymmetric": send_name != recv_name,
            "send_adapter": send_name,
            "reply_route": {
                "adapter": reply_route.adapter,
                "address": reply_route.address
            },
            "authenticated_signer": pub_hex,
            "receipt": {
                "via": recv_name,
                "address": reply_route.address,
                "status": "delivered"
            }
        })),
    )
}
