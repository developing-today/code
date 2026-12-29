//! Property-based integration tests for `id_worlds::world_net` (Refs #20785).

#![allow(missing_docs)]

use id_worlds::world_net::{HostFrame, WORLD_ALPN, WorldModuleInfo, route_frame};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,20}"
}

fn non_world_key_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,12}".prop_filter("not world key", |k| k != "world")
}

fn json_scalar_strategy() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(Value::from),
        "[a-zA-Z0-9 _-]{0,24}".prop_map(Value::String),
    ]
}

proptest! {
    #[test]
    fn route_frame_bound_world_overrides_existing_world_key(
        bound_world in world_name_strategy(),
        spoofed_world in world_name_strategy(),
        include_spoofed in any::<bool>(),
        entries in prop::collection::vec((non_world_key_strategy(), json_scalar_strategy()), 0..8),
    ) {
        let mut obj = Map::new();
        for (k, v) in &entries {
            obj.insert(k.clone(), v.clone());
        }
        if include_spoofed {
            obj.insert("world".to_owned(), Value::String(spoofed_world));
        }
        let frame = Value::Object(obj.clone());

        let routed_str = route_frame(&frame, Some(&bound_world));
        let parsed: Value = match serde_json::from_str(&routed_str) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("parse routed frame: {err}"))),
        };
        let Some(parsed_obj) = parsed.as_object() else {
            return Err(TestCaseError::fail("routed object frame must remain a JSON object"));
        };

        prop_assert_eq!(parsed_obj.get("world"), Some(&Value::String(bound_world)));
        for (k, v) in &obj {
            if k != "world" {
                prop_assert_eq!(parsed_obj.get(k), Some(v));
            }
        }
    }

    #[test]
    fn route_frame_none_preserves_object_verbatim(
        entries in prop::collection::vec(("[a-z]{1,8}", json_scalar_strategy()), 0..8),
    ) {
        let mut obj = Map::new();
        for (k, v) in entries {
            obj.insert(k, v);
        }
        let frame = Value::Object(obj);
        let routed_str = route_frame(&frame, None);
        let parsed: Value = match serde_json::from_str(&routed_str) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("parse unrouted frame: {err}"))),
        };
        prop_assert_eq!(parsed, frame);
    }

    #[test]
    fn route_frame_non_object_values_pass_through_unchanged(
        scalar in json_scalar_strategy(),
        arr_elems in prop::collection::vec(json_scalar_strategy(), 0..6),
        bound_world in prop::option::of(world_name_strategy()),
    ) {
        let world_ref = bound_world.as_deref();
        let routed_scalar = route_frame(&scalar, world_ref);
        let parsed_scalar: Value = match serde_json::from_str(&routed_scalar) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("parse scalar: {err}"))),
        };
        prop_assert_eq!(parsed_scalar, scalar);

        let array = Value::Array(arr_elems);
        let routed_array = route_frame(&array, world_ref);
        let parsed_array: Value = match serde_json::from_str(&routed_array) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("parse array: {err}"))),
        };
        prop_assert_eq!(parsed_array, array);
    }

    #[test]
    fn world_module_info_host_frame_and_alpn_invariants(
        world_id in world_name_strategy(),
        active_module_hash in prop::option::of("[0-9a-f]{64}"),
        current_sequence in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assert_eq!(WORLD_ALPN, b"/id-world/1");

        let info = WorldModuleInfo {
            world_id: world_id.clone(),
            active_module_hash: active_module_hash.clone(),
            active_module_provenance: None,
            current_sequence,
        };
        prop_assert_eq!(info.clone(), info.clone());
        prop_assert_eq!(info.world_id, world_id);
        prop_assert_eq!(info.active_module_hash, active_module_hash);
        prop_assert_eq!(info.current_sequence, current_sequence);

        let json_frame = HostFrame::Json(json!({ "seq": current_sequence }));
        let bin_frame = HostFrame::Binary(payload);
        let json_frame_dbg = format!("{json_frame:?}");
        prop_assert!(!json_frame_dbg.is_empty(), "empty json frame debug");
        let bin_frame_dbg = format!("{bin_frame:?}");
        prop_assert!(!bin_frame_dbg.is_empty(), "empty binary frame debug");
    }
}
