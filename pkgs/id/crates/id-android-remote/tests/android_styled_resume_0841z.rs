//! Integration contract tests for `id-android-remote` styled screen runs and
//! session-drop / resume-backoff helpers (`Refs #1831`, `Refs #26044`, `Refs #29663`).

use std::time::Duration;

use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use id_android_remote::{RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop};
use serde_json::{Value, json};

fn make_cell(symbol: &str, fg: u8, bg: u8, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
    })
}

#[test]
fn resume_backoff_schedule_doubles_across_three_attempts() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );
}

#[test]
fn session_dropped_variants_detected_through_anyhow_context() {
    let variants = [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ];
    for variant in variants {
        let rendered = format!("{variant}");
        assert!(!rendered.is_empty());
        let wrapped = anyhow::Error::msg("android remote transport").context(variant);
        assert!(is_session_drop(&wrapped));
    }

    let unrelated = anyhow::anyhow!("protocol version mismatch");
    assert!(!is_session_drop(&unrelated));
}

#[test]
fn resume_exhausted_display_includes_attempts_and_last_error() {
    let exhausted = ResumeExhausted {
        attempts: 3,
        last_error: String::from("relay stream reset"),
    };
    let rendered = format!("{exhausted}");
    assert!(rendered.contains('3'));
    assert!(rendered.contains("relay stream reset"));
}

#[test]
fn palette_rgb_covers_default_system_and_cube_boundaries() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_0000));
    assert_eq!(palette_rgb(15), Some(0xFF_FFFF));
    assert_eq!(palette_rgb(16), Some(0x00_0000));
    assert_eq!(palette_rgb(231), Some(0xFF_FFFF));
    assert!(palette_rgb(232).is_some());
    assert!(palette_rgb(255).is_some());
}

#[test]
fn styled_rows_merges_runs_sanitizes_newlines_and_rejects_invalid_surfaces() {
    assert!(styled_rows(&json!({})).is_none());
    assert!(styled_rows(&json!({"kind": "other", "width": 1, "height": 1, "cells": []})).is_none());
    assert!(
        styled_rows(&json!({"kind": "screen", "width": 0, "height": 1, "cells": []})).is_none()
    );
    assert!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 2,
            "height": 1,
            "cells": [make_cell("a", 0, 0, false)]
        }))
        .is_none()
    );

    let surface = json!({
        "kind": "screen",
        "width": 3,
        "height": 2,
        "cells": [
            make_cell("H", 1, 0, true),
            make_cell("i", 1, 0, true),
            make_cell("!", 15, 0, false),
            make_cell("a\nb", 0, 0, false),
            make_cell("c\rd", 0, 0, false),
            make_cell("z", 0, 0, false),
        ]
    });

    let rows = match styled_rows(&surface) {
        Some(rows) => rows,
        None => {
            assert!(false, "expected valid screen surface to parse");
            return;
        }
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        vec![
            StyledRun {
                text: String::from("Hi"),
                fg: Some(0x80_0000),
                bg: None,
                bold: true,
            },
            StyledRun {
                text: String::from("!"),
                fg: Some(0xFF_FFFF),
                bg: None,
                bold: false,
            },
        ]
    );
    assert_eq!(
        rows[1],
        vec![StyledRun {
            text: String::from("  z"),
            fg: None,
            bg: None,
            bold: false,
        }]
    );
}
