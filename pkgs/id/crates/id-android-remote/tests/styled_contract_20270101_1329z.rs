//! Integration contract tests for `id_android_remote::styled`.
//!
//! Refs #29663

use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::{Value, json};

fn cell(symbol: &str, fg: u8, bg: u8, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
        "columns": 1,
    })
}

#[test]
fn palette_rgb_covers_default_system_cube_and_gray_ramps() {
    // 0 is reserved for presenter default.
    assert_eq!(palette_rgb(0), None);

    // Selected system colors (1..=15).
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(2), Some(0x00_80_00));
    assert_eq!(palette_rgb(9), Some(0xff_00_00));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));

    // 6x6x6 cube edges and interior (16..=231).
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_ff));
    assert_eq!(palette_rgb(46), Some(0x00_ff_00));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));
    // Index 59 = 16 + 1*36 + 1*6 + 1 -> (95, 95, 95).
    assert_eq!(palette_rgb(59), Some(0x5f_5f_5f));

    // Grayscale ramp (232..=255): 8 + (i - 232) * 10.
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(244), Some(0x80_80_80));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
}

#[test]
fn styled_rows_merges_matching_runs_and_normalizes_line_breaks() {
    let surface = json!({
        "kind": "screen",
        "width": 3,
        "height": 2,
        "cells": [
            cell("a", 0, 0, false),
            cell("b", 0, 0, false),
            cell("c", 9, 0, true),
            cell("\n", 0, 0, false),
            cell("\r", 0, 0, false),
            cell("z", 0, 15, false),
        ],
    });
    let expected = vec![
        vec![
            StyledRun {
                text: "ab".to_owned(),
                fg: None,
                bg: None,
                bold: false,
            },
            StyledRun {
                text: "c".to_owned(),
                fg: Some(0xff_00_00),
                bg: None,
                bold: true,
            },
        ],
        vec![
            StyledRun {
                text: "  ".to_owned(),
                fg: None,
                bg: None,
                bold: false,
            },
            StyledRun {
                text: "z".to_owned(),
                fg: None,
                bg: Some(0xff_ff_ff),
                bold: false,
            },
        ],
    ];
    assert_eq!(styled_rows(&surface), Some(expected));
}

#[test]
fn styled_rows_rejects_malformed_surfaces_and_cells() {
    // Wrong kind.
    assert_eq!(
        styled_rows(&json!({ "kind": "text", "width": 1, "height": 1, "cells": [] })),
        None
    );
    // Zero dimensions.
    assert_eq!(
        styled_rows(&json!({ "kind": "screen", "width": 0, "height": 1, "cells": [] })),
        None
    );
    // Mismatched cell count.
    assert_eq!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 2,
            "height": 1,
            "cells": [cell("x", 0, 0, false)],
        })),
        None
    );
    // Out-of-range color index.
    assert_eq!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [{ "symbol": "x", "fg": 256, "bg": 0, "bold": false }],
        })),
        None
    );
    // Non-boolean bold flag.
    assert_eq!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [{ "symbol": "x", "fg": 0, "bg": 0, "bold": "yes" }],
        })),
        None
    );
}

#[test]
fn styled_run_serialization_omits_default_fields() {
    let plain = StyledRun {
        text: "hi".to_owned(),
        fg: None,
        bg: None,
        bold: false,
    };
    assert_eq!(
        serde_json::to_value(&plain).ok(),
        Some(json!({ "text": "hi" }))
    );

    let styled = StyledRun {
        text: "!".to_owned(),
        fg: Some(0x00_ff_00),
        bg: Some(0x00_00_ff),
        bold: true,
    };
    assert_eq!(
        serde_json::to_value(&styled).ok(),
        Some(json!({
            "text": "!",
            "fg": 0x00_ff_00,
            "bg": 0x00_00_ff,
            "bold": true,
        }))
    );
}
