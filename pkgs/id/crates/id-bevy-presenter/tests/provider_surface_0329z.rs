//! Contract tests for `id_bevy_presenter::provider` surface labels, device
//! manifest fields, and `SurfaceGrants` validation invariants.

use id_bevy_presenter::{SURFACE_SIZE, Surface, SurfaceGrants, device_manifest};

#[test]
fn surface_labels_and_provider_names_round_trip_cleanly() {
    assert_eq!(
        Surface::ALL,
        [Surface::Render, Surface::Input, Surface::AudioOut]
    );
    for surface in Surface::ALL {
        assert_eq!(Surface::from_label(surface.label()), Some(surface));
    }
    assert_eq!(Surface::from_label(""), None);
    assert_eq!(Surface::from_label("Render"), None);
    assert_eq!(Surface::from_label("unknown"), None);

    assert_eq!(Surface::Render.provider(), "Screen");
    assert_eq!(Surface::Input.provider(), "Key");
    assert_eq!(Surface::AudioOut.provider(), "AudioOut");
}

#[test]
fn device_manifest_records_surface_dimensions_and_shell_contract_transport() {
    let (w, h) = SURFACE_SIZE;
    let manifest = device_manifest(w, h);
    assert_eq!(manifest.display["kind"], "pixel");
    assert_eq!(manifest.display["width"], w);
    assert_eq!(manifest.display["height"], h);
    assert_eq!(manifest.input["gamepad"], true);
    assert_eq!(manifest.input["text_entry"], "none");
    assert_eq!(manifest.audio["out"], "pcm");
    assert_eq!(manifest.network["transport"], "shell-contract");
}

#[test]
fn surface_grants_tracks_empty_partial_full_and_rejects_unknown_provider() -> Result<(), String> {
    let empty = SurfaceGrants::default();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert!(!empty.is_full());
    assert_eq!(empty.missing(), Surface::ALL.to_vec());

    let full = SurfaceGrants::all();
    assert!(full.is_full());
    assert_eq!(full.len(), 3);
    assert!(full.missing().is_empty());
    assert_eq!(full.labels(), vec!["render", "input", "audio_out"]);

    let granted =
        SurfaceGrants::from_granted_names(&["Screen".to_string(), "AudioOut".to_string()])
            .map_err(|e| format!("{e:?}"))?;
    assert!(granted.allows(Surface::Render));
    assert!(!granted.allows(Surface::Input));
    assert!(granted.allows(Surface::AudioOut));
    assert_eq!(granted.missing(), vec![Surface::Input]);
    assert_eq!(granted.labels(), vec!["render", "audio_out"]);

    let unknown = SurfaceGrants::from_granted_names(&["NonExistentProvider".to_string()]);
    assert!(unknown.is_err());
    Ok(())
}
