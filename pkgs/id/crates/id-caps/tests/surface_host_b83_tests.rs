#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::WorkSurfaces;

#[test]
fn surface_host_reports_serialization_and_exposes_world_name() {
    assert_eq!(EVENT_HOST_REFUSED, "surface.host.refused");
    let host = SurfaceHost::new(WorkSurfaces::new("world-host-b83"));
    assert!(host.serializes());

    let world = host.read(|surfaces| surfaces.world().to_owned());
    assert_eq!(world, "world-host-b83");
}

#[test]
fn surface_host_into_surfaces_preserves_state() {
    let host = SurfaceHost::new(WorkSurfaces::new("world-roundtrip-b83"));
    let rev = host.read(|surfaces| surfaces.revision());
    assert_eq!(rev, 0);

    let surfaces = host.into_surfaces();
    assert_eq!(surfaces.world(), "world-roundtrip-b83");
    assert_eq!(surfaces.revision(), 0);
}

#[test]
fn retry_outcome_variants_are_distinct() {
    let edited = RetryOutcome::Edited {
        revision: 3,
        rejections: 1,
    };
    let abandoned = RetryOutcome::Abandoned { rejections: 5 };
    assert_ne!(edited, abandoned);
}
