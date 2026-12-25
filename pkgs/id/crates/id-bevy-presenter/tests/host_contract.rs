#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_bevy_presenter::host::{
    ARENA_HALF_EXTENT, ArenaHost, OUTSIDE_ARENA, arena_genesis, outside_arena,
};
use serde_json::json;

#[test]
fn arena_host_genesis_and_bounds_check_behave_consistently() {
    assert!(ARENA_HALF_EXTENT > 0.0);
    assert!(!OUTSIDE_ARENA.is_empty());
    assert!(!arena_genesis().is_empty());

    let surfaces = ArenaHost::every_surface();
    assert!(!surfaces.is_empty());
    let _host = ArenaHost::demo(surfaces);

    let inside = json!({ "position": [0.0, 0.0] });
    assert!(!outside_arena(&inside, ARENA_HALF_EXTENT));
}
