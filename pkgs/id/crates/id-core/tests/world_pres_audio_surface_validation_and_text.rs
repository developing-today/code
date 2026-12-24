#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{
    AudioBus, AudioCue, AudioFormat, AudioSurface, MAX_AUDIO_CUES, MAX_AUDIO_DURATION_MS,
    WorldSurface, parse_surface,
};

fn cue(id: &str, format: AudioFormat, duration_ms: u32) -> AudioCue {
    AudioCue {
        id: id.to_owned(),
        label: format!("Cue {id}"),
        format,
        duration_ms,
        repeat: false,
        bus: None,
        gain_percent: None,
        spatial: None,
        tempo_bpm: None,
    }
}

#[test]
fn audio_surface_validates_formats_bounds_and_projects_text() {
    assert_eq!(AudioFormat::Wav.as_str(), "wav");
    assert_eq!(AudioFormat::Ogg.as_str(), "ogg");
    assert_eq!(AudioFormat::Mp3.as_str(), "mp3");
    assert_eq!(AudioFormat::Midi.as_str(), "midi");
    assert_eq!(AudioFormat::Mml.as_str(), "mml");
    assert_eq!(AudioBus::Music.as_str(), "music");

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

    // Omit None optional metadata on serialization for strict backward compatibility.
    let json = serde_json::to_string(&ok).unwrap();
    assert!(!json.contains("gain_percent"));
    assert!(!json.contains("tempo_bpm"));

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

    let rich = AudioSurface {
        version: 1,
        title: Some("Harbor Score".to_owned()),
        cues: vec![AudioCue {
            id: "bgm".to_owned(),
            label: "Wake Rush".to_owned(),
            format: AudioFormat::Midi,
            duration_ms: 45_000,
            repeat: true,
            bus: Some(AudioBus::Music),
            gain_percent: Some(65),
            spatial: Some([12, -3, 4]),
            tempo_bpm: Some(124),
        }],
    };
    assert!(rich.validate().is_ok());
    let rich_text = WorldSurface::Audio(rich.clone()).text_projection();
    assert_eq!(
        rich_text,
        "Harbor Score\n1. Wake Rush (midi; 45000 ms; bus music; 65%; 124 BPM; at 12, -3, 4; repeats)"
    );
    let round_trip = serde_json::to_string(&WorldSurface::Audio(rich.clone())).unwrap();
    assert_eq!(
        parse_surface(&round_trip).unwrap(),
        Some(WorldSurface::Audio(rich))
    );

    let mut bad_gain = ok.clone();
    bad_gain.cues[0].gain_percent = Some(101);
    assert!(bad_gain.validate().is_err());

    let mut bad_tempo = ok.clone();
    bad_tempo.cues[0].tempo_bpm = Some(400);
    assert!(bad_tempo.validate().is_err());

    let mut bad_spatial = ok;
    bad_spatial.cues[0].spatial = Some([0, 20_000, 0]);
    assert!(bad_spatial.validate().is_err());
}
