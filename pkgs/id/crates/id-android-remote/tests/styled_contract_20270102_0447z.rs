//! Contract tests for `id_android_remote::styled` (#29663).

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
fn palette_rgb_covers_system_cube_and_grayscale_boundaries() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(2), Some(0x00_80_00));
    assert_eq!(palette_rgb(4), Some(0x00_00_80));
    assert_eq!(palette_rgb(8), Some(0x80_80_80));
    assert_eq!(palette_rgb(9), Some(0xff_00_00));
    assert_eq!(palette_rgb(10), Some(0x00_ff_00));
    assert_eq!(palette_rgb(12), Some(0x00_00_ff));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));

    // 6x6x6 color cube corners (indices 16..=231).
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_ff));
    assert_eq!(palette_rgb(51), Some(0x00_ff_ff));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(226), Some(0xff_ff_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));

    // 24-step grayscale ramp (indices 232..=255): 8 + 10 * (idx - 232).
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(244), Some(0x80_80_80));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
}

#[test]
fn styled_rows_splits_on_style_transitions_and_serializes_minimally() -> Result<()> {
    let surface = json!({
        "kind": "screen",
        "version": 1,
        "width": 4,
        "height": 2,
        "cells": [
            cell("A", 0, 0, false),
            cell("B", 0, 0, true),
            cell("C", 1, 0, true),
            cell("D", 1, 2, true),
            // Row 2 starts with the exact same style as row 1's end: must not merge across rows.
            cell("E", 1, 2, true),
            cell("F", 1, 2, true),
            cell("G", 0, 0, false),
            cell("H", 0, 0, false),
        ],
    });

    let rows = styled_rows(&surface).ok_or_else(|| anyhow::anyhow!("expected valid screen"))?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].len(), 4);
    assert_eq!(rows[1].len(), 2);
    assert_eq!(
        rows[1][0],
        StyledRun {
            text: "EF".to_owned(),
            fg: Some(0x80_00_00),
            bg: Some(0x00_80_00),
            bold: true,
        }
    );
    assert_eq!(
        rows[1][1],
        StyledRun {
            text: "GH".to_owned(),
            fg: None,
            bg: None,
            bold: false,
        }
    );

    // Default-styled run omits fg, bg, and bold via skip_serializing_if.
    assert_eq!(serde_json::to_value(&rows[1][1])?, json!({ "text": "GH" }));
    assert_eq!(
        serde_json::to_value(&rows[1][0])?,
        json!({
            "text": "EF",
            "fg": 0x80_00_00_u32,
            "bg": 0x00_80_00_u32,
            "bold": true,
        })
    );
    Ok(())
}

#[test]
fn styled_rows_sanitizes_line_breaks_and_preserves_wide_continuations() -> Result<()> {
    let surface = json!({
        "kind": "screen",
        "version": 2,
        "width": 4,
        "height": 1,
        "cells": [
            { "symbol": "\u{754C}", "fg": 15, "bg": 0, "bold": false, "columns": 2 },
            { "symbol": "", "fg": 15, "bg": 0, "bold": false, "columns": 0 },
            cell("\r", 15, 0, false),
            cell("x\ny", 15, 0, false),
        ],
    });
    let rows = styled_rows(&surface).ok_or_else(|| anyhow::anyhow!("expected valid screen"))?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].len(), 1);
    assert_eq!(rows[0][0].text, "\u{754C}  ");
    Ok(())
}

#[test]
fn styled_rows_rejects_malformed_surfaces_overflow_and_bad_cells() {
    let ok_cell = cell("a", 0, 0, false);
    let invalid_cases = [
        json!(null),
        json!(42),
        json!({ "kind": "canvas", "width": 1, "height": 1, "cells": [ok_cell.clone()] }),
        json!({ "kind": "screen", "width": 0, "height": 1, "cells": [] }),
        json!({ "kind": "screen", "width": 1, "height": 0, "cells": [] }),
        json!({ "kind": "screen", "width": 2, "height": 2, "cells": [ok_cell.clone()] }),
        json!({ "kind": "screen", "width": u64::MAX, "height": 2, "cells": [] }),
        json!({ "kind": "screen", "width": 500, "height": 201, "cells": [] }),
        json!({
            "kind": "screen", "width": 1, "height": 1,
            "cells": [{ "symbol": 123, "fg": 0, "bg": 0, "bold": false }],
        }),
        json!({
            "kind": "screen", "width": 1, "height": 1,
            "cells": [{ "symbol": "a", "fg": 256, "bg": 0, "bold": false }],
        }),
        json!({
            "kind": "screen", "width": 1, "height": 1,
            "cells": [{ "symbol": "a", "fg": 0, "bg": -1, "bold": false }],
        }),
        json!({
            "kind": "screen", "width": 1, "height": 1,
            "cells": [{ "symbol": "a", "fg": 0, "bg": 0, "bold": "yes" }],
        }),
    ];
    for case in invalid_cases {
        assert_eq!(styled_rows(&case), None, "expected None for {case}");
    }
}
