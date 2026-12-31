//! Integration tests for `id_android_remote::styled` (Refs #29663).

use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::{Value, json};

fn cell(symbol: &str, fg: u64, bg: u64, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
    })
}

#[test]
fn palette_rgb_covers_default_system_cube_and_grayscale_boundaries() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(9), Some(0xFF_00_00));
    assert_eq!(palette_rgb(15), Some(0xFF_FF_FF));
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(196), Some(0xFF_00_00));
    assert_eq!(palette_rgb(231), Some(0xFF_FF_FF));
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(255), Some(0xEE_EE_EE));
}

#[test]
fn styled_rows_coalesces_matching_runs_and_sanitizes_line_breaks() {
    let surface = json!({
        "kind": "screen",
        "width": 3,
        "height": 2,
        "cells": [
            cell("A", 9, 0, true),
            cell("B", 9, 0, true),
            cell("C", 9, 0, false),
            cell("X\n", 0, 15, false),
            cell("Y\r", 0, 15, false),
            cell("Z", 10, 0, false),
        ],
    });

    let rows = styled_rows(&surface);
    assert_eq!(
        rows,
        Some(vec![
            vec![
                StyledRun {
                    text: "AB".to_owned(),
                    fg: Some(0xFF_00_00),
                    bg: None,
                    bold: true,
                },
                StyledRun {
                    text: "C".to_owned(),
                    fg: Some(0xFF_00_00),
                    bg: None,
                    bold: false,
                },
            ],
            vec![
                StyledRun {
                    text: "  ".to_owned(),
                    fg: None,
                    bg: Some(0xFF_FF_FF),
                    bold: false,
                },
                StyledRun {
                    text: "Z".to_owned(),
                    fg: Some(0x00_FF_00),
                    bg: None,
                    bold: false,
                },
            ],
        ])
    );
}

#[test]
fn styled_rows_returns_none_for_invalid_surfaces_and_malformed_cells() {
    assert_eq!(
        styled_rows(
            &json!({"kind": "text", "width": 1, "height": 1, "cells": [cell("a", 0, 0, false)]})
        ),
        None
    );
    assert_eq!(
        styled_rows(&json!({"kind": "screen", "width": 0, "height": 1, "cells": []})),
        None
    );
    assert_eq!(
        styled_rows(
            &json!({"kind": "screen", "width": 2, "height": 1, "cells": [cell("a", 0, 0, false)]})
        ),
        None
    );
    assert_eq!(
        styled_rows(
            &json!({"kind": "screen", "width": 1, "height": 1, "cells": [cell("a", 256, 0, false)]})
        ),
        None
    );
    assert_eq!(
        styled_rows(
            &json!({"kind": "screen", "width": 1, "height": 1, "cells": [{"symbol": "a", "fg": 0, "bg": 0}]})
        ),
        None
    );
}
