#![cfg(feature = "accesskit-preview")]
#![allow(clippy::unwrap_used)]

//! Headless evidence for initial AccessKit tree shape, not a platform test.

use accesskit::{NodeId, Role, TreeId};
use id_render::accesskit_preview::initial_tree;
use id_render::tooling::{Artefact, TargetOutcome, TargetPlan, preview};

#[test]
fn accesskit_preview_keeps_order_and_named_controls_without_live_focus() {
    let fixture = r#"<document version="1"><page title="Settings">
        <heading level="1">Settings</heading>
        <form action="save"><button action="save">Save</button></form>
    </page></document>"#;
    let result = preview(fixture, &[TargetPlan::new("mac")]).unwrap();
    let artifact = match result.outcome("mac").unwrap() {
        TargetOutcome::Rendered { artefact: Artefact::Native(artifact), .. } => artifact,
        other => unreachable!("unexpected result: {other:?}"),
    };
    let update = initial_tree(artifact);
    assert_eq!(update.tree_id, TreeId::ROOT);
    assert_eq!(update.tree.unwrap().root, NodeId(0));
    assert_eq!(update.focus, NodeId(0));
    assert_eq!(update.nodes.len(), 5);
    assert_eq!(update.nodes[0].1.children(), [NodeId(1)]);
    assert_eq!(update.nodes[1].1.children(), [NodeId(2), NodeId(3)]);
    assert_eq!(update.nodes[2].1.role(), Role::Heading);
    assert_eq!(update.nodes[2].1.label(), Some("Settings"));
    assert_eq!(update.nodes[3].1.children(), [NodeId(4)]);
    assert_eq!(update.nodes[4].1.role(), Role::Button);
    assert_eq!(update.nodes[4].1.label(), Some("Save"));
}
