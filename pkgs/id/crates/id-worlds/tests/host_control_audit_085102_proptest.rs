//! Additive property-based audit tests for `id_worlds::host_control`
//! (batch `20261228-085102`, `Refs #20785`).
//!
//! Covers:
//! 1. `parse_source` 32-byte hex round-trip (lowercase & uppercase) and strict
//!    rejection of wrong-length or non-hex inputs.
//! 2. `ControlRequest` JSON round-trip and custom `Deserialize` rejection of
//!    unknown fields on both unit variants (`list`, `replica_list`) and struct
//!    variants.
//! 3. `ControlResponse` optional-field omission, `deny_unknown_fields`, and
//!    `socket_path` suffix invariants.

#![cfg(unix)]

use std::fmt::Write as _;
use std::path::Path;

use id_worlds::host_control::{
    CONTROL_SOCKET_NAME, ControlRequest, ControlResponse, parse_source, socket_path,
};
use proptest::prelude::*;
use serde_json::json;

fn to_hex(bytes: &[u8; 32], upper: bool) -> String {
    let mut out = String::with_capacity(64);
    for &b in bytes {
        let _ = if upper {
            write!(&mut out, "{b:02X}")
        } else {
            write!(&mut out, "{b:02x}")
        };
    }
    out
}

proptest! {
    #[test]
    fn parse_source_roundtrips_32_byte_hex_and_rejects_malformed(
        raw in prop::array::uniform32(any::<u8>()),
        bad_len in 0usize..=63usize,
        bad_extra in 1usize..=16usize,
    ) {
        let lower = to_hex(&raw, false);
        let upper = to_hex(&raw, true);

        let Ok(parsed_lower) = parse_source(&lower) else {
            return Err(TestCaseError::fail("parse_source rejected valid lowercase hex"));
        };
        prop_assert_eq!(parsed_lower, raw);

        let Ok(parsed_upper) = parse_source(&upper) else {
            return Err(TestCaseError::fail("parse_source rejected valid uppercase hex"));
        };
        prop_assert_eq!(parsed_upper, raw);

        // Too short
        prop_assert!(parse_source(&lower[..bad_len]).is_err());

        // Too long
        let mut too_long = lower.clone();
        too_long.push_str(&"0".repeat(bad_extra));
        prop_assert!(parse_source(&too_long).is_err());

        // Non-hex character in 64-char string
        let mut non_hex = lower;
        non_hex.replace_range(0..1, "g");
        prop_assert!(parse_source(&non_hex).is_err());
    }

    #[test]
    fn control_request_serde_roundtrip_and_unit_variant_unknown_field_rejection(
        world in "[a-z][a-z0-9_-]{1,16}",
        actor in "[a-z][a-z0-9_-]{1,12}",
        extra_key in "[a-z][a-z0-9_]{1,10}",
        pinned in any::<bool>(),
        disk_bytes in prop::option::of(0u64..=10_000_000u64),
    ) {
        prop_assume!(extra_key != "op" && extra_key != "world" && extra_key != "actor");

        let cases = vec![
            ControlRequest::List,
            ControlRequest::Inspect { world: world.clone() },
            ControlRequest::Start { world: world.clone(), actor: actor.clone() },
            ControlRequest::Stop { world: world.clone(), actor: actor.clone() },
            ControlRequest::Archive { world: world.clone(), actor: actor.clone() },
            ControlRequest::Restore { world: world.clone(), actor: actor.clone() },
            ControlRequest::Adopt { world: world.clone(), actor: actor.clone() },
            ControlRequest::SetPinned { world: world.clone(), pinned },
            ControlRequest::SetDiskLimit { world: world.clone(), bytes: disk_bytes },
            ControlRequest::BindJurisdiction { world: world.clone(), jurisdiction: "eu".to_owned() },
        ];

        for req in cases {
            let Ok(encoded) = serde_json::to_string(&req) else {
                return Err(TestCaseError::fail("ControlRequest serialize failed"));
            };
            let Ok(decoded) = serde_json::from_str::<ControlRequest>(&encoded) else {
                return Err(TestCaseError::fail("ControlRequest deserialize failed"));
            };
            prop_assert_eq!(decoded, req);
        }

        // Unit variants `list` and `replica_list` must reject any extra field.
        for unit_op in ["list", "replica_list"] {
            let mut map = serde_json::Map::new();
            map.insert("op".to_owned(), json!(unit_op));
            map.insert(extra_key.clone(), json!("unexpected"));
            let val = serde_json::Value::Object(map);
            prop_assert!(serde_json::from_value::<ControlRequest>(val).is_err());
        }

        // Struct variant with unknown field must be rejected.
        let mut bad_inspect = serde_json::Map::new();
        bad_inspect.insert("op".to_owned(), json!("inspect"));
        bad_inspect.insert("world".to_owned(), json!(world));
        bad_inspect.insert(extra_key, json!(true));
        prop_assert!(
            serde_json::from_value::<ControlRequest>(serde_json::Value::Object(bad_inspect))
                .is_err()
        );
    }

    #[test]
    fn control_response_serde_and_socket_path_invariants(
        ok in any::<bool>(),
        err_msg in prop::option::of("[a-z0-9 _-]{1,24}"),
        root_seg in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let resp = ControlResponse {
            ok,
            error: err_msg.clone(),
            body: if ok { Some(json!({ "status": "ok" })) } else { None },
        };
        let Ok(val) = serde_json::to_value(&resp) else {
            return Err(TestCaseError::fail("ControlResponse to_value failed"));
        };
        let Some(obj) = val.as_object() else {
            return Err(TestCaseError::fail("ControlResponse did not serialize to object"));
        };
        prop_assert_eq!(obj.contains_key("error"), err_msg.is_some());
        prop_assert_eq!(obj.contains_key("body"), ok);

        let Ok(decoded) = serde_json::from_value::<ControlResponse>(val.clone()) else {
            return Err(TestCaseError::fail("ControlResponse roundtrip failed"));
        };
        prop_assert_eq!(decoded, resp);

        // Unknown field on ControlResponse must be refused.
        let mut with_extra = obj.clone();
        with_extra.insert("unexpected_field".to_owned(), json!(1));
        prop_assert!(
            serde_json::from_value::<ControlResponse>(serde_json::Value::Object(with_extra))
                .is_err()
        );

        let root_str = format!("/var/lib/{root_seg}");
        let sock = socket_path(Path::new(&root_str));
        prop_assert_eq!(
            sock.file_name().and_then(|n| n.to_str()),
            Some(CONTROL_SOCKET_NAME)
        );
        prop_assert_eq!(sock.parent(), Some(Path::new(&root_str)));
    }
}
