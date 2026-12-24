//! Integration contract tests for `id_worlds::world_net` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_worlds::world_net::{WORLD_ALPN, WorldModuleInfo, route_frame};
use serde_json::{Value, json};

#[test]
fn world_alpn_and_route_frame_binding_contract() {
    assert_eq!(WORLD_ALPN, b"/id-world/1");

    // Bound world overrides any existing `world` key in object frames.
    let frame = json!({"op": "move", "world": "attacker-world", "seq": 1});
    let routed: Value = serde_json::from_str(&route_frame(&frame, Some("bound-world"))).unwrap();
    assert_eq!(routed["world"], "bound-world");
    assert_eq!(routed["op"], "move");

    // When world is None, frame passes through unchanged.
    let passthrough: Value = serde_json::from_str(&route_frame(&frame, None)).unwrap();
    assert_eq!(passthrough, frame);

    // Non-object frames pass through unchanged even when a world is bound.
    let arr = json!([1, 2, 3]);
    assert_eq!(route_frame(&arr, Some("bound-world")), arr.to_string());

    let info = WorldModuleInfo {
        world_id: String::from("w1"),
        active_module_hash: None,
        active_module_provenance: None,
        current_sequence: 0,
    };
    assert_eq!(info.world_id, "w1");
}
