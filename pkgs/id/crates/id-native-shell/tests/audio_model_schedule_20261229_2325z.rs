//! Integration tests for `id_native_shell::audio` covering `AudioModel`
//! cue scheduling, `CuePhase` boundary transitions, repeating-cue blocking,
//! and deterministic fallback tone derivation.
//!
//! Refs #12657, Refs #788.

use id_native_shell::audio::{AudioModel, CuePhase, cue_tone_hz, example_audio};

#[test]
fn example_audio_schedule_transitions_and_loops_deterministically() {
    let surface = example_audio();
    let model = AudioModel::from_surface(&surface);

    assert_eq!(model.title.as_deref(), Some("Harbor sounds"));
    assert_eq!(model.cue_count(), 3);
    assert!(model.is_open_ended());
    assert_eq!(model.total_ms, None);

    // Verify cumulative start offsets: buoy-bell (0, 1200ms), gulls (1200, 2400ms), waves (3600, 6000ms repeat).
    assert_eq!(model.find_cue("buoy-bell").map(|c| c.start_ms), Some(0));
    assert_eq!(model.find_cue("gulls").map(|c| c.start_ms), Some(1_200));
    assert_eq!(model.find_cue("waves").map(|c| c.start_ms), Some(3_600));
    assert!(model.find_cue("nonexistent").is_none());

    // Playhead 0ms: buoy-bell sounding, others waiting.
    assert_eq!(model.cue_phase(0, 0), CuePhase::Sounding { offset_ms: 0 });
    assert_eq!(model.cue_phase(1, 0), CuePhase::Waiting);
    assert_eq!(model.cue_phase(2, 0), CuePhase::Waiting);
    assert_eq!(model.audible_cue_index(0), Some(0));

    // Playhead 1199ms (last ms of buoy-bell) vs 1200ms (start of gulls).
    assert_eq!(
        model.cue_phase(0, 1_199),
        CuePhase::Sounding { offset_ms: 1_199 }
    );
    assert_eq!(model.audible_cue_index(1_199), Some(0));

    assert_eq!(model.cue_phase(0, 1_200), CuePhase::Finished);
    assert_eq!(
        model.cue_phase(1, 1_200),
        CuePhase::Sounding { offset_ms: 0 }
    );
    assert_eq!(model.audible_cue_index(1_200), Some(1));

    // Playhead 3600ms enters looping waves; 9600ms wraps offset back to 0.
    assert_eq!(model.cue_phase(1, 3_600), CuePhase::Finished);
    assert_eq!(
        model.cue_phase(2, 3_600),
        CuePhase::Looping { offset_ms: 0 }
    );
    assert_eq!(
        model.cue_phase(2, 9_600),
        CuePhase::Looping { offset_ms: 0 }
    );
    assert_eq!(
        model.cue_phase(2, 9_605),
        CuePhase::Looping { offset_ms: 5 }
    );
    assert_eq!(model.audible_cue_index(9_605), Some(2));

    // Out-of-range cue index always reports Finished.
    assert_eq!(model.cue_phase(99, 0), CuePhase::Finished);
    assert!(!CuePhase::Waiting.is_audible());
    assert!(!CuePhase::Finished.is_audible());
    assert!(CuePhase::Sounding { offset_ms: 10 }.is_audible());
    assert!(CuePhase::Looping { offset_ms: 10 }.is_audible());
}

#[test]
fn finite_schedule_computes_total_duration_and_finishes_cleanly() {
    let mut surface = example_audio();
    for cue in &mut surface.cues {
        cue.repeat = false;
    }

    let model = AudioModel::from_surface(&surface);
    assert!(!model.is_open_ended());
    assert_eq!(model.total_ms, Some(9_600));

    assert_eq!(
        model.cue_phase(2, 9_599),
        CuePhase::Sounding { offset_ms: 5_999 }
    );
    assert_eq!(model.audible_cue_index(9_599), Some(2));

    // At and beyond total_ms, all cues are Finished and none is audible.
    assert_eq!(model.cue_phase(0, 9_600), CuePhase::Finished);
    assert_eq!(model.cue_phase(1, 9_600), CuePhase::Finished);
    assert_eq!(model.cue_phase(2, 9_600), CuePhase::Finished);
    assert_eq!(model.audible_cue_index(9_600), None);
}

#[test]
fn earlier_repeating_cue_keeps_trailing_cues_waiting_indefinitely() {
    let mut surface = example_audio();
    if let Some(first) = surface.cues.first_mut() {
        first.repeat = true;
    }

    let model = AudioModel::from_surface(&surface);
    assert!(model.is_open_ended());
    assert_eq!(model.total_ms, None);

    // At 2500ms: cue 0 (duration 1200ms) loops at 2500 % 1200 == 100ms;
    // cues 1 and 2 remain Waiting even past their nominal start_ms.
    assert_eq!(
        model.cue_phase(0, 2_500),
        CuePhase::Looping { offset_ms: 100 }
    );
    assert_eq!(model.cue_phase(1, 2_500), CuePhase::Waiting);
    assert_eq!(model.cue_phase(2, 100_000), CuePhase::Waiting);
    assert_eq!(model.audible_cue_index(100_000), Some(0));
}

#[test]
fn cue_tone_hz_is_deterministic_and_bounded_to_a3_a4_octave() {
    let ids = ["buoy-bell", "gulls", "waves", "chime", "alert", ""];
    for id in ids {
        let hz_first = cue_tone_hz(id);
        let hz_second = cue_tone_hz(id);
        assert_eq!(hz_first.to_bits(), hz_second.to_bits());
        assert!(hz_first >= 220.0);
        assert!(hz_first <= 440.01);
    }
}
