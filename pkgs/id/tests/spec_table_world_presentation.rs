#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived table tests for `id_core::world_presentation`.

use id_core::world_presentation::{
    AudioBus, AudioCue, AudioFormat, AudioSurface, DEFAULT_TEXT_WIDTH, MAX_AUDIO_CUES,
    MAX_CELL_TAGS, MAX_MEDIA_DIMENSION, MAX_MEDIA_DURATION_MS, MAX_MEDIA_ITEMS, MAX_SCENE_EXTENT,
    MAX_SCENE_NODES, MAX_SCREEN_HEIGHT, MAX_SCREEN_WIDTH, MAX_TAG_BYTES, MAX_TEXT_LINES,
    MAX_WIDGET_CONTROLS, MediaItem, MediaSort, MediaSurface, SCREEN_VERSION_TAGGED, SceneNode,
    SceneShape, SceneSurface, ScreenCell, ScreenPatch, ScreenPatchV2, ScreenSurface,
    ScreenSurfaceV2, StyleToken, TaggedScreenCell, TextSurface, WidgetControl, WidgetSurface,
    WorldSurface, parse_surface, parse_tagged_surface, validate_semantic_tag,
};

fn cell(sym: &str) -> ScreenCell {
    ScreenCell {
        symbol: sym.to_owned(),
        fg: 0,
        bg: 0,
        bold: false,
        italic: false,
        strike: false,
        dim: false,
        opacity: None,
        columns: 1,
        token: None,
    }
}

#[test]
fn spec_table_world_presentation_constants_and_enums() {
    assert_eq!(MAX_SCREEN_WIDTH, 120);
    assert_eq!(MAX_SCREEN_HEIGHT, 50);
    assert_eq!(DEFAULT_TEXT_WIDTH, 80);
    assert_eq!(MAX_TEXT_LINES, 1000);
    assert_eq!(MAX_SCENE_NODES, 256);
    assert_eq!(MAX_AUDIO_CUES, 64);
    assert_eq!(MAX_WIDGET_CONTROLS, 64);
    assert_eq!(MAX_MEDIA_ITEMS, 64);
    assert_eq!(MAX_MEDIA_DIMENSION, 16384);
    assert_eq!(MAX_MEDIA_DURATION_MS, 86_400_000);
    assert_eq!(SCREEN_VERSION_TAGGED, 2);
    assert_eq!(MAX_CELL_TAGS, 16);
    assert_eq!(MAX_TAG_BYTES, 64);
    assert!((MAX_SCENE_EXTENT - 1_000_000.0).abs() < f64::EPSILON);

    for (shape, expected) in [
        (SceneShape::Box, "box"),
        (SceneShape::Sphere, "sphere"),
        (SceneShape::Plane, "plane"),
        (SceneShape::Point, "point"),
    ] {
        assert_eq!(shape.as_str(), expected);
    }

    for (bus, expected) in [
        (AudioBus::Sfx, "sfx"),
        (AudioBus::Music, "music"),
        (AudioBus::Ambient, "ambient"),
        (AudioBus::Voice, "voice"),
    ] {
        assert_eq!(bus.as_str(), expected);
    }

    for (fmt, expected) in [
        (AudioFormat::Wav, "wav"),
        (AudioFormat::Ogg, "ogg"),
        (AudioFormat::Mp3, "mp3"),
        (AudioFormat::Midi, "midi"),
        (AudioFormat::Mml, "mml"),
    ] {
        assert_eq!(fmt.as_str(), expected);
    }

    for (sort, expected) in [
        (MediaSort::Image, "image"),
        (MediaSort::Audio, "audio"),
        (MediaSort::Video, "video"),
    ] {
        assert_eq!(sort.as_str(), expected);
    }

    for (token, expected) in [
        (StyleToken::Emphasis, (0, true)),
        (StyleToken::Muted, (8, false)),
        (StyleToken::Heading, (0, true)),
        (StyleToken::Code, (14, false)),
        (StyleToken::Warning, (11, true)),
        (StyleToken::Success, (10, false)),
        (StyleToken::Link, (12, false)),
    ] {
        assert_eq!(token.ansi_style(), expected);
    }
}

#[test]
fn spec_table_world_presentation_text_and_semantic_tags() {
    let lines = vec!["hello world".to_owned(), "second line".to_owned()];
    let text = TextSurface::new(&lines).unwrap();
    assert_eq!(text.version, 1);
    assert_eq!(text.width, 80);
    assert_eq!(text.render_text(), "hello world\nsecond line");

    let wrapped = TextSurface::with_width(5, &["hello world".to_owned()]).unwrap();
    assert_eq!(wrapped.lines, vec!["hello", "world"]);
    assert!(TextSurface::with_width(0, &lines).is_err());
    assert!(TextSurface::new(&["bad\x1b[31m".to_owned()]).is_err());

    let tag_cases = [
        ("sys.color.blue", true),
        ("world.appearance.cape_1", true),
        ("", false),
        ("color", false),
        ("custom.color.blue", false),
        ("sys.Color.blue", false),
        ("sys.1bad", false),
        ("sys.bad-dash", false),
    ];
    for (tag, expected_ok) in tag_cases {
        assert_eq!(validate_semantic_tag(tag).is_ok(), expected_ok, "tag={tag}");
    }
    let over_long = format!("sys.{}", "a".repeat(MAX_TAG_BYTES));
    assert!(validate_semantic_tag(&over_long).is_err());
}

#[test]
fn spec_table_world_presentation_scene_audio_widget_media_projections() {
    let scene = SceneSurface {
        version: 1,
        title: Some("Hall".to_owned()),
        nodes: vec![SceneNode {
            id: "crate_1".to_owned(),
            label: "Crate".to_owned(),
            shape: SceneShape::Box,
            position: [1.0, 2.0, 3.0],
            size: [1.0, 1.0, 1.0],
        }],
    };
    assert!(scene.validate().is_ok());
    assert_eq!(
        WorldSurface::Scene(scene).text_projection(),
        "Hall\n1. Crate (box at 1, 2, 3; size 1, 1, 1)"
    );

    let audio = AudioSurface {
        version: 1,
        title: Some("Sound".to_owned()),
        cues: vec![AudioCue {
            id: "chime_1".to_owned(),
            label: "Chime".to_owned(),
            format: AudioFormat::Ogg,
            duration_ms: 500,
            repeat: true,
            bus: Some(AudioBus::Sfx),
            gain_percent: Some(80),
            spatial: Some([1, 2, 3]),
            tempo_bpm: Some(120),
        }],
    };
    assert!(audio.validate().is_ok());
    assert_eq!(
        WorldSurface::Audio(audio).text_projection(),
        "Sound\n1. Chime (ogg; 500 ms; bus sfx; 80%; 120 BPM; at 1, 2, 3; repeats)"
    );

    let widget = WidgetSurface {
        version: 1,
        title: None,
        controls: vec![
            WidgetControl::Button {
                id: "go".to_owned(),
                label: "Go".to_owned(),
                action: Some("run".to_owned()),
            },
            WidgetControl::Toggle {
                id: "mute".to_owned(),
                label: "Mute".to_owned(),
                action: None,
                on: true,
            },
            WidgetControl::Link {
                id: "next".to_owned(),
                label: "Next".to_owned(),
                action: "nav_next".to_owned(),
            },
        ],
    };
    assert!(widget.validate().is_ok());
    assert_eq!(widget.controls[0].kind_str(), "button");
    assert_eq!(widget.controls[1].kind_str(), "toggle");
    assert_eq!(widget.controls[2].kind_str(), "link");
    assert_eq!(
        WorldSurface::Widget(widget).text_projection(),
        "Widgets\n1. Go (button; action run)\n2. Mute (toggle; on)\n3. Next (link; action nav_next)"
    );

    let media = MediaSurface {
        version: 1,
        title: None,
        items: vec![MediaItem {
            id: "clip_1".to_owned(),
            label: "Intro".to_owned(),
            sort: MediaSort::Video,
            artifact: "art_1".to_owned(),
            width: Some(640),
            height: Some(480),
            duration_ms: Some(1000),
        }],
    };
    assert!(media.validate().is_ok());
    assert_eq!(
        WorldSurface::Media(media).text_projection(),
        "Media\n1. Intro (video; 640x480; 1000 ms)"
    );
}

#[test]
fn spec_table_world_presentation_screen_patch_v1_v2_and_parsers() {
    let s1 = ScreenSurface::from_cells(2, 1, vec![cell("a"), cell("b")]).unwrap();
    let s2 = ScreenSurface::from_cells(2, 1, vec![cell("a"), cell("z")]).unwrap();
    let patch = ScreenPatch::diff(&s1, &s2).unwrap();
    assert!(!patch.is_empty());
    assert_eq!(patch.apply(&s1), Some(s2));
    assert!(ScreenPatch::diff(&s1, &s1).unwrap().is_empty());

    let cropped = s1.fit(1, 0);
    assert_eq!(cropped.width, 1);
    assert_eq!(cropped.height, 1);

    let t1 = TaggedScreenCell::new(cell("a"), vec!["sys.color.blue".to_owned()]).unwrap();
    let t2 = TaggedScreenCell::new(cell("b"), vec!["world.item.key".to_owned()]).unwrap();
    let t3 = TaggedScreenCell::new(cell("c"), vec!["world.item.key".to_owned()]).unwrap();
    let v2_a = ScreenSurfaceV2::from_tagged_cells(2, 1, vec![t1.clone(), t2]).unwrap();
    let v2_b = ScreenSurfaceV2::from_tagged_cells(2, 1, vec![t1, t3]).unwrap();
    assert_eq!(v2_a.to_v1(), s1);
    let patch_v2 = ScreenPatchV2::diff(&v2_a, &v2_b).unwrap();
    assert!(!patch_v2.is_empty());
    assert_eq!(patch_v2.apply(&v2_a), Some(v2_b));

    assert_eq!(parse_surface("plain legacy text").unwrap(), None);
    let parsed_text =
        parse_surface(r#"{"kind":"text","version":1,"width":40,"lines":["hi"]}"#).unwrap();
    assert!(matches!(parsed_text, Some(WorldSurface::Text(_))));
    assert!(
        parse_surface(r#"{"kind":"text","kind":"screen","version":1,"lines":["hi"]}"#).is_err()
    );

    assert_eq!(parse_tagged_surface("plain text").unwrap(), None);
    assert!(
        parse_tagged_surface(r#"{"kind":"screen","version":1,"width":1,"height":1,"cells":[]}"#)
            .is_err()
    );
}
