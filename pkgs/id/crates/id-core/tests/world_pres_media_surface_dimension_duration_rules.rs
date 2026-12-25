#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{
    MAX_MEDIA_DIMENSION, MAX_MEDIA_DURATION_MS, MediaItem, MediaSort, MediaSurface,
};

fn wrap(item: MediaItem) -> MediaSurface {
    MediaSurface {
        version: 1,
        title: None,
        items: vec![item],
    }
}

#[test]
fn media_surface_enforces_sort_specific_dimension_and_duration_rules() {
    // Half-given dimensions rejected.
    assert!(
        wrap(MediaItem {
            id: "i1".to_owned(),
            label: "Half".to_owned(),
            sort: MediaSort::Image,
            artifact: "art1".to_owned(),
            width: Some(100),
            height: None,
            duration_ms: None,
        })
        .validate()
        .is_err()
    );

    // Duration on Image rejected.
    assert!(
        wrap(MediaItem {
            id: "i2".to_owned(),
            label: "ImgDur".to_owned(),
            sort: MediaSort::Image,
            artifact: "art2".to_owned(),
            width: Some(100),
            height: Some(100),
            duration_ms: Some(1000),
        })
        .validate()
        .is_err()
    );

    // Dimensions on Audio rejected.
    assert!(
        wrap(MediaItem {
            id: "a1".to_owned(),
            label: "AudDim".to_owned(),
            sort: MediaSort::Audio,
            artifact: "art3".to_owned(),
            width: Some(100),
            height: Some(100),
            duration_ms: Some(1000),
        })
        .validate()
        .is_err()
    );

    // Dimension overflow rejected.
    assert!(
        wrap(MediaItem {
            id: "i3".to_owned(),
            label: "Huge".to_owned(),
            sort: MediaSort::Image,
            artifact: "art4".to_owned(),
            width: Some(MAX_MEDIA_DIMENSION + 1),
            height: Some(100),
            duration_ms: None,
        })
        .validate()
        .is_err()
    );

    // Duration overflow rejected.
    assert!(
        wrap(MediaItem {
            id: "v1".to_owned(),
            label: "Long".to_owned(),
            sort: MediaSort::Video,
            artifact: "art5".to_owned(),
            width: Some(640),
            height: Some(480),
            duration_ms: Some(MAX_MEDIA_DURATION_MS + 1),
        })
        .validate()
        .is_err()
    );
}
