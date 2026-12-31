//! Integration contract tests for [`id_android_remote::styled`].
//!
//! Verifies xterm-256 `palette_rgb` boundaries (system, 6x6x6 cube, grayscale
//! ramp, and presenter-default index 0), `styled_rows` run coalescing, wide
//! glyph continuations, newline sanitization, and `StyledRun` JSON omission
//! rules. Refs #29663.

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
fn palette_rgb_covers_default_system_cube_and_grayscale_boundaries() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(9), Some(0xff_00_00));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));
    // 6x6x6 cube endpoints and midpoint.
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_ff));
    assert_eq!(palette_rgb(46), Some(0x00_ff_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));
    // 24-step grayscale ramp: 8 + 10 * (index - 232).
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(244), Some(0x80_80_80));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
}

#[test]
fn styled_rows_coalesces_matching_runs_and_sanitizes_line_breaks() {
    let surface = json!({
        "kind": "screen",
        "version": 2,
        "width": 4,
        "height": 2,
        "cells": [
            cell("H", 46, 0, true),
            cell("i", 46, 0, true),
            cell("!", 46, 0, false),
            cell("\r", 0, 0, false),
            cell("漢", 15, 232, false),
            cell("", 15, 232, false),
            cell("\n", 15, 232, false),
            cell("Z", 15, 232, false),
        ],
    });

    let rows = styled_rows(&surface);
    assert_eq!(
        rows,
        Some(vec![
            vec![
                StyledRun {
                    text: String::from("Hi"),
                    fg: Some(0x00_ff_00),
                    bg: None,
                    bold: true,
                },
                StyledRun {
                    text: String::from("!"),
                    fg: Some(0x00_ff_00),
                    bg: None,
                    bold: false,
                },
                StyledRun {
                    text: String::from(" "),
                    fg: None,
                    bg: None,
                    bold: false,
                },
            ],
            vec![StyledRun {
                text: String::from("漢 Z"),
                fg: Some(0xff_ff_ff),
                bg: Some(0x08_08_08),
                bold: false,
            }],
        ])
    );
}

#[test]
fn styled_run_json_skips_default_fields_and_invalid_screens_return_none() -> serde_json::Result<()>
{
    let plain = StyledRun {
        text: String::from("plain"),
        fg: None,
        bg: None,
        bold: false,
    };
    assert_eq!(serde_json::to_value(&plain)?, json!({ "text": "plain" }));

    let styled = StyledRun {
        text: String::from("alert"),
        fg: Some(0xff_00_00),
        bg: Some(0x00_00_00),
        bold: true,
    };
    assert_eq!(
        serde_json::to_value(&styled)?,
        json!({
            "text": "alert",
            "fg": 0xff_00_00,
            "bg": 0x00_00_00,
            "bold": true,
        })
    );

    let malformed = [
        json!({ "kind": "text", "version": 1, "lines": ["a"] }),
        json!({ "kind": "screen", "width": 0, "height": 1, "cells": [] }),
        json!({ "kind": "screen", "width": 2, "height": 2, "cells": [cell("a", 0, 0, false)] }),
        json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [{ "symbol": "x", "fg": 300, "bg": 0, "bold": false }],
        }),
    ];
    for case in malformed {
        assert_eq!(styled_rows(&case), None);
    }
    Ok(())
}
