#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{CellRun, ScreenCell, ScreenPatch, ScreenSurface};

fn cell(sym: &str) -> ScreenCell {
    ScreenCell {
        symbol: sym.to_owned(),
        fg: 0,
        bg: 0,
        bold: false,
        italic: false,
        strike: false,
        dim: false,
        opacity: None,
        columns: 1,
        token: None,
    }
}

#[test]
fn screen_patch_apply_rejects_overlap_out_of_order_oob_and_version_mismatch() {
    let base = ScreenSurface::from_cells(2, 2, vec![cell("a"); 4]).unwrap();

    let overlap = ScreenPatch {
        version: 1,
        width: 2,
        height: 2,
        runs: vec![
            CellRun {
                start: 0,
                cells: vec![cell("x"), cell("y")],
            },
            CellRun {
                start: 1,
                cells: vec![cell("z")],
            },
        ],
    };
    assert!(overlap.apply(&base).is_none());

    let out_of_order = ScreenPatch {
        version: 1,
        width: 2,
        height: 2,
        runs: vec![
            CellRun {
                start: 2,
                cells: vec![cell("x")],
            },
            CellRun {
                start: 0,
                cells: vec![cell("y")],
            },
        ],
    };
    assert!(out_of_order.apply(&base).is_none());

    let oob = ScreenPatch {
        version: 1,
        width: 2,
        height: 2,
        runs: vec![CellRun {
            start: 3,
            cells: vec![cell("x"), cell("y")],
        }],
    };
    assert!(oob.apply(&base).is_none());

    let bad_ver = ScreenPatch {
        version: 2,
        width: 2,
        height: 2,
        runs: vec![],
    };
    assert!(bad_ver.apply(&base).is_none());
}
