#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::work_surfaces::{
    BoardDefinition, DEFAULT_RETAINED_CHANGES, MAX_DESCRIPTION_BYTES, MAX_DOCUMENT_BYTES,
    MAX_TITLE_BYTES, SurfaceActor, SurfaceError, WorkSurfaces,
};

#[test]
fn work_surfaces_constants_and_initial_state() {
    assert_eq!(MAX_TITLE_BYTES, 200);
    assert_eq!(MAX_DESCRIPTION_BYTES, 8 * 1024);
    assert_eq!(MAX_DOCUMENT_BYTES, 256 * 1024);
    assert_eq!(DEFAULT_RETAINED_CHANGES, 1024);

    let ws = WorkSurfaces::new("world-surfaces-b83");
    assert_eq!(ws.world(), "world-surfaces-b83");
    assert_eq!(ws.revision(), 0);
    assert!(ws.events().is_empty());
}

#[test]
fn work_surfaces_define_board_advances_revision_and_records_event() {
    let mut ws = WorkSurfaces::with_retention("world-board-b83", 16);
    let owner = SurfaceActor::owner("alice");
    let def = BoardDefinition::starter("triage");

    let rev = ws
        .define_board(&owner, def, 1_000)
        .expect("owner defines starter board");
    assert!(rev > 0);
    assert_eq!(ws.revision(), rev);
    assert!(!ws.events().is_empty());
}

#[test]
fn surface_error_codes_are_distinct_and_non_empty() {
    let codes = [
        SurfaceError::BadDefinition.code(),
        SurfaceError::BadInput.code(),
        SurfaceError::UnknownSurface.code(),
        SurfaceError::UnknownItem.code(),
        SurfaceError::NotPermitted.code(),
        SurfaceError::Closed.code(),
    ];
    for (i, a) in codes.iter().enumerate() {
        assert!(!a.is_empty());
        for b in &codes[i + 1..] {
            assert_ne!(a, b);
        }
    }
}
