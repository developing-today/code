//! Property-based invariants for `id_worlds::world_net`.
//!
//! Covers `WORLD_ALPN`, `route_frame` world-binding precedence and pass-through
//! semantics, and `WorldClient::parse_module_info_reply` strict validated-reply
//! contract (#6669 / #6633).

use id_worlds::world_net::{WORLD_ALPN, WorldClient, WorldModuleInfo, route_frame};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

fn arb_identifier() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,28}"
}

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

#[test]
fn world_alpn_matches_contract() {
    assert_eq!(WORLD_ALPN, b"/id-world/1");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// When a session is bound to `Some(bound_world)`, `route_frame` overwrites any
    /// existing `world` key in an object frame while preserving all other fields.
    #[test]
    fn route_frame_bound_world_wins_and_preserves_other_fields(
        bound_world in arb_identifier(),
        spoofed_world in arb_identifier(),
        extra_key in "[a-z]{4,12}",
        extra_val in arb_identifier(),
    ) {
        prop_assume!(extra_key != "world");
        let mut obj = Map::new();
        obj.insert("world".to_owned(), Value::String(spoofed_world));
        obj.insert(extra_key.clone(), Value::String(extra_val.clone()));
        let frame = Value::Object(obj);

        let routed_str = route_frame(&frame, Some(&bound_world));
        let parsed: Result<Value, _> = serde_json::from_str(&routed_str);
        prop_assert!(parsed.is_ok());
        if let Ok(v) = parsed {
            prop_assert_eq!(v.get("world").and_then(Value::as_str), Some(bound_world.as_str()));
            prop_assert_eq!(v.get(&extra_key).and_then(Value::as_str), Some(extra_val.as_str()));
        }
    }

    /// When `world` is `None`, or when `frame` is not a JSON object, `route_frame`
    /// returns `frame.to_string()` unchanged.
    #[test]
    fn route_frame_unbound_or_non_object_passes_through(
        bound_world in arb_identifier(),
        key in "[a-z]{4,12}",
        val in arb_identifier(),
        scalar_num in -10_000_i64..=10_000_i64,
    ) {
        let obj_frame = json!({ key: val });
        prop_assert_eq!(route_frame(&obj_frame, None), obj_frame.to_string());

        let non_objects = [
            Value::Null,
            Value::Bool(true),
            Value::Number(scalar_num.into()),
            Value::String(bound_world.clone()),
            json!([1, 2, 3]),
        ];
        for non_obj in non_objects {
            prop_assert_eq!(route_frame(&non_obj, Some(&bound_world)), non_obj.to_string());
        }
    }

    /// `WorldClient::parse_module_info_reply` parses valid `module_info` frames with
    /// absent, `null`, or string `active_module_hash` and preserves all fields losslessly.
    #[test]
    fn parse_module_info_reply_valid_roundtrip(
        world_id in arb_identifier(),
        active_module_hash in prop::option::of(arb_hex_hash()),
        current_sequence in any::<u64>(),
        include_null_hash in any::<bool>(),
    ) {
        let mut obj = Map::new();
        obj.insert("type".to_owned(), Value::String("module_info".to_owned()));
        obj.insert("world_id".to_owned(), Value::String(world_id.clone()));
        obj.insert("current_sequence".to_owned(), Value::Number(current_sequence.into()));
        match &active_module_hash {
            Some(h) => {
                obj.insert("active_module_hash".to_owned(), Value::String(h.clone()));
            }
            None if include_null_hash => {
                obj.insert("active_module_hash".to_owned(), Value::Null);
            }
            None => {}
        }

        let res = WorldClient::parse_module_info_reply(&Value::Object(obj));
        prop_assert!(res.is_ok(), "valid module_info failed: {:?}", res.err());
        if let Ok(info) = res {
            prop_assert_eq!(
                info,
                WorldModuleInfo {
                    world_id,
                    active_module_hash,
                    active_module_provenance: None,
                    current_sequence,
                }
            );
        }
    }

    /// `WorldClient::parse_module_info_reply` rejects mistyped `active_module_hash`,
    /// missing required fields (`world_id`, `current_sequence`), or non-`module_info`
    /// reply types (forwarding host `message` when present).
    #[test]
    fn parse_module_info_reply_rejects_malformed_frames(
        world_id in arb_identifier(),
        current_sequence in any::<u64>(),
        bad_num in any::<u64>(),
        err_msg in arb_identifier(),
    ) {
        // Mistyped active_module_hash (number/bool/array/object).
        for bad_hash in [
            Value::Bool(false),
            Value::Number(bad_num.into()),
            json!([]),
            json!({}),
        ] {
            let reply = json!({
                "type": "module_info",
                "world_id": world_id,
                "active_module_hash": bad_hash,
                "current_sequence": current_sequence,
            });
            prop_assert!(WorldClient::parse_module_info_reply(&reply).is_err());
        }

        // Missing world_id.
        let no_world = json!({
            "type": "module_info",
            "current_sequence": current_sequence,
        });
        prop_assert!(WorldClient::parse_module_info_reply(&no_world).is_err());

        // Missing current_sequence.
        let no_seq = json!({
            "type": "module_info",
            "world_id": world_id,
        });
        prop_assert!(WorldClient::parse_module_info_reply(&no_seq).is_err());

        // Error reply surfaces message.
        let err_reply = json!({
            "type": "error",
            "message": err_msg,
        });
        let err = WorldClient::parse_module_info_reply(&err_reply);
        prop_assert!(err.is_err());
        if let Err(e) = err {
            prop_assert!(e.to_string().contains(&err_msg));
        }
    }
}
