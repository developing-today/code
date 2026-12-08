#![cfg(feature = "sandbox")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::sandbox::{Sandbox, SandboxLimits};
use id_worlds::world_presentation::{WorldSurface, parse_surface};

fn assert_screen(bytes: &[u8], width: u16, count: u64) {
    let text = std::str::from_utf8(bytes).unwrap();
    let Some(WorldSurface::Screen(screen)) = parse_surface(text).unwrap() else {
        panic!("expected a structured screen, got {text}");
    };
    assert_eq!((screen.width, screen.height), (width, 3));
    let mut rows = screen.cells.chunks_exact(usize::from(width));
    let mut row = || {
        rows.next()
            .unwrap()
            .iter()
            .map(|cell| cell.symbol.as_str())
            .collect::<String>()
    };
    assert!(row().starts_with("+-counter"));
    assert!(row().starts_with(&format!("| count={count} ")));
}

#[test]
fn shipped_structured_counter_keeps_state_across_viewport_boundary() {
    let wasm = include_bytes!("../../../examples/roc-screen/roc-screen.wasm");
    let runner = Sandbox::compile(wasm, SandboxLimits::default()).unwrap();
    let mut world = runner.instantiate(7).unwrap();
    assert_screen(&world.view().unwrap(), 20, 0);

    world.update(1, b"+").unwrap();
    assert_screen(&world.layout_at(29, 5).unwrap(), 20, 1);
    assert_screen(&world.layout_at(30, 5).unwrap(), 30, 1);

    // A resize and an unrelated key must not mutate the authoritative state.
    world.update(2, b"x").unwrap();
    assert_screen(&world.layout_at(29, 5).unwrap(), 20, 1);
    assert_screen(&world.view().unwrap(), 20, 1);
    let records = world.records().unwrap().expect("counter records");
    let records: serde_json::Value = serde_json::from_slice(&records).unwrap();
    assert_eq!(records, serde_json::json!({ "count": 1 }));
}
