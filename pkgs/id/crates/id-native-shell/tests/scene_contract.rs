#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id::world_presentation::SceneShape;
use id_native_shell::scene::{SceneModel, example_scene, node_color};

#[test]
fn scene_model_and_node_color_are_deterministic_and_shape_keyed() {
    let model = SceneModel::from_surface(&example_scene());
    assert!(!model.nodes.is_empty());

    assert_eq!(
        node_color(SceneShape::Box, "dock"),
        node_color(SceneShape::Box, "dock")
    );
    assert_ne!(
        node_color(SceneShape::Box, "dock"),
        node_color(SceneShape::Sphere, "dock")
    );
}
