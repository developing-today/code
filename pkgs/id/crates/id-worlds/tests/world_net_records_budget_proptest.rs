//! Property-based tests for `id_worlds::world_net` frame routing, `WORLD_ALPN`,
//! `WorldModuleInfo`, and length-prefixed binary/text frame encoding invariants.
//!
//! Refs #20785.

#![allow(missing_docs)]

use id_worlds::frames::{
    Decoded, FrameBuffer, MAX_FRAME_BYTES, encode_frame, mark_binary_frame, unmark_binary_frame,
};
use id_worlds::world_net::{WORLD_ALPN, WorldModuleInfo, route_frame};
use proptest::prelude::*;
use serde_json::{Map, Value};

fn non_world_key() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,12}".prop_filter("key must not be 'world'", |k| k != "world")
}

fn world_name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{1,32}"
}

fn simple_json_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(Value::from),
        "[a-zA-Z0-9 _.-]{0,24}".prop_map(Value::String),
    ]
}

fn non_object_json() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(Value::from),
        "[a-zA-Z0-9 _.-]{0,24}".prop_map(Value::String),
        prop::collection::vec(simple_json_value(), 0..6).prop_map(Value::Array),
    ]
}

proptest! {
    #[test]
    fn route_frame_injects_or_overrides_world_and_preserves_other_keys(
        entries in prop::collection::vec((non_world_key(), simple_json_value()), 0..8),
        prior_world in prop::option::of(world_name()),
        bound_world in world_name(),
    ) {
        let mut obj = Map::new();
        for (k, v) in entries {
            obj.insert(k, v);
        }
        if let Some(prev) = prior_world {
            obj.insert("world".to_owned(), Value::String(prev));
        }
        let input = Value::Object(obj.clone());

        let routed_str = route_frame(&input, Some(&bound_world));
        let parsed: Result<Value, _> = serde_json::from_str(&routed_str);
        prop_assert!(parsed.is_ok(), "route_frame must emit valid JSON");
        if let Ok(Value::Object(out_map)) = parsed {
            prop_assert_eq!(out_map.get("world"), Some(&Value::String(bound_world)));
            for (k, v) in &obj {
                if k != "world" {
                    prop_assert_eq!(out_map.get(k), Some(v));
                }
            }
        } else {
            prop_assert!(false, "routed object frame must remain a JSON object");
        }

        // None passes through unchanged.
        let passthrough_str = route_frame(&input, None);
        prop_assert_eq!(passthrough_str, input.to_string());
    }

    #[test]
    fn route_frame_leaves_non_object_values_unchanged(
        value in non_object_json(),
        world in prop::option::of(world_name()),
    ) {
        let routed = route_frame(&value, world.as_deref());
        prop_assert_eq!(routed, value.to_string());
    }

    #[test]
    fn binary_frame_marker_roundtrips_arbitrary_bytes(
        payload in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let marked = mark_binary_frame(&payload);
        prop_assert_eq!(unmark_binary_frame(&marked), Some(payload.as_slice()));
    }

    #[test]
    fn encode_frame_and_frame_buffer_roundtrip_arbitrary_chunking(
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..256), 1..8),
        chunk_size in 1_usize..64_usize,
    ) {
        let mut wire = Vec::new();
        for payload in &payloads {
            let encoded = encode_frame(payload);
            prop_assert!(encoded.is_ok(), "small payload must encode cleanly");
            if let Ok(bytes) = encoded {
                wire.extend_from_slice(&bytes);
            }
        }

        let mut buffer = FrameBuffer::default();
        let mut decoded = Vec::new();
        for chunk in wire.chunks(chunk_size) {
            buffer.push(chunk);
            while let Some(item) = buffer.next_frame() {
                match item {
                    Decoded::Frame(frame) => decoded.push(frame),
                    Decoded::Oversized => prop_assert!(false, "valid frame must not be oversized"),
                }
            }
        }
        prop_assert_eq!(decoded, payloads);
    }

    #[test]
    fn frame_buffer_flags_oversized_length_prefix(
        excess in 1_u32..4096_u32,
    ) {
        if let Ok(max_u32) = u32::try_from(MAX_FRAME_BYTES) {
            let oversized_len = max_u32.saturating_add(excess);
            if usize::try_from(oversized_len).is_ok_and(|n| n > MAX_FRAME_BYTES) {
                let mut buffer = FrameBuffer::default();
                buffer.push(&oversized_len.to_be_bytes());
                let outcome = buffer.next_frame();
                prop_assert!(matches!(outcome, Some(Decoded::Oversized)), "expected Some");
            }
        }
    }

    #[test]
    fn world_module_info_eq_clone_and_debug_invariants(
        world_id in world_name(),
        hash in prop::option::of("[0-9a-f]{16,64}"),
        seq in any::<u64>(),
    ) {
        let info = WorldModuleInfo {
            world_id: world_id.clone(),
            active_module_hash: hash.clone(),
            active_module_provenance: None,
            current_sequence: seq,
        };
        let cloned = info.clone();
        prop_assert_eq!(&info, &cloned);
        prop_assert_eq!(info.world_id.as_str(), world_id.as_str());
        prop_assert_eq!(&info.active_module_hash, &hash);
        prop_assert_eq!(info.current_sequence, seq);
        { let __prop_ok = (!format!("{info:?}").is_empty()); prop_assert!(__prop_ok); };
    }
}

#[test]
fn world_alpn_matches_v1_contract() {
    assert_eq!(WORLD_ALPN, b"/id-world/1");
}
