//! Provider surface manifest, partial SurfaceGrants gating, and ArenaHost
//! boundary check parity tests for `id-bevy-presenter` (Refs #5781,
//! Refs #13705).

use std::error::Error;

use id_bevy_presenter::host::{
    ARENA_HALF_EXTENT, ArenaHost, OUTSIDE_ARENA, arena_genesis, outside_arena,
};
use id_bevy_presenter::provider::{Surface, SurfaceGrants, device_manifest};
use serde_json::json;

#[test]
fn provider_manifest_and_partial_surface_grants_gate_capabilities() -> Result<(), Box<dyn Error>> {
    assert_eq!(Surface::ALL.len(), 3);
    assert_eq!(Surface::Render.provider(), "Screen");
    assert_eq!(Surface::Input.provider(), "Key");
    assert_eq!(Surface::AudioOut.provider(), "AudioOut");

    let manifest = device_manifest(1080, 2400);
    assert_eq!(manifest.display["width"], 1080);
    assert_eq!(manifest.display["height"], 2400);

    let all = SurfaceGrants::all();
    assert!(all.allows(Surface::Render));
    assert!(all.allows(Surface::Input));
    assert!(all.allows(Surface::AudioOut));
    assert_eq!(all.labels().len(), 3);

    let render_input = SurfaceGrants::from_granted_names(&["Screen".to_owned(), "Key".to_owned()])
        .map_err(|e| format!("from_granted_names refused known providers: {e:?}"))?;
    assert!(render_input.allows(Surface::Render));
    assert!(render_input.allows(Surface::Input));
    assert!(!render_input.allows(Surface::AudioOut));
    assert_eq!(render_input.labels().len(), 2);
    Ok(())
}

#[test]
fn arena_host_boundary_detection_separates_interior_from_out_of_bounds() {
    assert!(ARENA_HALF_EXTENT > 0.0);
    assert!(!OUTSIDE_ARENA.is_empty());
    assert!(!arena_genesis().is_empty());

    let surfaces = ArenaHost::every_surface();
    assert!(!surfaces.is_empty());
    let _host = ArenaHost::demo(surfaces);

    let origin = json!({ "position": [0.0, 0.0] });
    assert!(!outside_arena(&origin, ARENA_HALF_EXTENT));

    let beyond = json!({ "position": [ARENA_HALF_EXTENT + 5.0, 0.0] });
    assert!(outside_arena(&beyond, ARENA_HALF_EXTENT));
}
