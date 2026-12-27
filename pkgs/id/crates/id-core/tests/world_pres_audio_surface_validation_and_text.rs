#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{
    AudioCue, AudioFormat, AudioSurface, MAX_AUDIO_CUES, MAX_AUDIO_DURATION_MS, WorldSurface,
};

fn cue(id: &str, format: AudioFormat, duration_ms: u32) -> AudioCue {
    AudioCue {
        id: id.to_owned(),
        label: format!("Cue {id}"),
        format,
        duration_ms,
        repeat: false,
    }
}

#[test]
fn audio_surface_validates_formats_bounds_and_projects_text() {
    assert_eq!(AudioFormat::Wav.as_str(), "wav");
    assert_eq!(AudioFormat::Ogg.as_str(), "ogg");
    assert_eq!(AudioFormat::Mp3.as_str(), "mp3");

    let ok = AudioSurface {
        version: 1,
        title: Some("Soundtrack".to_owned()),
        cues: vec![
            cue("c1", AudioFormat::Wav, 1_500),
            cue("c2", AudioFormat::Ogg, 2_500),
        ],
    };
    assert!(ok.validate().is_ok());
    let text = WorldSurface::Audio(ok.clone()).text_projection();
    assert!(text.contains("Soundtrack"));
    assert!(text.contains("wav"));

    let mut dup = ok.clone();
    dup.cues.push(cue("c1", AudioFormat::Mp3, 500));
    assert!(dup.validate().is_err());

    let mut bad_dur = ok.clone();
    bad_dur.cues[0].duration_ms = MAX_AUDIO_DURATION_MS + 1;
    assert!(bad_dur.validate().is_err());

    let empty = AudioSurface {
        version: 1,
        title: None,
        cues: vec![],
    };
    assert!(empty.validate().is_err());

    let too_many = AudioSurface {
        version: 1,
        title: None,
        cues: (0..=MAX_AUDIO_CUES)
            .map(|i| cue(&format!("c-{i}"), AudioFormat::Mp3, 100))
            .collect(),
    };
    assert!(too_many.validate().is_err());
}
