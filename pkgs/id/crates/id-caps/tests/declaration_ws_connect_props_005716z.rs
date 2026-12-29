//! Property-based tests for `declaration` and `ws_connect` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-28T00:57:16Z / 2026-12-27T18:57:16-06:00
//! - Seed: Gemini|2026-12-28T00:57:16Z|2026-12-27T18:57:16-06:00
//! - Refs #4403, Refs #25105

use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, ContractVersion, ProviderIdentity,
};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS, MIN_WS_IDLE_TIMEOUT_MS, WsConnectArgs,
    check_negotiated_protocol, validate_ws_connect, validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;

fn host_label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,10}"
}

fn ws_proto_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,12}"
}

proptest! {
    #[test]
    fn declaration_contract_version_equivalence_and_identity_hex(
        maj_a in any::<u32>(),
        min_a in any::<u32>(),
        maj_b in any::<u32>(),
        min_b in any::<u32>(),
        id_bytes in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(CURRENT_FORMAT_VERSION, 1);

        let va = ContractVersion { major: maj_a, minor: min_a };
        let vb = ContractVersion { major: maj_b, minor: min_b };
        prop_assert!(va.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), vb.compatible_with(&va));
        prop_assert_eq!(va.compatible_with(&vb), maj_a == maj_b);

        let ident = ProviderIdentity(id_bytes);
        let hex = ident.to_hex();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    }

    #[test]
    fn ws_connect_url_validation_bounds_and_protocol_negotiation(
        sub in host_label_strategy(),
        tld in prop_oneof![Just("com"), Just("org"), Just("dev"), Just("net")],
        scheme in prop_oneof![Just("ws"), Just("wss")],
        path_seg in "[a-z0-9_-]{1,12}",
        msg_cap in 1u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
        protos in prop::collection::btree_set(ws_proto_strategy(), 0..=MAX_WS_CONNECT_PROTOCOLS),
    ) {
        let host = format!("{sub}.example.{tld}");
        let url = format!("{scheme}://{host}/{path_seg}");
        prop_assert_eq!(validate_ws_url(&url), Some(host.clone()));
        prop_assert!(ws_entry_admits(&host, &url));
        let other_host = format!("other-{host}");
        prop_assert!(!ws_entry_admits(&other_host, &url));

        // Fragments, credentials, and non-ws schemes are refused.
        prop_assert_eq!(validate_ws_url(&format!("{url}#frag")), None);
        prop_assert_eq!(validate_ws_url(&format!("{scheme}://alice@{host}/{path_seg}")), None);
        prop_assert_eq!(validate_ws_url(&format!("https://{host}/{path_seg}")), None);

        let proto_vec: Vec<String> = protos.into_iter().collect();
        let args = WsConnectArgs {
            url: url.clone(),
            protocols: proto_vec.clone(),
            max_message_bytes: Some(msg_cap),
            idle_timeout_ms: Some(idle_ms),
        };
        let val = serde_json::to_value(&args)
            .map_err(|e| TestCaseError::fail(format!("to_value failed: {e}")))?;
        let parsed = validate_ws_connect(&val)
            .map_err(|e| TestCaseError::fail(format!("validate_ws_connect failed: {e:?}")))?;
        prop_assert_eq!(parsed.host, host);
        prop_assert_eq!(parsed.max_message_bytes, msg_cap);
        prop_assert_eq!(parsed.idle_timeout_ms, idle_ms);
        prop_assert_eq!(parsed.protocols.clone(), proto_vec);

        // Omitted caps fall back to defaults.
        let default_args = WsConnectArgs {
            url: url.clone(),
            protocols: Vec::new(),
            max_message_bytes: None,
            idle_timeout_ms: None,
        };
        let default_val = serde_json::to_value(&default_args)
            .map_err(|e| TestCaseError::fail(format!("to_value default failed: {e}")))?;
        let default_parsed = validate_ws_connect(&default_val)
            .map_err(|e| TestCaseError::fail(format!("validate default failed: {e:?}")))?;
        prop_assert_eq!(default_parsed.max_message_bytes, DEFAULT_WS_CLIENT_MESSAGE_BYTES);
        prop_assert_eq!(default_parsed.idle_timeout_ms, DEFAULT_WS_IDLE_TIMEOUT_MS);

        // Out-of-range message cap and idle timeout fail closed.
        let bad_cap = serde_json::to_value(WsConnectArgs {
            url: url.clone(),
            protocols: Vec::new(),
            max_message_bytes: Some(0),
            idle_timeout_ms: None,
        })
        .map_err(|e| TestCaseError::fail(format!("to_value bad_cap failed: {e}")))?;
        prop_assert!(validate_ws_connect(&bad_cap).is_err());

        let bad_idle = serde_json::to_value(WsConnectArgs {
            url,
            protocols: Vec::new(),
            max_message_bytes: None,
            idle_timeout_ms: Some(MIN_WS_IDLE_TIMEOUT_MS - 1),
        })
        .map_err(|e| TestCaseError::fail(format!("to_value bad_idle failed: {e}")))?;
        prop_assert!(validate_ws_connect(&bad_idle).is_err());

        // Negotiated subprotocol must be None or one of the offered protocols.
        prop_assert!(check_negotiated_protocol(&parsed.protocols, None).is_ok());
        if let Some(first) = parsed.protocols.first() {
            prop_assert!(check_negotiated_protocol(&parsed.protocols, Some(first.as_str())).is_ok());
        }
        prop_assert!(check_negotiated_protocol(&parsed.protocols, Some("unoffered.proto.xyz")).is_err());
    }
}
