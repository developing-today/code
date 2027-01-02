#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::world_presentation::{
    MAX_SCREEN_HEIGHT, MAX_SCREEN_WIDTH, ScreenCell, ScreenSurface, WorldSurface,
};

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
fn screen_surface_validates_dimensions_and_projects_text() {
    assert!(ScreenSurface::from_cells(0, 1, vec![]).is_err());
    assert!(ScreenSurface::from_cells(1, 0, vec![]).is_err());
    assert!(
        ScreenSurface::from_cells(
            MAX_SCREEN_WIDTH + 1,
            1,
            vec![cell("a"); MAX_SCREEN_WIDTH + 1]
        )
        .is_err()
    );
    assert!(
        ScreenSurface::from_cells(
            1,
            MAX_SCREEN_HEIGHT + 1,
            vec![cell("a"); MAX_SCREEN_HEIGHT + 1]
        )
        .is_err()
    );
    assert!(ScreenSurface::from_cells(2, 2, vec![cell("a"); 3]).is_err());

    let screen =
        ScreenSurface::from_cells(2, 2, vec![cell("A"), cell("B"), cell("C"), cell("D")]).unwrap();
    assert_eq!(screen.version, 1);
    assert_eq!(screen.width, 2);
    assert_eq!(screen.height, 2);
    let proj = WorldSurface::Screen(screen).text_projection();
    assert!(proj.contains("AB"));
    assert!(proj.contains("CD"));
}
