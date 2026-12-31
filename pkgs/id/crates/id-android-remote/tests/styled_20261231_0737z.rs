#![forbid(unsafe_code)]
//! Integration contract tests for `id_android_remote::styled` (#29663).
//!
//! Refs #29663

use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn cell(symbol: &str, fg: u64, bg: u64, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
        "columns": 1,
    })
}

#[test]
fn palette_rgb_covers_default_system_cube_and_grayscale() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(2), Some(0x00_80_00));
    assert_eq!(palette_rgb(7), Some(0xc0_c0_c0));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));

    // 6x6x6 cube corners and midpoints
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_ff));
    assert_eq!(palette_rgb(46), Some(0x00_ff_00));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));

    // 24-step grayscale ramp: 8 + 10 * (index - 232)
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(244), Some(0x80_80_80));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
}

#[test]
fn styled_rows_merges_runs_sanitizes_newlines_and_omits_default_json_fields() -> TestResult {
    let surface = json!({
        "kind": "screen",
        "version": 1,
        "width": 3,
        "height": 2,
        "cells": [
            cell("A", 196, 0, true),
            cell("B", 196, 0, true),
            cell("\n", 0, 0, false),
            cell("c", 21, 15, false),
            cell("\r", 21, 15, false),
            cell("d", 0, 0, false),
        ],
    });

    let rows = styled_rows(&surface).ok_or("expected valid screen surface")?;
    assert_eq!(
        rows,
        vec![
            vec![
                StyledRun {
                    text: "AB".to_owned(),
                    fg: Some(0xff_00_00),
                    bg: None,
                    bold: true,
                },
                StyledRun {
                    text: " ".to_owned(),
                    fg: None,
                    bg: None,
                    bold: false,
                },
            ],
            vec![
                StyledRun {
                    text: "c ".to_owned(),
                    fg: Some(0x00_00_ff),
                    bg: Some(0xff_ff_ff),
                    bold: false,
                },
                StyledRun {
                    text: "d".to_owned(),
                    fg: None,
                    bg: None,
                    bold: false,
                },
            ],
        ]
    );

    let plain_json = serde_json::to_value(&rows[0][1])?;
    assert_eq!(plain_json, json!({ "text": " " }));
    Ok(())
}

#[test]
fn styled_rows_rejects_non_screen_dimension_mismatch_and_invalid_cells() {
    assert!(styled_rows(&json!({ "kind": "text", "text": "hi" })).is_none());

    assert!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 0,
            "height": 1,
            "cells": [],
        }))
        .is_none()
    );

    assert!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 2,
            "height": 2,
            "cells": [cell("a", 0, 0, false)],
        }))
        .is_none()
    );

    assert!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [cell("a", 256, 0, false)],
        }))
        .is_none()
    );

    assert!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [{ "symbol": "a", "fg": 0, "bg": 0 }],
        }))
        .is_none()
    );
}
