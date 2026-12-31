//! Integration tests for `id_android_remote::styled` xterm-256 palette mapping,
//! styled-run coalescing, newline sanitization, and malformed-surface rejection.
//!
//! Refs #29663.

use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::{Value, json};

fn make_cell(symbol: &str, fg: u8, bg: u8, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
        "columns": 1
    })
}

#[test]
fn palette_rgb_covers_default_system_cube_and_grayscale_boundaries() {
    // Index 0 is reserved for presenter default color.
    assert_eq!(palette_rgb(0), None);
    // System palette boundaries (1..=15).
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(2), Some(0x00_80_00));
    assert_eq!(palette_rgb(4), Some(0x00_00_80));
    assert_eq!(palette_rgb(9), Some(0xff_00_00));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));
    // 6x6x6 color cube corners (16..=231).
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_ff));
    assert_eq!(palette_rgb(46), Some(0x00_ff_00));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));
    // 24-step grayscale ramp (232..=255).
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(243), Some(0x76_76_76));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
}

#[test]
fn styled_rows_merges_adjacent_matching_runs_and_sanitizes_line_breaks() {
    let surface = json!({
        "kind": "screen",
        "version": 1,
        "width": 4,
        "height": 2,
        "cells": [
            make_cell("H", 9, 0, true),
            make_cell("i", 9, 0, true),
            make_cell("!", 9, 0, false),
            make_cell("\n", 0, 0, false),
            make_cell("A", 0, 21, false),
            make_cell("\r", 0, 21, false),
            make_cell("B", 0, 21, false),
            make_cell("", 0, 21, false)
        ]
    });

    let rows = styled_rows(&surface);
    assert_eq!(
        rows,
        Some(vec![
            vec![
                StyledRun {
                    text: "Hi".to_string(),
                    fg: Some(0xff_00_00),
                    bg: None,
                    bold: true,
                },
                StyledRun {
                    text: "!".to_string(),
                    fg: Some(0xff_00_00),
                    bg: None,
                    bold: false,
                },
                StyledRun {
                    text: " ".to_string(),
                    fg: None,
                    bg: None,
                    bold: false,
                },
            ],
            vec![StyledRun {
                text: "A B".to_string(),
                fg: None,
                bg: Some(0x00_00_ff),
                bold: false,
            }],
        ])
    );

    // Verify optional/false fields are omitted in serialized JSON.
    let plain_run = StyledRun {
        text: "ok".to_string(),
        fg: None,
        bg: None,
        bold: false,
    };
    let serialized = serde_json::to_value(&plain_run);
    assert_eq!(serialized.ok(), Some(json!({ "text": "ok" })));
}

#[test]
fn styled_rows_rejects_non_screen_zero_dims_mismatched_cells_and_malformed_cells() {
    let non_screen = json!({
        "kind": "text",
        "width": 1,
        "height": 1,
        "cells": [make_cell("x", 0, 0, false)]
    });
    assert_eq!(styled_rows(&non_screen), None);

    let zero_width = json!({
        "kind": "screen",
        "width": 0,
        "height": 1,
        "cells": []
    });
    assert_eq!(styled_rows(&zero_width), None);

    let mismatched_len = json!({
        "kind": "screen",
        "width": 2,
        "height": 2,
        "cells": [make_cell("a", 0, 0, false)]
    });
    assert_eq!(styled_rows(&mismatched_len), None);

    let bad_color_index = json!({
        "kind": "screen",
        "width": 1,
        "height": 1,
        "cells": [{ "symbol": "a", "fg": 256, "bg": 0, "bold": false }]
    });
    assert_eq!(styled_rows(&bad_color_index), None);

    let missing_bold = json!({
        "kind": "screen",
        "width": 1,
        "height": 1,
        "cells": [{ "symbol": "a", "fg": 0, "bg": 0 }]
    });
    assert_eq!(styled_rows(&missing_bold), None);
}
