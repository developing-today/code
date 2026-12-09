#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_bevy_presenter::provider::{Surface, SurfaceGrants, device_manifest};

#[test]
fn surface_providers_manifest_and_grants_match_contract() {
    assert_eq!(Surface::ALL.len(), 3);
    assert_eq!(Surface::Render.provider(), "Screen");
    assert_eq!(Surface::Input.provider(), "Key");
    assert_eq!(Surface::AudioOut.provider(), "speech.synthesize");
    assert_eq!(Surface::Render.label(), "render");
    assert_eq!(Surface::Input.label(), "input");
    assert_eq!(Surface::AudioOut.label(), "audio_out");

    let manifest = device_manifest(1280, 720);
    assert_eq!(manifest.display["width"], 1280);
    assert_eq!(manifest.display["height"], 720);

    let all = SurfaceGrants::all();
    assert!(all.allows(Surface::Render));
    assert!(all.allows(Surface::Input));
    assert!(all.allows(Surface::AudioOut));
    assert_eq!(all.labels().len(), 3);

    let render_only = SurfaceGrants::from_granted_names(&["Screen".to_owned()]).unwrap();
    assert!(render_only.allows(Surface::Render));
    assert!(!render_only.allows(Surface::Input));
}
