//! Contract tests for `id_render::semantic_v2` degradation parity (Refs #21537).
//!
//! Verifies `SEMANTIC_V2_KINDS` membership, `contains_v2` + `degrade_cow`
//! zero-copy borrowing for pure `semantic/1` trees, deterministic Unicode vs
//! ASCII degradation across `meter`, `badge`, `toast`, `sparkline`, `tree`,
//! and media/audio kinds (`audio-cue`, `speech-utterance`, `music-score`,
//! `ambient-loop`, `spatial-source`), and helper bounds without unwrap/expect/panic.

use std::borrow::Cow;
use std::collections::BTreeMap;

use id_render::lower_semantic::SemanticDocNode;
use id_render::semantic_v2::{
    Charset, MAX_SPARKLINE_POINTS, METER_BAR_CELLS, MUSIC_SCORE_FORMATS, SEMANTIC_V2_KINDS, TONES,
    ambient_loop_gain, ambient_loop_summary, audio_cue_caption, audio_cue_gain, contains_v2,
    degrade, degrade_cow, format_number, is_v2_kind, meter_percent, meter_values,
    music_score_format, music_score_summary, music_score_tempo, parse_number, parse_points,
    sparkline_glyphs, sparkline_summary, spatial_source_coords, spatial_source_summary,
    speech_parts, tone,
};

fn attrs(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for (k, v) in pairs {
        map.insert((*k).to_string(), (*v).to_string());
    }
    map
}

fn elem(
    kind: &str,
    a: BTreeMap<String, String>,
    text: Option<&str>,
    children: Vec<SemanticDocNode>,
) -> SemanticDocNode {
    SemanticDocNode::Element {
        kind: kind.to_string(),
        attrs: a,
        text: text.map(str::to_string),
        children,
    }
}

#[test]
fn v2_kind_registry_and_cow_borrowing_for_pure_v1_trees() {
    for kind in SEMANTIC_V2_KINDS {
        assert!(is_v2_kind(kind));
    }
    assert!(!is_v2_kind("page"));
    assert!(!is_v2_kind("heading"));
    assert!(!is_v2_kind("unknown-future-kind"));

    let v1_tree = elem(
        "page",
        attrs(&[("title", "Dashboard")]),
        None,
        vec![elem(
            "text",
            BTreeMap::new(),
            Some("Pure v1 content"),
            vec![],
        )],
    );
    assert!(!contains_v2(&v1_tree));
    let cow = degrade_cow(&v1_tree, Charset::Unicode);
    assert!(matches!(cow, Cow::Borrowed(_)));
    assert_eq!(cow.as_ref(), &v1_tree);
}

#[test]
fn degrade_eliminates_all_v2_kinds_across_unicode_and_ascii_charsets() {
    let tree = elem(
        "page",
        attrs(&[("title", "Telemetry")]),
        None,
        vec![
            elem(
                "meter",
                attrs(&[
                    ("label", "CPU"),
                    ("min", "0"),
                    ("value", "75"),
                    ("max", "100"),
                    ("unit", "%"),
                ]),
                None,
                vec![],
            ),
            elem(
                "badge",
                attrs(&[("tone", "success")]),
                Some("Online"),
                vec![],
            ),
            elem(
                "toast",
                attrs(&[("tone", "warning")]),
                Some("High load"),
                vec![],
            ),
            elem(
                "sparkline",
                attrs(&[
                    ("title", "Latency"),
                    ("points", "10, 20, 40, 30"),
                    ("unit", "ms"),
                ]),
                None,
                vec![],
            ),
            elem(
                "tree",
                BTreeMap::new(),
                None,
                vec![elem(
                    "tree-item",
                    attrs(&[("label", "root"), ("expanded", "false")]),
                    None,
                    vec![elem("tree-item", attrs(&[("label", "leaf")]), None, vec![])],
                )],
            ),
            elem(
                "audio-cue",
                attrs(&[("caption", "chime"), ("gain", "0.5")]),
                None,
                vec![],
            ),
            elem(
                "speech-utterance",
                attrs(&[("speaker", "System")]),
                Some("Build ready"),
                vec![],
            ),
            elem(
                "music-score",
                attrs(&[("format", "mml"), ("tempo", "120"), ("title", "Theme")]),
                None,
                vec![],
            ),
            elem(
                "ambient-loop",
                attrs(&[("caption", "Rain"), ("gain", "0.3")]),
                None,
                vec![],
            ),
            elem(
                "spatial-source",
                attrs(&[("caption", "Beacon"), ("x", "1"), ("y", "2"), ("z", "3")]),
                None,
                vec![],
            ),
        ],
    );

    assert!(contains_v2(&tree));

    for charset in [Charset::Unicode, Charset::Ascii] {
        let owned = degrade_cow(&tree, charset);
        assert!(matches!(owned, Cow::Owned(_)));
        let degraded = degrade(&tree, charset);
        assert_eq!(owned.as_ref(), &degraded);
        assert!(!contains_v2(&degraded));
    }
}

#[test]
fn meter_tone_and_sparkline_helpers_enforce_bounds_and_ascii_purity() {
    assert_eq!(METER_BAR_CELLS, 10);
    assert_eq!(parse_number(Some(&"42.5".to_string())), Some(42.5));
    assert_eq!(parse_number(Some(&"nan".to_string())), None);
    assert_eq!(parse_number(None), None);
    assert_eq!(format_number(42.0), "42");

    let valid_meter = attrs(&[("min", "0"), ("value", "25"), ("max", "50")]);
    assert_eq!(meter_values(&valid_meter), Some((0.0, 25.0, 50.0)));
    assert_eq!(meter_percent(0.0, 25.0, 50.0), 50);
    assert_eq!(meter_percent(0.0, 100.0, 50.0), 100);
    assert_eq!(meter_percent(10.0, 5.0, 50.0), 0);

    for t in TONES {
        assert_eq!(tone(&attrs(&[("tone", t)])), Some(*t));
    }
    assert_eq!(tone(&attrs(&[("tone", "purple")])), None);

    let pts = parse_points("1, 2, 3, 4");
    assert_eq!(pts, Some(vec![1.0, 2.0, 3.0, 4.0]));
    assert_eq!(
        sparkline_summary(&[1.0, 2.0, 3.0, 4.0]),
        Some((1.0, 4.0, 4.0))
    );
    assert_eq!(sparkline_summary(&[]), None);

    let ascii_glyphs = sparkline_glyphs(&[1.0, 2.0, 3.0, 4.0], Charset::Ascii);
    assert_eq!(ascii_glyphs.chars().count(), 4);
    assert!(ascii_glyphs.is_ascii());

    let unicode_glyphs = sparkline_glyphs(&[1.0, 2.0, 3.0, 4.0], Charset::Unicode);
    assert_eq!(unicode_glyphs.chars().count(), 4);

    // Oversized series exceeding MAX_SPARKLINE_POINTS is rejected.
    let too_many = vec!["1"; MAX_SPARKLINE_POINTS + 1].join(",");
    assert_eq!(parse_points(&too_many), None);
}

#[test]
fn audio_music_ambient_and_spatial_helpers_normalize_metadata() {
    let cue_attrs = attrs(&[("caption", "Alert chime"), ("gain", "0.75")]);
    assert_eq!(audio_cue_caption(&cue_attrs), "Alert chime");
    assert_eq!(audio_cue_gain(&cue_attrs), Some(0.75));

    let (speaker, utterance) = speech_parts(&attrs(&[("speaker", "Guide")]), Some("Welcome"), &[]);
    assert_eq!(speaker.as_deref(), Some("Guide"));
    assert_eq!(utterance, "Welcome");

    for fmt in MUSIC_SCORE_FORMATS {
        let m_attrs = attrs(&[("format", fmt), ("tempo", "128"), ("title", "Loop")]);
        assert_eq!(music_score_format(&m_attrs), Some(*fmt));
        assert_eq!(music_score_tempo(&m_attrs), Some(128.0));
        assert!(!music_score_summary(&m_attrs).is_empty());
    }
    assert_eq!(music_score_format(&attrs(&[("format", "unknown")])), None);

    let amb_attrs = attrs(&[("caption", "Wind"), ("gain", "0.4")]);
    assert_eq!(ambient_loop_gain(&amb_attrs), Some(0.4));
    assert!(!ambient_loop_summary(&amb_attrs).is_empty());

    let sp_attrs = attrs(&[("caption", "Bell"), ("x", "1.5"), ("y", "-2"), ("z", "0.5")]);
    assert_eq!(spatial_source_coords(&sp_attrs), Some([1.5, -2.0, 0.5]));
    assert!(!spatial_source_summary(&sp_attrs).is_empty());
}
