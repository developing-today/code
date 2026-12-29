#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{SceneNode, SceneShape, SceneSurface, WorldSurface};

fn node(id: &str, shape: SceneShape) -> SceneNode {
    SceneNode {
        id: id.to_owned(),
        label: format!("Node {id}"),
        shape,
        position: [0.0, 1.0, 2.0],
        size: [1.0, 1.0, 1.0],
    }
}

#[test]
fn scene_surface_validates_shapes_duplicates_and_sizes() {
    assert_eq!(SceneShape::Box.as_str(), "box");
    assert_eq!(SceneShape::Sphere.as_str(), "sphere");
    assert_eq!(SceneShape::Plane.as_str(), "plane");
    assert_eq!(SceneShape::Point.as_str(), "point");

    let ok = SceneSurface {
        version: 1,
        title: Some("Room".to_owned()),
        nodes: vec![node("n1", SceneShape::Box), node("n2", SceneShape::Sphere)],
    };
    assert!(ok.validate().is_ok());
    let text = WorldSurface::Scene(ok.clone()).text_projection();
    assert!(text.contains("Room"));
    assert!(text.contains("box"));
    assert!(text.contains("sphere"));

    let mut dup = ok.clone();
    dup.nodes.push(node("n1", SceneShape::Point));
    assert!(dup.validate().is_err());

    let mut zero_size = ok.clone();
    zero_size.nodes[0].size = [0.0, 1.0, 1.0];
    assert!(zero_size.validate().is_err());

    let mut nan_pos = ok;
    nan_pos.nodes[0].position = [f64::NAN, 0.0, 0.0];
    assert!(nan_pos.validate().is_err());
}
