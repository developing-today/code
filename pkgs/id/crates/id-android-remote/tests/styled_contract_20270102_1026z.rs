//! Contract tests for `id_android_remote::styled` (Refs #29663).

use anyhow::Result;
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
fn palette_rgb_covers_default_system_cube_and_grayscale_ramps() {
    // Index 0 is presenter default.
    assert_eq!(palette_rgb(0), None);

    // Every non-zero xterm-256 index yields a 24-bit sRGB value.
    for index in 1..=u8::MAX {
        let rgb = palette_rgb(index);
        assert!(rgb.is_some(), "expected Some for palette index {index}");
        if let Some(val) = rgb {
            assert!(val <= 0x00ff_ffff, "index {index} exceeded 24-bit RGB");
        }
    }

    // System ANSI colors (1..=15).
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(2), Some(0x00_80_00));
    assert_eq!(palette_rgb(4), Some(0x00_00_80));
    assert_eq!(palette_rgb(8), Some(0x80_80_80));
    assert_eq!(palette_rgb(9), Some(0xff_00_00));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));

    // 6x6x6 cube corners (16..=231).
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_ff));
    assert_eq!(palette_rgb(46), Some(0x00_ff_00));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));

    // 24-step grayscale ramp (232..=255): 8 + 10 * step.
    for step in 0..24_u8 {
        let v = u32::from(8 + step * 10);
        let expected = (v << 16) | (v << 8) | v;
        assert_eq!(palette_rgb(232 + step), Some(expected));
    }
}

#[test]
fn styled_rows_merges_adjacent_matching_runs_and_sanitizes_line_breaks() -> Result<()> {
    let surface = json!({
        "kind": "screen",
        "version": 1,
        "width": 4,
        "height": 2,
        "cells": [
            cell("H", 196, 15, true),
            cell("i", 196, 15, true),
            cell("\n", 196, 15, true),
            cell("!", 0, 0, false),
            cell("\r", 21, 0, false),
            cell("a\nb", 21, 0, false),
            cell("界", 0, 0, false),
            cell("", 0, 0, false),
        ],
    });

    let rows = styled_rows(&surface).ok_or_else(|| anyhow::anyhow!("expected valid screen"))?;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        vec![
            StyledRun {
                text: "Hi ".to_owned(),
                fg: Some(0xff_00_00),
                bg: Some(0xff_ff_ff),
                bold: true,
            },
            StyledRun {
                text: "!".to_owned(),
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
                text: "  ".to_owned(),
                fg: Some(0x00_00_ff),
                bg: None,
                bold: false,
            },
            StyledRun {
                text: "界".to_owned(),
                fg: None,
                bg: None,
                bold: false,
            },
        ]
    );
    Ok(())
}

#[test]
fn styled_run_serialization_omits_default_fields() -> Result<()> {
    let plain = StyledRun {
        text: "plain".to_owned(),
        fg: None,
        bg: None,
        bold: false,
    };
    assert_eq!(serde_json::to_value(&plain)?, json!({"text": "plain"}));

    let styled = StyledRun {
        text: "bold".to_owned(),
        fg: Some(0x11_22_33),
        bg: Some(0x44_55_66),
        bold: true,
    };
    assert_eq!(
        serde_json::to_value(&styled)?,
        json!({
            "text": "bold",
            "fg": 0x11_22_33,
            "bg": 0x44_55_66,
            "bold": true,
        })
    );
    Ok(())
}

#[test]
fn styled_rows_returns_none_for_malformed_or_oversize_surfaces() {
    let ok_cell = cell("a", 0, 0, false);
    let malformed_cases = [
        json!(null),
        json!({"kind": "text", "lines": ["a"]}),
        json!({"kind": "screen", "width": 0, "height": 1, "cells": []}),
        json!({"kind": "screen", "width": 1, "height": 0, "cells": []}),
        json!({"kind": "screen", "width": 2, "height": 1, "cells": [ok_cell.clone()]}),
        json!({"kind": "screen", "width": 501, "height": 200, "cells": []}),
        json!({"kind": "screen", "width": 1, "height": 1, "cells": [{"symbol": "a", "fg": 256, "bg": 0, "bold": false}]}),
        json!({"kind": "screen", "width": 1, "height": 1, "cells": [{"symbol": "a", "fg": 0, "bg": 256, "bold": false}]}),
        json!({"kind": "screen", "width": 1, "height": 1, "cells": [{"symbol": 123, "fg": 0, "bg": 0, "bold": false}]}),
        json!({"kind": "screen", "width": 1, "height": 1, "cells": [{"symbol": "a", "fg": 0, "bg": 0}]}),
    ];
    for case in malformed_cases {
        assert_eq!(styled_rows(&case), None, "expected None for {case}");
    }
}
