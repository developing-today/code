#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{ScreenCell, ScreenPatch, ScreenSurface};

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
fn screen_patch_diff_and_apply_roundtrip_and_detect_dimension_mismatch() {
    let s1 = ScreenSurface::from_cells(
        3,
        2,
        vec![
            cell("a"),
            cell("b"),
            cell("c"),
            cell("d"),
            cell("e"),
            cell("f"),
        ],
    )
    .unwrap();
    let s2 = ScreenSurface::from_cells(
        3,
        2,
        vec![
            cell("a"),
            cell("B"),
            cell("c"),
            cell("d"),
            cell("E"),
            cell("F"),
        ],
    )
    .unwrap();
    let other_dim = ScreenSurface::from_cells(2, 2, vec![cell("a"); 4]).unwrap();

    let empty = ScreenPatch::diff(&s1, &s1).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.apply(&s1).unwrap(), s1);

    let patch = ScreenPatch::diff(&s1, &s2).unwrap();
    assert!(!patch.is_empty());
    assert_eq!(patch.runs.len(), 2);
    assert_eq!(patch.runs[0].start, 1);
    assert_eq!(patch.runs[1].start, 4);
    assert_eq!(patch.apply(&s1).unwrap(), s2);

    assert!(ScreenPatch::diff(&s1, &other_dim).is_none());
    assert!(patch.apply(&other_dim).is_none());
}
