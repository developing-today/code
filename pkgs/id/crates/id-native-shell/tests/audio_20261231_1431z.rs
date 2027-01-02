//! Integration tests for [`id_native_shell::audio`] cue scheduling,
//! deterministic fallback tone derivation, and playhead phase transitions
//! (Refs #12657).

use id_native_shell::audio::{AudioModel, CuePhase, cue_tone_hz, example_audio};

#[test]
fn cue_tone_hz_is_deterministic_and_within_220_to_440_hz_octave() {
    let ids = ["buoy-bell", "gulls", "waves", "chime", "alert-01", ""];
    for id in ids {
        let hz_a = cue_tone_hz(id);
        let hz_b = cue_tone_hz(id);
        assert!((hz_a - hz_b).abs() < f32::EPSILON);
        assert!(hz_a >= 220.0 - 1e-4);
        assert!(hz_a <= 440.0 + 1e-4);
    }
}

#[test]
fn open_ended_example_audio_schedules_sequentially_and_loops_final_cue() {
    let surface = example_audio();
    let model = AudioModel::from_surface(&surface);

    assert_eq!(model.title.as_deref(), Some("Harbor sounds"));
    assert_eq!(model.cue_count(), 3);
    assert!(model.is_open_ended());
    assert_eq!(model.total_ms, None);

    // Start offsets accumulate cue durations in document order: 0, 1200, 3600.
    assert_eq!(model.cues[0].start_ms, 0);
    assert_eq!(model.cues[1].start_ms, 1_200);
    assert_eq!(model.cues[2].start_ms, 3_600);
    assert!(model.find_cue("gulls").is_some());
    assert!(model.find_cue("missing").is_none());

    // t = 500 ms -> cue 0 sounding, cues 1 & 2 waiting.
    assert_eq!(model.audible_cue_index(500), Some(0));
    assert_eq!(
        model.cue_phase(0, 500),
        CuePhase::Sounding { offset_ms: 500 }
    );
    assert!(model.cue_phase(0, 500).is_audible());
    assert_eq!(model.cue_phase(1, 500), CuePhase::Waiting);
    assert!(!model.cue_phase(1, 500).is_audible());

    // t = 1_500 ms -> cue 0 finished, cue 1 sounding at 300 ms.
    assert_eq!(model.audible_cue_index(1_500), Some(1));
    assert_eq!(model.cue_phase(0, 1_500), CuePhase::Finished);
    assert_eq!(
        model.cue_phase(1, 1_500),
        CuePhase::Sounding { offset_ms: 300 }
    );

    // t = 10_000 ms -> cue 2 looping at (10000 - 3600) % 6000 = 400 ms.
    assert_eq!(model.audible_cue_index(10_000), Some(2));
    assert_eq!(
        model.cue_phase(2, 10_000),
        CuePhase::Looping { offset_ms: 400 }
    );
    assert!(model.cue_phase(2, 10_000).is_audible());

    // Out-of-range cue index reports Finished.
    assert_eq!(model.cue_phase(99, 0), CuePhase::Finished);
}

#[test]
fn finite_schedule_computes_total_ms_and_finishes_cleanly() {
    let mut surface = example_audio();
    for cue in &mut surface.cues {
        cue.repeat = false;
    }
    let model = AudioModel::from_surface(&surface);

    assert!(!model.is_open_ended());
    assert_eq!(model.total_ms, Some(9_600));
    assert_eq!(model.audible_cue_index(9_599), Some(2));
    assert_eq!(model.audible_cue_index(9_600), None);
    assert_eq!(model.cue_phase(2, 9_600), CuePhase::Finished);
}

#[test]
fn repeating_earlier_cue_keeps_trailing_cues_waiting_forever() {
    let mut surface = example_audio();
    surface.cues[0].repeat = true;
    surface.cues[2].repeat = false;

    let model = AudioModel::from_surface(&surface);
    assert!(model.is_open_ended());
    assert_eq!(model.total_ms, None);

    // Even far past cue 0's initial duration, cue 0 keeps looping and cues 1 & 2 stay Waiting.
    assert_eq!(model.audible_cue_index(50_000), Some(0));
    assert_eq!(
        model.cue_phase(0, 50_000),
        CuePhase::Looping {
            offset_ms: 50_000 % 1_200,
        }
    );
    assert_eq!(model.cue_phase(1, 50_000), CuePhase::Waiting);
    assert_eq!(model.cue_phase(2, 50_000), CuePhase::Waiting);
}
