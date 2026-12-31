//! Additive cross-platform `SceneModel` determinism & fallback parity tests
//! for `id-native-shell` (`Refs #12657`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bevy::prelude::Vec3;
use id::world_presentation::{SceneNode, SceneShape, SceneSurface, WorldSurface};
use id_native_shell::SessionView;
use id_native_shell::scene::{SceneModel, example_scene, node_color};

#[test]
fn example_scene_covers_closed_shape_set_in_document_order() {
    let surface = example_scene();
    let model = SceneModel::from_surface(&surface);

    assert_eq!(model.title.as_deref(), Some("Harbor"));
    assert!(!model.is_empty());
    assert_eq!(model.node_count(), 4);
    assert_eq!(model.count_by_shape(SceneShape::Plane), 1);
    assert_eq!(model.count_by_shape(SceneShape::Box), 1);
    assert_eq!(model.count_by_shape(SceneShape::Sphere), 1);
    assert_eq!(model.count_by_shape(SceneShape::Point), 1);

    let ordered_ids: Vec<&str> = model.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ordered_ids, vec!["water", "dock", "buoy", "beacon"]);

    let dock = model.node_by_id("dock").expect("dock node should exist");
    assert_eq!(dock.label, "Dock");
    assert_eq!(dock.shape, SceneShape::Box);
    assert!((dock.position - Vec3::new(0.0, 0.5, -4.0)).length() < 1e-4);
    assert!((dock.size - Vec3::new(8.0, 1.0, 3.0)).length() < 1e-4);
    assert!(model.node_by_id("missing-node").is_none());
}

#[test]
fn node_color_is_deterministic_and_separates_shape_families() {
    let first = node_color(SceneShape::Box, "dock");
    let second = node_color(SceneShape::Box, "dock");
    assert_eq!(first, second);

    let box_color = node_color(SceneShape::Box, "same-id");
    let sphere_color = node_color(SceneShape::Sphere, "same-id");
    let plane_color = node_color(SceneShape::Plane, "same-id");
    let point_color = node_color(SceneShape::Point, "same-id");

    assert_ne!(box_color, sphere_color);
    assert_ne!(box_color, plane_color);
    assert_ne!(box_color, point_color);
    assert_ne!(sphere_color, plane_color);
    assert_ne!(sphere_color, point_color);
    assert_ne!(plane_color, point_color);
}

#[test]
fn camera_framing_tracks_centroid_and_scales_with_scene_bounds() {
    let compact = SceneSurface {
        version: 1,
        title: Some("Compact".to_owned()),
        nodes: vec![
            SceneNode {
                id: "a".to_owned(),
                label: "A".to_owned(),
                shape: SceneShape::Box,
                position: [-2.0, 0.0, 0.0],
                size: [1.0, 1.0, 1.0],
            },
            SceneNode {
                id: "b".to_owned(),
                label: "B".to_owned(),
                shape: SceneShape::Sphere,
                position: [2.0, 4.0, 0.0],
                size: [1.0, 1.0, 1.0],
            },
        ],
    };
    let expanded = SceneSurface {
        version: 1,
        title: Some("Expanded".to_owned()),
        nodes: vec![
            SceneNode {
                id: "a".to_owned(),
                label: "A".to_owned(),
                shape: SceneShape::Box,
                position: [-20.0, 0.0, 0.0],
                size: [4.0, 4.0, 4.0],
            },
            SceneNode {
                id: "b".to_owned(),
                label: "B".to_owned(),
                shape: SceneShape::Sphere,
                position: [20.0, 4.0, 0.0],
                size: [4.0, 4.0, 4.0],
            },
        ],
    };

    let compact_model = SceneModel::from_surface(&compact);
    let expanded_model = SceneModel::from_surface(&expanded);

    assert!((compact_model.camera_target - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-4);
    assert!((expanded_model.camera_target - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-4);
    assert!(compact_model.camera_distance() >= 2.5);
    assert!(expanded_model.camera_distance() > compact_model.camera_distance());
}

#[test]
fn empty_scene_and_non_scene_session_views_stay_finite_and_fallback_safe() {
    let empty = SceneSurface {
        version: 1,
        title: None,
        nodes: Vec::new(),
    };
    let empty_model = SceneModel::from_surface(&empty);
    assert!(empty_model.is_empty());
    assert_eq!(empty_model.node_count(), 0);
    assert_eq!(empty_model.camera_target, Vec3::ZERO);
    assert!(empty_model.camera_position.is_finite());
    assert!((empty_model.camera_distance() - 2.5).abs() < 1e-4);

    let text_only_view = SessionView {
        sequence: 1,
        data: "Harbor text fallback".to_owned(),
        surface: None,
    };
    assert!(SceneModel::from_view(&text_only_view).is_none());

    let scene_view = SessionView {
        sequence: 2,
        data: "Harbor text fallback".to_owned(),
        surface: Some(WorldSurface::Scene(example_scene())),
    };
    let presented = SceneModel::from_view(&scene_view).expect("scene view should produce model");
    assert_eq!(presented.title.as_deref(), Some("Harbor"));
    assert_eq!(presented.node_count(), 4);
}
