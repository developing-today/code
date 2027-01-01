//! Property-based edge-case tests for [`id_worlds::world_net`].
//!
//! Exercises pure protocol-layer framing and reply validation in `world_net`:
//! `route_frame` world-binding precedence and non-object passthrough,
//! `WorldClient::parse_module_info_reply` strict schema validation, malformed
//! field type rejection, and non-`module_info` error message fallback.

use id_worlds::world::ModuleProvenance;
use id_worlds::world_net::{WORLD_ALPN, WorldClient, WorldModuleInfo, route_frame};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

proptest! {
    #[test]
    fn route_frame_bound_world_overrides_or_inserts_world_preserving_other_keys(
        bound_world in "[a-zA-Z0-9_.:-]{1,32}",
        prior_world in prop_oneof![
            Just(None),
            "[a-zA-Z0-9_.:-]{0,32}".prop_map(|s| Some(Value::String(s))),
            any::<i64>().prop_map(|n| Some(json!(n))),
            any::<bool>().prop_map(|b| Some(Value::Bool(b))),
            Just(Some(Value::Null)),
        ],
        extra_keys in proptest::collection::vec(("[a-z]{1,8}", "[a-z0-9 ]{0,16}"), 0..=8),
    ) {
        let mut obj = Map::new();
        for (k, v) in &extra_keys {
            if k != "world" {
                obj.insert(k.clone(), Value::String(v.clone()));
            }
        }
        if let Some(pw) = prior_world {
            obj.insert("world".to_owned(), pw);
        }

        let input = Value::Object(obj.clone());
        let routed_str = route_frame(&input, Some(&bound_world));
        let parsed: Value = serde_json::from_str(&routed_str)
            .map_err(|err| TestCaseError::fail(format!("route_frame produced invalid JSON: {err}")))?;
        let Some(parsed_obj) = parsed.as_object() else {
            return Err(TestCaseError::fail("expected JSON object from route_frame"));
        };

        prop_assert_eq!(
            parsed_obj.get("world").and_then(Value::as_str),
            Some(bound_world.as_str())
        );
        for (k, v) in &obj {
            if k != "world" {
                prop_assert_eq!(parsed_obj.get(k), Some(v));
            }
        }
    }

    #[test]
    fn route_frame_none_or_non_object_passes_through_unchanged(
        bound_world in "[a-zA-Z0-9_-]{1,24}",
        scalar_str in "[a-z0-9 _-]{0,24}",
        scalar_num in any::<i64>(),
        scalar_bool in any::<bool>(),
    ) {
        let obj = json!({"type": "ping", "world": scalar_str, "n": scalar_num});
        prop_assert_eq!(route_frame(&obj, None), obj.to_string());

        let non_objects = [
            Value::Null,
            Value::Bool(scalar_bool),
            json!(scalar_num),
            Value::String(scalar_str),
            json!([1, "two", scalar_bool]),
        ];
        for frame in &non_objects {
            prop_assert_eq!(route_frame(frame, None), frame.to_string());
            prop_assert_eq!(route_frame(frame, Some(&bound_world)), frame.to_string());
        }
    }

    #[test]
    fn parse_module_info_reply_valid_frames_round_trip(
        world_id in "[a-zA-Z0-9_.:-]{1,32}",
        current_sequence in any::<u64>(),
        hash_mode in prop_oneof![
            Just(0u8),
            Just(1u8),
            "[0-9a-f]{64}".prop_map(|_| 2u8),
        ],
        hash_val in "[0-9a-f]{64}",
        prov_mode in 0u8..3,
    ) {
        prop_assert_eq!(WORLD_ALPN, b"/id-world/1");

        let mut obj = Map::new();
        obj.insert("type".to_owned(), json!("module_info"));
        obj.insert("world_id".to_owned(), json!(world_id));
        obj.insert("current_sequence".to_owned(), json!(current_sequence));

        let expected_hash = match hash_mode {
            0 => None,
            1 => {
                obj.insert("active_module_hash".to_owned(), Value::Null);
                None
            }
            _ => {
                obj.insert("active_module_hash".to_owned(), json!(hash_val));
                Some(hash_val.clone())
            }
        };

        let expected_prov = match prov_mode {
            0 => None,
            1 => {
                obj.insert("active_module_provenance".to_owned(), Value::Null);
                None
            }
            _ => {
                let prov_val = serde_json::to_value(&ModuleProvenance::Artifact).map_err(|err| {
                    TestCaseError::fail(format!("failed to serialize Artifact provenance: {err}"))
                })?;
                obj.insert("active_module_provenance".to_owned(), prov_val);
                Some(ModuleProvenance::Artifact)
            }
        };

        let reply = Value::Object(obj);
        let parsed = WorldClient::parse_module_info_reply(&reply)
            .map_err(|err| TestCaseError::fail(format!("valid reply rejected: {err}")))?;

        prop_assert_eq!(
            parsed,
            WorldModuleInfo {
                world_id,
                active_module_hash: expected_hash,
                active_module_provenance: expected_prov,
                current_sequence,
            }
        );
    }

    #[test]
    fn parse_module_info_reply_rejects_non_string_active_module_hash(
        world_id in "[a-z0-9_-]{1,16}",
        seq in any::<u64>(),
        bad_kind in 0u8..4,
    ) {
        let (bad_val, expected_label) = match bad_kind {
            0 => (Value::Bool(true), "boolean"),
            1 => (json!(42), "number"),
            2 => (json!(["a"]), "array"),
            _ => (json!({"k": "v"}), "object"),
        };
        let reply = json!({
            "type": "module_info",
            "world_id": world_id,
            "current_sequence": seq,
            "active_module_hash": bad_val,
        });
        let Err(err) = WorldClient::parse_module_info_reply(&reply) else {
            return Err(TestCaseError::fail("non-string active_module_hash must error"));
        };
        let msg = err.to_string();
        prop_assert!(msg.contains("malformed active_module_hash"));
        prop_assert!(msg.contains(expected_label));
    }

    #[test]
    fn parse_module_info_reply_rejects_missing_or_invalid_required_fields(
        world_id in "[a-z0-9_-]{1,16}",
        seq in any::<u64>(),
        case_idx in 0u8..5,
    ) {
        let reply = match case_idx {
            0 => json!({"type": "module_info", "current_sequence": seq}),
            1 => json!({"type": "module_info", "world_id": 123, "current_sequence": seq}),
            2 => json!({"type": "module_info", "world_id": world_id}),
            3 => json!({"type": "module_info", "world_id": world_id, "current_sequence": -1}),
            _ => json!({
                "type": "module_info",
                "world_id": world_id,
                "current_sequence": seq,
                "active_module_provenance": 999
            }),
        };
        prop_assert!(WorldClient::parse_module_info_reply(&reply).is_err());
    }

    #[test]
    fn parse_module_info_reply_non_module_info_uses_message_or_fallback(
        other_type in "[a-z_]{1,16}",
        maybe_msg in prop::option::of("[a-zA-Z0-9 _.:-]{1,40}"),
    ) {
        prop_assume!(other_type != "module_info");
        let reply = match &maybe_msg {
            Some(msg) => json!({"type": other_type, "message": msg}),
            None => json!({"type": other_type}),
        };
        let Err(err) = WorldClient::parse_module_info_reply(&reply) else {
            return Err(TestCaseError::fail("non-module_info reply must error"));
        };
        let expected = maybe_msg.as_deref().unwrap_or("unexpected reply from host");
        let err_str = err.to_string();
        prop_assert_eq!(err_str.as_str(), expected);
    }
}
