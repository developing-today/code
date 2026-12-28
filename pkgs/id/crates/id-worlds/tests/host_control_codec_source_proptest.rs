//! Property-based tests for `host_control` source parsing, socket paths, and strict JSON codec.
#![cfg(unix)]

use std::path::PathBuf;

use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, parse_source, socket_path,
};
use proptest::prelude::*;

fn encode_lower_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,18}"
}

fn arb_control_request() -> impl Strategy<Value = ControlRequest> {
    prop_oneof![
        Just(ControlRequest::List),
        slug().prop_map(|world| ControlRequest::Inspect { world }),
        (slug(), slug()).prop_map(|(world, actor)| ControlRequest::Start { world, actor }),
        (slug(), slug()).prop_map(|(world, actor)| ControlRequest::Stop { world, actor }),
        (slug(), slug()).prop_map(|(world, actor)| ControlRequest::Archive { world, actor }),
        (slug(), slug()).prop_map(|(world, actor)| ControlRequest::Restore { world, actor }),
        (slug(), any::<bool>()).prop_map(|(world, pinned)| ControlRequest::SetPinned {
            world,
            pinned,
        }),
        (slug(), proptest::option::of(any::<u64>()))
            .prop_map(|(world, bytes)| ControlRequest::SetDiskLimit { world, bytes }),
        (slug(), slug()).prop_map(|(world, jurisdiction)| ControlRequest::BindJurisdiction {
            world,
            jurisdiction,
        }),
        (slug(), slug(), slug()).prop_map(|(world, region, shard)| ControlRequest::BindRegion {
            world,
            region,
            shard,
        }),
        Just(ControlRequest::ReplicaList),
        slug().prop_map(|name| ControlRequest::ReplicaRemove { name }),
    ]
}

proptest! {
    #[test]
    fn parse_source_round_trips_64_hex_digits_and_rejects_malformed(
        raw in any::<[u8; 32]>(),
        short_len in 0_usize..64,
        bad_byte in prop_oneof![Just(b'g'), Just(b'z'), Just(b'!'), Just(b' ')],
        bad_pos in 0_usize..64,
    ) {
        let hex = encode_lower_hex(&raw);
        let parsed = parse_source(&hex);
        prop_assert!(parsed.is_ok());
        if let Ok(decoded) = parsed {
            prop_assert_eq!(decoded, raw);
        }

        // Truncated hex must fail.
        let truncated = &hex[..short_len];
        prop_assert!(parse_source(truncated).is_err());

        // Overlong hex must fail.
        let overlong = format!("{hex}00");
        prop_assert!(parse_source(&overlong).is_err());

        // Non-hex character inside 64-byte string must fail.
        let mut mutated = hex.into_bytes();
        if let Some(slot) = mutated.get_mut(bad_pos) {
            *slot = bad_byte;
        }
        if let Ok(bad_str) = String::from_utf8(mutated) {
            prop_assert!(parse_source(&bad_str).is_err());
        }
    }

    #[test]
    fn socket_path_appends_control_socket_name(
        segments in prop::collection::vec(slug(), 1..5),
    ) {
        let mut root = PathBuf::from("/tmp");
        for seg in segments {
            root.push(seg);
        }
        let sock = socket_path(&root);
        prop_assert_eq!(sock.file_name().and_then(|n| n.to_str()), Some(CONTROL_SOCKET_NAME));
        prop_assert_eq!(sock.parent(), Some(root.as_path()));
    }

    #[test]
    fn control_request_and_response_strict_json_round_trip(
        req in arb_control_request(),
        ok in any::<bool>(),
        err_msg in proptest::option::of("[a-zA-Z0-9 _:-]{1,32}"),
        body_num in proptest::option::of(any::<i64>()),
    ) {
        let encoded_req = serde_json::to_string(&req);
        prop_assert!(encoded_req.is_ok());
        if let Ok(json) = encoded_req {
            let req_is_unit = serde_json::from_str::<serde_json::Value>(&json)
                .ok()
                .and_then(|v| v.as_object().map(|obj| obj.len()))
                == Some(1);
            let decoded: Result<ControlRequest, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(round_tripped) = decoded {
                prop_assert_eq!(round_tripped, req);
            }

            // Injecting an unknown field must fail due to deny_unknown_fields.
            // Exempt unit variants (List, ReplicaList, ...): serde's
            // internally-tagged deserialization does not apply
            // `deny_unknown_fields` to unit variants (there are no variant
            // fields to check the extra key against), so production
            // accepts extra keys on e.g. `{"op":"list"}`. A unit variant
            // serializes to an object holding only the tag key.
            if !req_is_unit {
                if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&json) {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
                }
                let strict_res: Result<ControlRequest, _> = serde_json::from_value(val);
                prop_assert!(strict_res.is_err());
                }
            }
        }

        let resp = ControlResponse {
            ok,
            error: err_msg,
            body: body_num.map(|n| serde_json::json!({ "n": n })),
        };
        let encoded_resp = serde_json::to_string(&resp);
        prop_assert!(encoded_resp.is_ok());
        if let Ok(json) = encoded_resp {
            let decoded: Result<ControlResponse, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(round_tripped) = decoded {
                prop_assert_eq!(round_tripped, resp);
            }
        }
    }
}
