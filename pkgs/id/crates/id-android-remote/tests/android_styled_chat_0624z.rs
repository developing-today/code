//! Integration tests for Android shell xterm-256 palette and styled screen runs (Refs #29663).

use std::error::Error;

use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::json;

#[test]
fn palette_rgb_maps_default_system_cube_and_grayscale_indices() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(15), Some(0xFF_FF_FF));
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_FF));
    assert_eq!(palette_rgb(196), Some(0xFF_00_00));
    assert_eq!(palette_rgb(231), Some(0xFF_FF_FF));
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(255), Some(0xEE_EE_EE));
}

#[test]
fn styled_rows_merges_adjacent_runs_and_sanitizes_line_breaks() -> Result<(), Box<dyn Error>> {
    let surface = json!({
        "kind": "screen",
        "width": 3,
        "height": 2,
        "cells": [
            { "symbol": "H", "fg": 15, "bg": 0, "bold": true },
            { "symbol": "i", "fg": 15, "bg": 0, "bold": true },
            { "symbol": "!", "fg": 9,  "bg": 0, "bold": false },
            { "symbol": "a", "fg": 0,  "bg": 0, "bold": false },
            { "symbol": "\n", "fg": 0, "bg": 0, "bold": false },
            { "symbol": "b", "fg": 0,  "bg": 0, "bold": false }
        ]
    });

    let Some(rows) = styled_rows(&surface) else {
        return Err("expected valid screen surface to produce styled rows".into());
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        vec![
            StyledRun {
                text: "Hi".to_owned(),
                fg: Some(0xFF_FF_FF),
                bg: None,
                bold: true,
            },
            StyledRun {
                text: "!".to_owned(),
                fg: Some(0xFF_00_00),
                bg: None,
                bold: false,
            },
        ]
    );
    assert_eq!(
        rows[1],
        vec![StyledRun {
            text: "a b".to_owned(),
            fg: None,
            bg: None,
            bold: false,
        }]
    );

    assert!(
        styled_rows(&json!({ "kind": "text", "width": 1, "height": 1, "cells": [] })).is_none()
    );
    assert!(
        styled_rows(&json!({ "kind": "screen", "width": 0, "height": 1, "cells": [] })).is_none()
    );
    assert!(
        styled_rows(&json!({ "kind": "screen", "width": 2, "height": 2, "cells": [] })).is_none()
    );
    Ok(())
}
