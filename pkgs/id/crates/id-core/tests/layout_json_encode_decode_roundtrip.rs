#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::layout::{LayoutNode, PRESET_NAMES, decode, encode, preset};

#[test]
fn encode_and_decode_roundtrip_all_presets() {
    for name in PRESET_NAMES {
        let original = preset(name).unwrap();
        let json = encode(&original);
        let decoded = decode(&json).unwrap();
        assert_eq!(decoded, original, "roundtrip mismatch for preset {name}");
    }
}

#[test]
fn decode_applies_side_weight_and_tab_label_defaults() {
    let side_json = r#"{
        "kind": "side_panel",
        "sides": [{"pos": "left", "node": {"kind": "leaf", "slot_id": "nav"}}],
        "center": {"kind": "leaf", "slot_id": "main"}
    }"#;
    let decoded_side = decode(side_json).unwrap();
    match decoded_side {
        LayoutNode::SidePanel { sides, .. } => {
            assert_eq!(sides.len(), 1);
            assert_eq!(sides[0].weight, 20);
        }
        other => panic!("expected SidePanel, got {other:?}"),
    }

    let tabs_json = r#"{
        "kind": "tabs",
        "tabs": [{"id": "tab-a", "node": {"kind": "leaf", "slot_id": "s1"}}]
    }"#;
    let decoded_tabs = decode(tabs_json).unwrap();
    match decoded_tabs {
        LayoutNode::Tabs { tabs, .. } => {
            assert_eq!(tabs.len(), 1);
            assert_eq!(tabs[0].label, "tab-a");
        }
        other => panic!("expected Tabs, got {other:?}"),
    }
}
