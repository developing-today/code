#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::audio::{AudioModel, CuePhase, cue_tone_hz, example_audio};

#[test]
fn cue_tone_hz_is_positive_finite_and_deterministic() {
    let a = cue_tone_hz("chime");
    let b = cue_tone_hz("chime");
    assert_eq!(a, b);
    assert!(a.is_finite() && a > 0.0);
}

#[test]
fn example_audio_model_advances_through_cue_phases() {
    let model = AudioModel::from_surface(&example_audio());
    assert_eq!(model.cue_phase(0, 0), CuePhase::Sounding { offset_ms: 0 });
    assert_eq!(model.cue_phase(0, 1_200), CuePhase::Finished);
    assert_eq!(model.cue_phase(1, 1_199), CuePhase::Waiting);
    assert_eq!(model.cue_phase(99, 0), CuePhase::Finished);
}
