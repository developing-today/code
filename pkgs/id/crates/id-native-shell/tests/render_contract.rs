#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_native_shell::render::{
    CELL_FONT_PX, CELL_HEIGHT_PX, CELL_WIDTH_PX, ScreenGrid, palette_color,
};

#[test]
fn cell_metrics_and_screen_grid_projection_preserve_text() {
    assert!(CELL_FONT_PX > 0.0);
    assert!(CELL_WIDTH_PX > 0.0);
    assert!(CELL_HEIGHT_PX > 0.0);

    let grid = ScreenGrid::from_text("alpha\nbeta");
    let projected = grid.text_projection();
    assert!(projected.contains("alpha"));
    assert!(projected.contains("beta"));

    assert_ne!(palette_color(0), palette_color(1));
}
