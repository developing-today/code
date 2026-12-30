#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{BoardDefinition, SurfaceActor, SurfaceId, WorkSurfaces};

#[test]
fn surface_host_serializes_and_exposes_world_via_read() {
    let host = SurfaceHost::new(WorkSurfaces::new("world-host"));
    assert!(host.serializes());
    let world_name = host.read(|s| s.world().to_owned());
    assert_eq!(world_name, "world-host");
    assert_eq!(EVENT_HOST_REFUSED, "surface.host.refused");
}

#[test]
fn surface_host_write_defines_board_and_recovers_surfaces() {
    let host = SurfaceHost::new(WorkSurfaces::new("world-host"));
    let owner = SurfaceActor::owner("alice");
    let rev = host
        .write(
            &owner,
            &SurfaceId::Board("sprint".to_owned()),
            1_700_000_000,
            |s| s.define_board(&owner, BoardDefinition::starter("sprint"), 1_700_000_000),
        )
        .unwrap();
    assert!(rev >= 1);

    let surfaces = host.into_surfaces();
    assert_eq!(surfaces.revision(), rev);
}

#[test]
fn retry_outcome_variants_compare_for_equality() {
    let edited = RetryOutcome::Edited {
        revision: 3,
        rejections: 1,
    };
    let abandoned = RetryOutcome::Abandoned { rejections: 2 };
    assert_ne!(edited, abandoned);
}
