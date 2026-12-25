#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{
    MAX_SCENE_EXTENT, MAX_SCENE_NODES, SceneNode, SceneShape, SceneSurface,
};

fn node(i: usize) -> SceneNode {
    SceneNode {
        id: format!("n-{i}"),
        label: format!("Label {i}"),
        shape: SceneShape::Point,
        position: [0.0, 0.0, 0.0],
        size: [1.0, 1.0, 1.0],
    }
}

#[test]
fn scene_surface_enforces_version_empty_node_cap_and_extent_bounds() {
    let bad_ver = SceneSurface {
        version: 2,
        title: None,
        nodes: vec![node(0)],
    };
    assert!(bad_ver.validate().is_err());

    let empty = SceneSurface {
        version: 1,
        title: None,
        nodes: vec![],
    };
    assert!(empty.validate().is_err());

    let too_many = SceneSurface {
        version: 1,
        title: None,
        nodes: (0..=MAX_SCENE_NODES).map(node).collect(),
    };
    assert!(too_many.validate().is_err());

    let mut out_of_extent = SceneSurface {
        version: 1,
        title: None,
        nodes: vec![node(0)],
    };
    out_of_extent.nodes[0].position = [MAX_SCENE_EXTENT + 1.0, 0.0, 0.0];
    assert!(out_of_extent.validate().is_err());
}
