//! Cross-platform native shell parity tests for `id-native-shell` covering
//! `DirectoryMarks` pin/recent persistence, `MAX_RECENT_WORLDS` bounds, and
//! `AudioModel` deterministic cue tone & phase scheduling (Refs #788, #12657).

use id_native_shell::audio::{AudioModel, CuePhase, cue_tone_hz, example_audio};
use id_native_shell::directory::{
    DIRECTORY_REFRESH_INTERVAL, DirectoryMarks, MAX_RECENT_WORLDS, WorldSection,
};

#[test]
fn directory_marks_enforces_recent_ordering_pin_toggle_and_json_roundtrip() {
    assert_eq!(MAX_RECENT_WORLDS, 10);
    assert!(DIRECTORY_REFRESH_INTERVAL.as_secs() > 0);
    assert_ne!(WorldSection::Pinned.tag(), WorldSection::Recent.tag());
    assert_ne!(WorldSection::Recent.tag(), WorldSection::Discovered.tag());

    let mut marks = DirectoryMarks::default();
    for idx in 0..(MAX_RECENT_WORLDS + 4) {
        marks.touch_recent(&format!("world-{idx:02}"));
    }
    assert!(marks.recent.len() <= MAX_RECENT_WORLDS);
    assert_eq!(
        marks.recent.first().map(String::as_str),
        Some("world-13")
    );

    marks.toggle_pin("world-05");
    marks.toggle_pin("world-08");
    assert!(marks.pinned.contains(&"world-05".to_owned()));
    assert!(marks.pinned.contains(&"world-08".to_owned()));

    let encoded = marks.to_json();
    let decoded = DirectoryMarks::from_json(&encoded);
    assert_eq!(decoded, marks);

    marks.toggle_pin("world-05");
    assert!(!marks.pinned.contains(&"world-05".to_owned()));
}

#[test]
fn audio_model_tones_and_cue_phases_are_deterministic() {
    let chime_a = cue_tone_hz("chime");
    let chime_b = cue_tone_hz("chime");
    let alert = cue_tone_hz("alert");
    assert_eq!(chime_a, chime_b);
    assert!(chime_a.is_finite() && chime_a > 0.0);
    assert!(alert.is_finite() && alert > 0.0);

    let model = AudioModel::from_surface(&example_audio());
    assert_eq!(model.cue_phase(0, 0), CuePhase::Sounding { offset_ms: 0 });
    assert_eq!(model.cue_phase(0, 1_200), CuePhase::Finished);
    assert_eq!(model.cue_phase(1, 1_199), CuePhase::Waiting);
    assert_eq!(model.cue_phase(99, 0), CuePhase::Finished);
}
