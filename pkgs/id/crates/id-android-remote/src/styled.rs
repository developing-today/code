//! Screen surface colors and bold for the Android shell (#29663).
//!
//! A host view can carry a `screen` surface: a row-major grid of cells,
//! each with a grapheme, xterm-256 foreground and background indices and
//! a bold flag. The native, TUI and web shells draw those styles; this
//! module turns the grid into rows of styled runs the Android shell can
//! draw as spans. Anything that is not a well-formed screen yields
//! `None`, and the shell shows the view's text projection as before.

use serde::Serialize;
use serde_json::Value;

/// Most cells accepted from one screen: the contract's largest grid.
const MAX_CELLS: usize = 500 * 200;

/// One run of cells in a row that share a style.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StyledRun {
    /// The run's text, one grapheme per cell; a wide glyph's
    /// continuation cell adds nothing.
    pub text: String,
    /// Foreground as `0xRRGGBB`, or `None` for the presenter default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fg: Option<u32>,
    /// Background as `0xRRGGBB`, or `None` for the presenter default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bg: Option<u32>,
    /// Whether the run is bold.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
}

/// The sRGB value of an xterm-256 palette index, as `0xRRGGBB`, or
/// `None` for index 0, which the surface contract reserves for the
/// presenter's default color.
///
/// The palette is the one `id-native-shell::render::palette_color`
/// uses: the 16 system colors, the 6×6×6 cube and the 24 grays.
#[must_use]
pub fn palette_rgb(index: u8) -> Option<u32> {
    const SYSTEM: [[u8; 3]; 16] = [
        [0, 0, 0],
        [128, 0, 0],
        [0, 128, 0],
        [128, 128, 0],
        [0, 0, 128],
        [128, 0, 128],
        [0, 128, 128],
        [192, 192, 192],
        [128, 128, 128],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [0, 0, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    let [r, g, b] = match index {
        0 => return None,
        1..=15 => SYSTEM[usize::from(index)],
        16..=231 => {
            let n = index - 16;
            let levels = [0_u8, 95, 135, 175, 215, 255];
            [
                levels[usize::from(n / 36)],
                levels[usize::from((n % 36) / 6)],
                levels[usize::from(n % 6)],
            ]
        }
        232..=255 => {
            let v = 8 + (index - 232) * 10;
            [v, v, v]
        }
    };
    Some((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
}

struct Cell<'a> {
    symbol: &'a str,
    fg: u8,
    bg: u8,
    bold: bool,
}

fn cell(value: &Value) -> Option<Cell<'_>> {
    let index = |key: &str| -> Option<u8> { u8::try_from(value.get(key)?.as_u64()?).ok() };
    Some(Cell {
        symbol: value.get("symbol")?.as_str()?,
        fg: index("fg")?,
        bg: index("bg")?,
        bold: value.get("bold")?.as_bool()?,
    })
}

/// The rows of styled runs a `screen` surface draws, top to bottom.
///
/// Returns `None` for any other surface kind, a grid whose cell count
/// is not `width × height`, more cells than the contract's largest grid,
/// or a cell without a string symbol, 0..=255 color indices and a bold
/// flag. A symbol with a line break is drawn as a space so a cell can
/// never add a row.
#[must_use]
pub fn styled_rows(surface: &Value) -> Option<Vec<Vec<StyledRun>>> {
    if surface.get("kind")?.as_str()? != "screen" {
        return None;
    }
    let width = usize::try_from(surface.get("width")?.as_u64()?).ok()?;
    let height = usize::try_from(surface.get("height")?.as_u64()?).ok()?;
    let cells = surface.get("cells")?.as_array()?;
    if width == 0
        || height == 0
        || width.checked_mul(height)? != cells.len()
        || cells.len() > MAX_CELLS
    {
        return None;
    }
    let mut rows = Vec::with_capacity(height);
    for row in cells.chunks(width) {
        let mut runs: Vec<StyledRun> = Vec::new();
        for value in row {
            let cell = cell(value)?;
            let fg = palette_rgb(cell.fg);
            let bg = palette_rgb(cell.bg);
            let symbol = if cell.symbol.contains(['\n', '\r']) {
                " "
            } else {
                cell.symbol
            };
            match runs.last_mut() {
                Some(run) if run.fg == fg && run.bg == bg && run.bold == cell.bold => {
                    run.text.push_str(symbol);
                }
                _ => runs.push(StyledRun {
                    text: symbol.to_owned(),
                    fg,
                    bg,
                    bold: cell.bold,
                }),
            }
        }
        rows.push(runs);
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};

    use super::{StyledRun, palette_rgb, styled_rows};

    fn cell(symbol: &str, fg: u8, bg: u8, bold: bool) -> Value {
        json!({ "symbol": symbol, "fg": fg, "bg": bg, "bold": bold, "columns": 1 })
    }

    #[test]
    fn palette_matches_the_native_shell() {
        // Oracle: id-native-shell `palette_color` — system colors, the
        // 0/95/135/175/215/255 cube and 8 + 10n grays; index 0 is the
        // presenter default per the surface contract.
        assert_eq!(palette_rgb(0), None);
        assert_eq!(palette_rgb(1), Some(0x80_00_00));
        assert_eq!(palette_rgb(7), Some(0xc0_c0_c0));
        assert_eq!(palette_rgb(15), Some(0xff_ff_ff));
        assert_eq!(palette_rgb(16), Some(0x00_00_00));
        assert_eq!(palette_rgb(196), Some(0xff_00_00));
        assert_eq!(palette_rgb(110), Some(0x87_af_d7));
        assert_eq!(palette_rgb(231), Some(0xff_ff_ff));
        assert_eq!(palette_rgb(232), Some(0x08_08_08));
        assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
    }

    #[test]
    fn rows_merge_neighbouring_cells_of_one_style() {
        let surface = json!({
            "kind": "screen", "version": 1, "width": 3, "height": 2,
            "cells": [
                cell("X", 196, 0, true), cell("O", 196, 0, true), cell(".", 0, 0, false),
                cell("a", 0, 0, false), cell("b", 0, 0, false), cell("c", 21, 15, false),
            ],
        });
        assert_eq!(
            styled_rows(&surface).unwrap(),
            vec![
                vec![
                    StyledRun {
                        text: "XO".into(),
                        fg: Some(0xff_00_00),
                        bg: None,
                        bold: true
                    },
                    StyledRun {
                        text: ".".into(),
                        fg: None,
                        bg: None,
                        bold: false
                    },
                ],
                vec![
                    StyledRun {
                        text: "ab".into(),
                        fg: None,
                        bg: None,
                        bold: false
                    },
                    StyledRun {
                        text: "c".into(),
                        fg: Some(0x00_00_ff),
                        bg: Some(0xff_ff_ff),
                        bold: false
                    },
                ],
            ]
        );
    }

    #[test]
    fn a_wide_glyph_continuation_adds_no_text_and_breaks_stay_in_the_row() {
        // A tagged v2 cell adds `tags`; the style fields are the same.
        let mut wide = cell("界", 0, 0, false);
        wide["columns"] = json!(2);
        let mut continuation = cell("", 0, 0, false);
        continuation["columns"] = json!(0);
        continuation["tags"] = json!([]);
        let surface = json!({
            "kind": "screen", "version": 2, "width": 3, "height": 1,
            "cells": [wide, continuation, cell("\n", 0, 0, false)],
        });
        let rows = styled_rows(&surface).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][0].text, "界 ");
    }

    #[test]
    fn anything_but_a_well_formed_screen_falls_back_to_text() {
        let good = cell("x", 0, 0, false);
        let cases = [
            json!({ "kind": "text", "lines": ["hi"] }),
            json!({ "kind": "screen", "width": 2, "height": 1, "cells": [good.clone()] }),
            json!({ "kind": "screen", "width": 0, "height": 0, "cells": [] }),
            json!({ "kind": "screen", "width": 1, "height": 1, "cells": [cell("x", 0, 0, false).as_object().map(|o| {
                let mut o = o.clone(); o.remove("bold"); Value::Object(o)
            }).unwrap()] }),
            json!({ "kind": "screen", "width": 1, "height": 1, "cells": [{ "symbol": "x", "fg": 256, "bg": 0, "bold": false }] }),
            json!({ "kind": "screen", "width": 501, "height": 200, "cells": [] }),
            json!(null),
        ];
        for case in cases {
            assert_eq!(styled_rows(&case), None, "{case}");
        }
    }
}
