//! Property-based and boundary audit tests for `id_worlds::program_registry_net`.
//!
//! Additive audit suite verifying wire-frame JSON round-trips for
//! `RegistryRequest` and `RegistryResponse`, `deny_unknown_fields` and
//! `json_unique` duplicate-key rejection, `skip_serializing_if` omission of
//! `None` fields, protocol framing constants, and `RegistryNetError`
//! formatting/conversion invariants.

use id_core::json_unique::from_slice_without_duplicate_keys;
use id_worlds::program_bundle::MAX_MANIFEST_BYTES;
use id_worlds::program_registry_net::{
    MAX_BUNDLE_FILE_BYTES, MAX_LIST_RECORDS, MAX_TOMBSTONES_PAGE, REGISTRY_ALPN, RegistryNetError,
    RegistryRequest, RegistryResponse,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_registry_request_json_roundtrip_and_optional_omission(
        author in prop::option::of("[0-9a-f]{64}"),
        name in prop::option::of("[a-z0-9_-]{1,32}"),
        content_hash in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        length in any::<u64>(),
        offset in prop::option::of(any::<u64>()),
        limit in prop::option::of(0usize..=MAX_TOMBSTONES_PAGE),
    ) {
        let requests = [
            RegistryRequest::List {
                author: author.clone(),
                name: name.clone(),
            },
            RegistryRequest::Fetch {
                content_hash: content_hash.clone(),
            },
            RegistryRequest::Publish { length },
            RegistryRequest::Unpublish {
                content_hash,
                signature,
            },
            RegistryRequest::Tombstones { offset, limit },
        ];

        for req in &requests {
            let bytes = match serde_json::to_vec(req) {
                Ok(b) => b,
                Err(err) => {
                    prop_assert!(false, "failed to serialize request: {err}");
                    return Ok(());
                }
            };
            let decoded: RegistryRequest = match from_slice_without_duplicate_keys(&bytes) {
                Ok(d) => d,
                Err(err) => {
                    prop_assert!(false, "failed to deserialize request: {err}");
                    return Ok(());
                }
            };
            prop_assert_eq!(&decoded, req);
        }

        // Verify skip_serializing_if omits None optional fields on List and Tombstones.
        let list_json = match serde_json::to_string(&RegistryRequest::List { author, name }) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "failed to serialize List: {err}");
                return Ok(());
            }
        };
        if let RegistryRequest::List {
            author: None,
            name: None,
        } = &requests[0]
        {
            prop_assert!(!list_json.contains("author"));
            prop_assert!(!list_json.contains("name"));
        }
    }

    #[test]
    fn prop_registry_response_json_roundtrip_and_optional_omission(
        count in any::<u64>(),
        length in any::<u64>(),
        total in prop::option::of(any::<u64>()),
        code in "[a-z_]{1,24}",
        message in "[a-zA-Z0-9 ._-]{0,64}",
    ) {
        let responses = [
            RegistryResponse::Records { count },
            RegistryResponse::Bundle { length },
            RegistryResponse::Tombstones { count, total },
            RegistryResponse::Error { code, message },
        ];

        for resp in &responses {
            let bytes = match serde_json::to_vec(resp) {
                Ok(b) => b,
                Err(err) => {
                    prop_assert!(false, "failed to serialize response: {err}");
                    return Ok(());
                }
            };
            let decoded: RegistryResponse = match from_slice_without_duplicate_keys(&bytes) {
                Ok(d) => d,
                Err(err) => {
                    prop_assert!(false, "failed to deserialize response: {err}");
                    return Ok(());
                }
            };
            prop_assert_eq!(&decoded, resp);
        }

        if total.is_none() {
            let tomb_json =
                match serde_json::to_string(&RegistryResponse::Tombstones { count, total: None }) {
                    Ok(s) => s,
                    Err(err) => {
                        prop_assert!(false, "failed to serialize Tombstones: {err}");
                        return Ok(());
                    }
                };
            prop_assert!(!tomb_json.contains("total"));
        }
    }

    #[test]
    fn prop_request_and_response_refuse_unknown_and_duplicate_keys(
        extra_key in "[a-z]{3,12}",
        length in any::<u64>(),
        count in any::<u64>(),
    ) {
        prop_assume!(extra_key != "op" && extra_key != "length" && extra_key != "status" && extra_key != "count");

        let unknown_req = format!(r#"{{"op":"publish","length":{length},"{extra_key}":1}}"#);
        prop_assert!(from_slice_without_duplicate_keys::<RegistryRequest>(unknown_req.as_bytes()).is_err());

        let dup_req = format!(r#"{{"op":"publish","length":{length},"length":{length}}}"#);
        prop_assert!(from_slice_without_duplicate_keys::<RegistryRequest>(dup_req.as_bytes()).is_err());

        let unknown_resp = format!(r#"{{"status":"records","count":{count},"{extra_key}":true}}"#);
        prop_assert!(from_slice_without_duplicate_keys::<RegistryResponse>(unknown_resp.as_bytes()).is_err());

        let dup_resp = format!(r#"{{"status":"records","count":{count},"count":{count}}}"#);
        prop_assert!(from_slice_without_duplicate_keys::<RegistryResponse>(dup_resp.as_bytes()).is_err());
    }

    #[test]
    fn prop_registry_net_error_display_and_anyhow_conversion(
        code in "[a-z_]{1,20}",
        message in "[a-zA-Z0-9 _.-]{1,48}",
    ) {
        let refused = RegistryNetError::Refused {
            code: code.clone(),
            message: message.clone(),
        };
        let rendered = format!("{refused}");
        prop_assert!(rendered.contains(&code));
        prop_assert!(rendered.contains(&message));

        let invalid = RegistryNetError::Invalid(message.clone());
        let invalid_rendered = format!("{invalid}");
        prop_assert!(invalid_rendered.contains(&message));

        let transport: RegistryNetError = anyhow::anyhow!("{message}").into();
        prop_assert!(matches!(transport, RegistryNetError::Transport(_)));
        let transport_rendered = format!("{transport}");
        prop_assert!(transport_rendered.contains(&message));
    }
}

#[test]
fn protocol_constants_and_limits_are_sane() {
    assert_eq!(REGISTRY_ALPN, b"/id-program-registry/1");
    assert_eq!(
        MAX_BUNDLE_FILE_BYTES,
        id_caps::world_limits::MAX_WORLD_MODULE_BYTES + MAX_MANIFEST_BYTES + 8 * 1024
    );
    assert_eq!(MAX_LIST_RECORDS, 100_000);
    assert!(MAX_TOMBSTONES_PAGE > 0);
}

#[test]
fn u64_max_wire_boundaries_roundtrip_cleanly() -> Result<(), Box<dyn std::error::Error>> {
    let req = RegistryRequest::Tombstones {
        offset: Some(u64::MAX),
        limit: Some(MAX_TOMBSTONES_PAGE),
    };
    let req_bytes = serde_json::to_vec(&req)?;
    let req_back: RegistryRequest = from_slice_without_duplicate_keys(&req_bytes)?;
    assert_eq!(req_back, req);

    let resp = RegistryResponse::Tombstones {
        count: u64::MAX,
        total: Some(u64::MAX),
    };
    let resp_bytes = serde_json::to_vec(&resp)?;
    let resp_back: RegistryResponse = from_slice_without_duplicate_keys(&resp_bytes)?;
    assert_eq!(resp_back, resp);

    assert!(from_slice_without_duplicate_keys::<RegistryRequest>(br#"{"op":"unknown"}"#).is_err());
    assert!(
        from_slice_without_duplicate_keys::<RegistryResponse>(br#"{"status":"unknown"}"#).is_err()
    );
    Ok(())
}
