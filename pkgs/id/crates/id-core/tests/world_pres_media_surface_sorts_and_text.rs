#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{MediaItem, MediaSort, MediaSurface, WorldSurface};

#[test]
fn media_surface_validates_all_three_sorts_and_projects_text() {
    assert_eq!(MediaSort::Image.as_str(), "image");
    assert_eq!(MediaSort::Audio.as_str(), "audio");
    assert_eq!(MediaSort::Video.as_str(), "video");

    let surface = MediaSurface {
        version: 1,
        title: Some("Gallery".to_owned()),
        items: vec![
            MediaItem {
                id: "img1".to_owned(),
                label: "Cover".to_owned(),
                sort: MediaSort::Image,
                artifact: "art-img".to_owned(),
                width: Some(800),
                height: Some(600),
                duration_ms: None,
            },
            MediaItem {
                id: "aud1".to_owned(),
                label: "Voice".to_owned(),
                sort: MediaSort::Audio,
                artifact: "art-aud".to_owned(),
                width: None,
                height: None,
                duration_ms: Some(3_000),
            },
            MediaItem {
                id: "vid1".to_owned(),
                label: "Clip".to_owned(),
                sort: MediaSort::Video,
                artifact: "art-vid".to_owned(),
                width: Some(1280),
                height: Some(720),
                duration_ms: Some(10_000),
            },
        ],
    };

    assert!(surface.validate().is_ok());
    let proj = WorldSurface::Media(surface).text_projection();
    assert!(proj.contains("Gallery"));
    assert!(proj.contains("image"));
    assert!(proj.contains("audio"));
    assert!(proj.contains("video"));
}
