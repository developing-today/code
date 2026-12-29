//! Bevy presenter provider surface, device manifest, and grant contract tests.
#![allow(missing_docs)]

use id_bevy_presenter::{Surface, SurfaceGrants, device_manifest};

#[test]
fn surface_labels_and_providers_roundtrip_cleanly() {
    assert_eq!(Surface::ALL.len(), 3);
    for surface in Surface::ALL {
        assert_eq!(Surface::from_label(surface.label()), Some(surface));
        assert!(!surface.provider().is_empty());
    }
    assert_eq!(Surface::Render.provider(), "Screen");
    assert_eq!(Surface::Input.provider(), "Key");
    assert_eq!(Surface::AudioOut.provider(), "AudioOut");
    assert_eq!(Surface::from_label("unknown"), None);
}

#[test]
fn device_manifest_reports_pixel_dimensions_and_shell_contract_transport() {
    let manifest = device_manifest(1280, 720);
    assert_eq!(manifest.display["kind"], "pixel");
    assert_eq!(manifest.display["width"], 1280);
    assert_eq!(manifest.display["height"], 720);
    assert_eq!(manifest.input["gamepad"], true);
    assert_eq!(manifest.network["transport"], "shell-contract");
}

#[test]
fn surface_grants_enforces_known_providers_and_reports_missing_surfaces()
-> Result<(), Box<dyn std::error::Error>> {
    let empty = SurfaceGrants::default();
    assert!(empty.is_empty());
    assert!(!empty.is_full());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.missing(), Surface::ALL.to_vec());

    let full = SurfaceGrants::all();
    assert!(full.is_full());
    assert_eq!(full.len(), 3);
    assert!(full.missing().is_empty());
    assert_eq!(full.labels(), vec!["render", "input", "audio_out"]);

    let partial = SurfaceGrants::from_granted_names(&["Screen".to_owned(), "Key".to_owned()])
        .map_err(|e| format!("from_granted_names refused known providers: {e:?}"))?;
    assert!(partial.allows(Surface::Render));
    assert!(partial.allows(Surface::Input));
    assert!(!partial.allows(Surface::AudioOut));
    assert_eq!(partial.missing(), vec![Surface::AudioOut]);

    let unknown = SurfaceGrants::from_granted_names(&["NonExistentProvider".to_owned()]);
    assert!(unknown.is_err());
    Ok(())
}
