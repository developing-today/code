#![cfg(feature = "world-state")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::world_presentation::{
    DEFAULT_TEXT_WIDTH, MAX_SCREEN_HEIGHT, MAX_SCREEN_WIDTH, ScreenCell, ScreenPatch,
    ScreenSurface, TextSurface, parse_surface,
};

fn cell(ch: &str) -> ScreenCell {
    ScreenCell {
        symbol: ch.to_owned(),
        fg: 7,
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
fn text_surface_and_screen_surface_diff_apply_round_trip() {
    let text = TextSurface::new(&["line 1".to_owned(), "line 2".to_owned()]).unwrap();
    assert_eq!(usize::from(text.width), DEFAULT_TEXT_WIDTH);
    assert_eq!(text.render_text(), "line 1\nline 2");

    let narrow = TextSurface::with_width(20, &["short".to_owned()]).unwrap();
    assert_eq!(narrow.width, 20);

    let prev =
        ScreenSurface::from_cells(2, 2, vec![cell("a"), cell("b"), cell("c"), cell("d")]).unwrap();
    let next =
        ScreenSurface::from_cells(2, 2, vec![cell("a"), cell("X"), cell("c"), cell("Y")]).unwrap();
    let patch = ScreenPatch::diff(&prev, &next).unwrap();
    let applied = patch.apply(&prev).unwrap();
    assert_eq!(applied, next);

    let fitted = next.fit(1, 1);
    assert_eq!((fitted.width, fitted.height), (1, 1));
    assert_eq!(MAX_SCREEN_WIDTH, 120);
    assert_eq!(MAX_SCREEN_HEIGHT, 50);
}

#[test]
fn parse_surface_returns_none_for_plain_non_surface_text() {
    assert!(parse_surface("just plain text").unwrap().is_none());
}
