//! Property-based invariants for `id_worlds::program_registry_net`.
//!
//! Covers wire-protocol constants, `RegistryRequest` and `RegistryResponse` tagged
//! serde round-trips, `skip_serializing_if` optional-field omission, `deny_unknown_fields`
//! enforcement, and `RegistryNetError` formatting and `From<anyhow::Error>` conversion.

use id_worlds::program_registry_net::{
    MAX_BUNDLE_FILE_BYTES, MAX_LIST_RECORDS, MAX_TOMBSTONES_PAGE, REGISTRY_ALPN, RegistryNetError,
    RegistryRequest, RegistryResponse,
};
use proptest::prelude::*;
use serde_json::Value;

fn arb_identifier() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,32}"
}

fn arb_hex_string() -> impl Strategy<Value = String> {
    "[0-9a-f]{8,64}"
}

fn arb_message() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,:;!?()-]{0,64}"
}

#[test]
fn registry_net_constants_match_contract() {
    assert_eq!(REGISTRY_ALPN, b"/id-program-registry/1");
    assert!(MAX_BUNDLE_FILE_BYTES > 8 * 1024);
    assert_eq!(MAX_LIST_RECORDS, 100_000);
    assert!(MAX_TOMBSTONES_PAGE > 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RegistryRequest::List` round-trips through JSON, carries `op = "list"`, and
    /// omits `author` / `name` keys when `None`.
    #[test]
    fn request_list_roundtrip_and_skip_none(
        author in prop::option::of(arb_hex_string()),
        name in prop::option::of(arb_identifier()),
    ) {
        let req = RegistryRequest::List {
            author: author.clone(),
            name: name.clone(),
        };
        let encoded = serde_json::to_string(&req);
        prop_assert!(encoded.is_ok());
        if let Ok(json_str) = encoded {
            let val: Result<Value, _> = serde_json::from_str(&json_str);
            prop_assert!(val.is_ok());
            if let Ok(v) = val {
                prop_assert_eq!(v.get("op").and_then(Value::as_str), Some("list"));
                prop_assert_eq!(v.get("author").is_some(), author.is_some());
                prop_assert_eq!(v.get("name").is_some(), name.is_some());
            }
            let decoded: Result<RegistryRequest, _> = serde_json::from_str(&json_str);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped, req);
            }
        }
    }

    /// `RegistryRequest::Fetch`, `Publish`, `Unpublish`, and `Tombstones` round-trip
    /// losslessly with their snake_case `op` discriminator tags.
    #[test]
    fn request_core_variants_roundtrip(
        content_hash in arb_hex_string(),
        signature in arb_hex_string(),
        length in any::<u64>(),
        offset in prop::option::of(any::<u64>()),
        limit in prop::option::of(0_usize..10_000_usize),
    ) {
        let cases = [
            (
                RegistryRequest::Fetch {
                    content_hash: content_hash.clone(),
                },
                "fetch",
            ),
            (RegistryRequest::Publish { length }, "publish"),
            (
                RegistryRequest::Unpublish {
                    content_hash,
                    signature,
                },
                "unpublish",
            ),
            (RegistryRequest::Tombstones { offset, limit }, "tombstones"),
        ];
        for (req, expected_op) in cases {
            let encoded = serde_json::to_string(&req);
            prop_assert!(encoded.is_ok());
            if let Ok(json_str) = encoded {
                let val: Result<Value, _> = serde_json::from_str(&json_str);
                prop_assert!(val.is_ok());
                if let Ok(v) = val {
                    prop_assert_eq!(v.get("op").and_then(Value::as_str), Some(expected_op));
                }
                let decoded: Result<RegistryRequest, _> = serde_json::from_str(&json_str);
                prop_assert!(decoded.is_ok());
                if let Ok(roundtripped) = decoded {
                    prop_assert_eq!(roundtripped, req);
                }
            }
        }
    }

    /// `RegistryRequest` rejects unknown fields on deserialization (`deny_unknown_fields`).
    #[test]
    fn request_rejects_unknown_fields(
        extra_key in "[a-z]{5,12}",
        extra_val in arb_identifier(),
        length in any::<u64>(),
    ) {
        prop_assume!(extra_key != "op" && extra_key != "length");
        let payload = format!(
            "{{\"op\":\"publish\",\"length\":{length},\"{extra_key}\":\"{extra_val}\"}}"
        );
        let decoded: Result<RegistryRequest, _> = serde_json::from_str(&payload);
        prop_assert!(decoded.is_err());
    }

    /// `RegistryResponse::Records`, `Bundle`, `Tombstones`, and `Error` round-trip
    /// losslessly with their snake_case `status` discriminator tags and optional `total`
    /// omission behavior.
    #[test]
    fn response_core_variants_roundtrip(
        count in any::<u64>(),
        length in any::<u64>(),
        total in prop::option::of(any::<u64>()),
        code in arb_identifier(),
        message in arb_message(),
    ) {
        let cases = [
            (RegistryResponse::Records { count }, "records"),
            (RegistryResponse::Bundle { length }, "bundle"),
            (RegistryResponse::Tombstones { count, total }, "tombstones"),
            (RegistryResponse::Error { code, message }, "error"),
        ];
        for (resp, expected_status) in cases {
            let encoded = serde_json::to_string(&resp);
            prop_assert!(encoded.is_ok());
            if let Ok(json_str) = encoded {
                let val: Result<Value, _> = serde_json::from_str(&json_str);
                prop_assert!(val.is_ok());
                if let Ok(v) = val {
                    prop_assert_eq!(
                        v.get("status").and_then(Value::as_str),
                        Some(expected_status)
                    );
                    if expected_status == "tombstones" {
                        prop_assert_eq!(v.get("total").is_some(), total.is_some());
                    }
                }
                let decoded: Result<RegistryResponse, _> = serde_json::from_str(&json_str);
                prop_assert!(decoded.is_ok());
                if let Ok(roundtripped) = decoded {
                    prop_assert_eq!(roundtripped, resp);
                }
            }
        }
    }

    /// `RegistryResponse` rejects unknown fields and unknown `status` discriminators.
    #[test]
    fn response_rejects_unknown_fields_and_status(
        extra_key in "[a-z]{6,12}",
        unknown_status in "[a-z]{14,20}",
        count in any::<u64>(),
    ) {
        prop_assume!(extra_key != "status" && extra_key != "count");
        let with_extra = format!(
            "{{\"status\":\"records\",\"count\":{count},\"{extra_key}\":1}}"
        );
        let decoded_extra: Result<RegistryResponse, _> = serde_json::from_str(&with_extra);
        prop_assert!(decoded_extra.is_err());

        let with_bad_status = format!("{{\"status\":\"{unknown_status}\",\"count\":{count}}}");
        let decoded_bad: Result<RegistryResponse, _> = serde_json::from_str(&with_bad_status);
        prop_assert!(decoded_bad.is_err());
    }

    /// `RegistryNetError` preserves code/message/reason in `Display` and maps
    /// `anyhow::Error` into `RegistryNetError::Transport`.
    #[test]
    fn error_display_and_anyhow_conversion(
        code in arb_identifier(),
        message in arb_message(),
        invalid_reason in arb_message(),
        transport_msg in arb_identifier(),
    ) {
        let refused = RegistryNetError::Refused {
            code: code.clone(),
            message: message.clone(),
        };
        let refused_str = refused.to_string();
        prop_assert!(refused_str.contains(&code));
        prop_assert!(refused_str.contains(&message));

        let invalid = RegistryNetError::Invalid(invalid_reason.clone());
        let invalid_str = invalid.to_string();
        prop_assert!(invalid_str.contains(&invalid_reason));

        let transport: RegistryNetError = anyhow::anyhow!("{transport_msg}").into();
        let is_transport = matches!(transport, RegistryNetError::Transport(_));
        prop_assert!(is_transport);
        prop_assert!(transport.to_string().contains(&transport_msg));
    }
}
