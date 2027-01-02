//! Contract tests for `id_android_remote::styled` (#29663).

use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::{Value, json};

fn cell(symbol: &str, fg: u8, bg: u8, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
        "columns": 1
    })
}

#[test]
fn palette_rgb_covers_all_256_xterm_indices() {
    assert_eq!(palette_rgb(0), None);

    let system_expected: [u32; 15] = [
        0x80_00_00, 0x00_80_00, 0x80_80_00, 0x00_00_80, 0x80_00_80, 0x00_80_80, 0xc0_c0_c0,
        0x80_80_80, 0xff_00_00, 0x00_ff_00, 0xff_ff_00, 0x00_00_ff, 0xff_00_ff, 0x00_ff_ff,
        0xff_ff_ff,
    ];
    for (offset, expected) in system_expected.iter().enumerate() {
        let idx = u8::try_from(offset + 1);
        assert!(idx.is_ok());
        if let Ok(index) = idx {
            assert_eq!(palette_rgb(index), Some(*expected));
        }
    }

    let levels = [0_u8, 95, 135, 175, 215, 255];
    for idx in 16_u8..=231_u8 {
        let n = idx - 16;
        let r = levels[usize::from(n / 36)];
        let g = levels[usize::from((n % 36) / 6)];
        let b = levels[usize::from(n % 6)];
        let expected = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
        assert_eq!(palette_rgb(idx), Some(expected));
    }

    for idx in 232_u8..=255_u8 {
        let v = 8 + (idx - 232) * 10;
        let expected = (u32::from(v) << 16) | (u32::from(v) << 8) | u32::from(v);
        assert_eq!(palette_rgb(idx), Some(expected));
    }
}

#[test]
fn styled_run_json_omits_default_fields_and_preserves_set_fields() {
    let plain = StyledRun {
        text: "hello".to_owned(),
        fg: None,
        bg: None,
        bold: false,
    };
    assert_eq!(
        serde_json::to_value(&plain).ok(),
        Some(json!({ "text": "hello" }))
    );

    let full = StyledRun {
        text: "alert".to_owned(),
        fg: Some(0xff_00_00),
        bg: Some(0x08_08_08),
        bold: true,
    };
    assert_eq!(
        serde_json::to_value(&full).ok(),
        Some(json!({
            "text": "alert",
            "fg": 0xff_00_00_u32,
            "bg": 0x08_08_08_u32,
            "bold": true
        }))
    );
}

#[test]
fn styled_rows_splits_on_any_style_change_and_keeps_rows_separate() {
    let surface = json!({
        "kind": "screen",
        "version": 1,
        "width": 4,
        "height": 2,
        "cells": [
            cell("A", 1, 0, false),
            cell("B", 1, 0, true),
            cell("C", 1, 2, true),
            cell("D", 3, 2, true),
            cell("E", 3, 2, true),
            cell("F", 3, 2, true),
            cell("G", 0, 0, false),
            cell("H", 0, 0, false),
        ]
    });

    let expected = vec![
        vec![
            StyledRun {
                text: "A".to_owned(),
                fg: Some(0x80_00_00),
                bg: None,
                bold: false,
            },
            StyledRun {
                text: "B".to_owned(),
                fg: Some(0x80_00_00),
                bg: None,
                bold: true,
            },
            StyledRun {
                text: "C".to_owned(),
                fg: Some(0x80_00_00),
                bg: Some(0x00_80_00),
                bold: true,
            },
            StyledRun {
                text: "D".to_owned(),
                fg: Some(0x80_80_00),
                bg: Some(0x00_80_00),
                bold: true,
            },
        ],
        vec![
            StyledRun {
                text: "EF".to_owned(),
                fg: Some(0x80_80_00),
                bg: Some(0x00_80_00),
                bold: true,
            },
            StyledRun {
                text: "GH".to_owned(),
                fg: None,
                bg: None,
                bold: false,
            },
        ],
    ];
    assert_eq!(styled_rows(&surface), Some(expected));
}

#[test]
fn styled_rows_sanitizes_line_breaks_and_handles_wide_glyph_continuations() {
    let surface = json!({
        "kind": "screen",
        "version": 2,
        "width": 5,
        "height": 1,
        "cells": [
            cell("漢", 15, 0, false),
            cell("", 15, 0, false),
            cell("\n", 15, 0, false),
            cell("\r", 15, 0, false),
            cell("x\r\ny", 15, 0, false),
        ]
    });

    let expected = vec![vec![StyledRun {
        text: "漢   ".to_owned(),
        fg: Some(0xff_ff_ff),
        bg: None,
        bold: false,
    }]];
    assert_eq!(styled_rows(&surface), Some(expected));
}

#[test]
fn styled_rows_rejects_malformed_or_oversized_surfaces() {
    let ok_cell = cell("x", 0, 0, false);
    let invalid_cases = [
        json!(null),
        json!("screen"),
        json!({ "kind": "text", "width": 1, "height": 1, "cells": [ok_cell.clone()] }),
        json!({ "kind": "screen", "width": 0, "height": 1, "cells": [] }),
        json!({ "kind": "screen", "width": 1, "height": 0, "cells": [] }),
        json!({ "kind": "screen", "width": 2, "height": 1, "cells": [ok_cell.clone()] }),
        json!({ "kind": "screen", "width": u64::MAX, "height": 2, "cells": [] }),
        json!({ "kind": "screen", "width": 500, "height": 201, "cells": [] }),
        json!({ "kind": "screen", "width": 1, "height": 1, "cells": "not-an-array" }),
        json!({ "kind": "screen", "width": 1, "height": 1, "cells": [{ "symbol": "x", "fg": 256, "bg": 0, "bold": false }] }),
        json!({ "kind": "screen", "width": 1, "height": 1, "cells": [{ "symbol": "x", "fg": 0, "bg": -1, "bold": false }] }),
        json!({ "kind": "screen", "width": 1, "height": 1, "cells": [{ "symbol": 123, "fg": 0, "bg": 0, "bold": false }] }),
        json!({ "kind": "screen", "width": 1, "height": 1, "cells": [{ "symbol": "x", "fg": 0, "bg": 0 }] }),
    ];

    for case in invalid_cases {
        assert_eq!(styled_rows(&case), None, "expected None for {case}");
    }
}
