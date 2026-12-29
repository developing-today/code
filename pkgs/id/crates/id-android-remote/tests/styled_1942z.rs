#![allow(missing_docs)]

use anyhow::{Context, Result};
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
fn palette_rgb_covers_default_system_cube_and_grayscale_ramp() {
    // Index 0 is presenter default.
    assert_eq!(palette_rgb(0), None);
    // System colors (1..=15).
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(2), Some(0x00_80_00));
    assert_eq!(palette_rgb(8), Some(0x80_80_80));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));
    // 6x6x6 cube corners (16..=231).
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_ff));
    assert_eq!(palette_rgb(46), Some(0x00_ff_00));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));
    // 24-step grayscale ramp (232..=255): 8 + 10 * (index - 232).
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(243), Some(0x76_76_76));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
}

#[test]
fn styled_rows_merges_adjacent_runs_and_sanitizes_line_breaks() -> Result<()> {
    let surface = json!({
        "kind": "screen",
        "version": 1,
        "width": 4,
        "height": 2,
        "cells": [
            cell("A", 196, 0, true),
            cell("B", 196, 0, true),
            cell("C", 196, 0, false),
            cell("\n", 0, 0, false),
            cell("界", 0, 15, false),
            cell("", 0, 15, false),
            cell("\r", 0, 15, false),
            cell("!", 21, 0, true),
        ],
    });

    let rows = styled_rows(&surface).context("expected valid screen surface")?;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        vec![
            StyledRun {
                text: "AB".to_owned(),
                fg: Some(0xff_00_00),
                bg: None,
                bold: true,
            },
            StyledRun {
                text: "C".to_owned(),
                fg: Some(0xff_00_00),
                bg: None,
                bold: false,
            },
            StyledRun {
                text: " ".to_owned(),
                fg: None,
                bg: None,
                bold: false,
            },
        ]
    );
    assert_eq!(
        rows[1],
        vec![
            StyledRun {
                text: "界 ".to_owned(),
                fg: None,
                bg: Some(0xff_ff_ff),
                bold: false,
            },
            StyledRun {
                text: "!".to_owned(),
                fg: Some(0x00_00_ff),
                bg: None,
                bold: true,
            },
        ]
    );

    // Optional fields omit None/false when serialized.
    let plain_json = serde_json::to_value(&rows[0][2])?;
    assert_eq!(plain_json, json!({"text": " "}));
    let bold_json = serde_json::to_value(&rows[0][0])?;
    assert_eq!(
        bold_json,
        json!({"text": "AB", "fg": 0xff_00_00_u32, "bold": true})
    );
    Ok(())
}

#[test]
fn styled_rows_returns_none_for_malformed_or_oversized_screens() {
    let valid_cell = cell("x", 0, 0, false);
    let invalid_cases = [
        json!({"kind": "text", "text": "hello"}),
        json!({"kind": "screen", "width": 0, "height": 1, "cells": []}),
        json!({"kind": "screen", "width": 1, "height": 0, "cells": []}),
        json!({"kind": "screen", "width": 2, "height": 1, "cells": [valid_cell.clone()]}),
        json!({"kind": "screen", "width": 1, "height": 1, "cells": [{"symbol": "x", "fg": 256, "bg": 0, "bold": false}]}),
        json!({"kind": "screen", "width": 1, "height": 1, "cells": [{"symbol": "x", "fg": 0, "bg": 0}]}),
        json!({"kind": "screen", "width": 501, "height": 200, "cells": []}),
        json!(null),
    ];
    for case in invalid_cases {
        assert_eq!(styled_rows(&case), None);
    }
}
