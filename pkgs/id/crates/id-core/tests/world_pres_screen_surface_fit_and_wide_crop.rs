#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{ScreenCell, ScreenSurface};

fn narrow(sym: &str) -> ScreenCell {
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
fn screen_fit_clamps_zero_and_blanks_split_wide_glyph() {
    let wide_lead = ScreenCell {
        symbol: "漢".to_owned(),
        fg: 7,
        bg: 0,
        bold: true,
        italic: false,
        strike: false,
        dim: false,
        opacity: None,
        columns: 2,
        token: None,
    };
    let wide_cont = ScreenCell {
        symbol: String::new(),
        fg: 7,
        bg: 0,
        bold: true,
        italic: false,
        strike: false,
        dim: false,
        opacity: None,
        columns: 0,
        token: None,
    };
    let screen = ScreenSurface::from_cells(
        3,
        2,
        vec![
            narrow("A"),
            wide_lead,
            wide_cont,
            narrow("X"),
            narrow("Y"),
            narrow("Z"),
        ],
    )
    .unwrap();

    // Cropping to width=2 cuts right through the wide glyph at index 1 -> blank space.
    let cropped = screen.fit(2, 1);
    assert_eq!(cropped.width, 2);
    assert_eq!(cropped.height, 1);
    assert_eq!(cropped.cells[0].symbol, "A");
    assert_eq!(cropped.cells[1].symbol, " ");
    assert_eq!(cropped.cells[1].columns, 1);

    // Zero viewport dimensions clamp to 1x1.
    let min_fit = screen.fit(0, 0);
    assert_eq!(min_fit.width, 1);
    assert_eq!(min_fit.height, 1);
    assert_eq!(min_fit.cells[0].symbol, "A");
}
