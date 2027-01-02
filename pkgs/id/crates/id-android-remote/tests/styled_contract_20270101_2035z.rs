//! Contract tests for `id_android_remote::styled` xterm-256 palette and run merging.
//!
//! Refs #29663.

use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::json;

#[test]
fn palette_rgb_matches_xterm_256_contract() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(2), Some(0x00_80_00));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
}

#[test]
fn styled_rows_merges_runs_and_sanitizes_line_breaks() {
    let surface = json!({
        "kind": "screen",
        "width": 3,
        "height": 1,
        "cells": [
            { "symbol": "A", "fg": 196, "bg": 0, "bold": true },
            { "symbol": "B", "fg": 196, "bg": 0, "bold": true },
            { "symbol": "\n", "fg": 0, "bg": 0, "bold": false }
        ]
    });
    assert_eq!(
        styled_rows(&surface),
        Some(vec![vec![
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
        ]])
    );
}

#[test]
fn styled_rows_returns_none_for_malformed_or_non_screen_surfaces() {
    assert_eq!(
        styled_rows(&json!({ "kind": "text", "lines": ["hi"] })),
        None
    );
    assert_eq!(
        styled_rows(&json!({ "kind": "screen", "width": 0, "height": 1, "cells": [] })),
        None
    );
    assert_eq!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 2,
            "height": 1,
            "cells": [{ "symbol": "x", "fg": 0, "bg": 0, "bold": false }]
        })),
        None
    );
    assert_eq!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [{ "symbol": "x", "fg": 256, "bg": 0, "bold": false }]
        })),
        None
    );
}
