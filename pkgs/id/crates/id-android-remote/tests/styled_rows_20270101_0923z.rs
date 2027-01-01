//! Additive integration tests for `id_android_remote::styled` (#29663), Refs #1831.

use anyhow::Result;
use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::{Value, json};

fn cell(symbol: &str, fg: u64, bg: u64, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
    })
}

#[test]
fn palette_rgb_covers_default_system_cube_and_grayscale_ranges() {
    assert_eq!(palette_rgb(0), None);

    let expected_system: [(u8, u32); 15] = [
        (1, 0x800000),
        (2, 0x008000),
        (3, 0x808000),
        (4, 0x000080),
        (5, 0x800080),
        (6, 0x008080),
        (7, 0xc0c0c0),
        (8, 0x808080),
        (9, 0xff0000),
        (10, 0x00ff00),
        (11, 0xffff00),
        (12, 0x0000ff),
        (13, 0xff00ff),
        (14, 0x00ffff),
        (15, 0xffffff),
    ];
    for (idx, rgb) in expected_system {
        assert_eq!(palette_rgb(idx), Some(rgb));
    }

    // 6x6x6 color cube (16..=231)
    let levels: [u32; 6] = [0, 95, 135, 175, 215, 255];
    for idx in 16_u8..=231_u8 {
        let n = usize::from(idx - 16);
        let expected = (levels[n / 36] << 16) | (levels[(n % 36) / 6] << 8) | levels[n % 6];
        assert_eq!(palette_rgb(idx), Some(expected));
    }
    assert_eq!(palette_rgb(16), Some(0x000000));
    assert_eq!(palette_rgb(196), Some(0xff0000));
    assert_eq!(palette_rgb(231), Some(0xffffff));

    // 24-step grayscale ramp (232..=255)
    for idx in 232_u8..=255_u8 {
        let v = u32::from(8 + (idx - 232) * 10);
        let expected = (v << 16) | (v << 8) | v;
        assert_eq!(palette_rgb(idx), Some(expected));
    }
    assert_eq!(palette_rgb(232), Some(0x080808));
    assert_eq!(palette_rgb(255), Some(0xeeeeee));
}

#[test]
fn styled_rows_merges_runs_splits_style_changes_and_sanitizes_newlines() -> Result<()> {
    let surface = json!({
        "kind": "screen",
        "width": 4,
        "height": 2,
        "cells": [
            // Row 0: two default cells, then bold red cell, then continuation wide glyph
            cell("H", 0, 0, false),
            cell("i", 0, 0, false),
            cell("!", 9, 232, true),
            cell("", 9, 232, true),
            // Row 1: newline/CR sanitized to space and merged with matching style
            cell("a\nb", 2, 0, false),
            cell("c\rd", 2, 0, false),
            cell("Z", 2, 0, true),
            cell(" ", 0, 15, false),
        ],
    });

    let rows = styled_rows(&surface).ok_or_else(|| anyhow::anyhow!("expected valid screen"))?;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        vec![
            StyledRun {
                text: "Hi".to_owned(),
                fg: None,
                bg: None,
                bold: false,
            },
            StyledRun {
                text: "!".to_owned(),
                fg: Some(0xff0000),
                bg: Some(0x080808),
                bold: true,
            },
        ]
    );
    assert_eq!(
        rows[1],
        vec![
            StyledRun {
                text: "  ".to_owned(),
                fg: Some(0x008000),
                bg: None,
                bold: false,
            },
            StyledRun {
                text: "Z".to_owned(),
                fg: Some(0x008000),
                bg: None,
                bold: true,
            },
            StyledRun {
                text: " ".to_owned(),
                fg: None,
                bg: Some(0xffffff),
                bold: false,
            },
        ]
    );

    // Serialization omits None fg/bg and false bold.
    let plain_json = serde_json::to_value(&rows[0][0])?;
    assert_eq!(plain_json, json!({"text": "Hi"}));
    let bold_json = serde_json::to_value(&rows[0][1])?;
    assert_eq!(
        bold_json,
        json!({"text": "!", "fg": 0xff0000_u32, "bg": 0x080808_u32, "bold": true})
    );
    Ok(())
}

#[test]
fn styled_rows_rejects_malformed_or_oversized_surfaces() {
    assert!(
        styled_rows(
            &json!({"kind": "text", "width": 1, "height": 1, "cells": [cell("a", 0, 0, false)]})
        )
        .is_none()
    );
    assert!(
        styled_rows(&json!({"kind": "screen", "width": 0, "height": 1, "cells": []})).is_none()
    );
    assert!(
        styled_rows(&json!({"kind": "screen", "width": 1, "height": 0, "cells": []})).is_none()
    );
    assert!(
        styled_rows(
            &json!({"kind": "screen", "width": 2, "height": 2, "cells": [cell("a", 0, 0, false)]})
        )
        .is_none()
    );
    assert!(
        styled_rows(
            &json!({"kind": "screen", "width": 1, "height": 1, "cells": [cell("a", 256, 0, false)]})
        )
        .is_none()
    );
    assert!(
        styled_rows(
            &json!({"kind": "screen", "width": 1, "height": 1, "cells": [cell("a", 0, 256, false)]})
        )
        .is_none()
    );
    assert!(styled_rows(&json!({"kind": "screen", "width": 1, "height": 1, "cells": [{"symbol": "a", "fg": 0, "bg": 0}]})).is_none());
    assert!(styled_rows(&json!({"kind": "screen", "width": 1, "height": 1, "cells": [{"fg": 0, "bg": 0, "bold": false}]})).is_none());

    // Exceeds MAX_CELLS (500 * 200 = 100_000)
    let over_cells = vec![cell(" ", 0, 0, false); 100_001];
    assert!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 100_001,
            "height": 1,
            "cells": over_cells,
        }))
        .is_none()
    );
}
