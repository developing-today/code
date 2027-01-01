//! Integration tests for `id-android-remote` styled screen palette/run coalescing
//! and share capability attenuation/invite frame parity.
//!
//! Refs #29663, #32141, #1831.

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::{Value, json};

fn screen_cell(symbol: &str, fg: u64, bg: u64, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
        "columns": 1,
    })
}

#[test]
fn palette_rgb_matches_xterm_system_cube_and_grayscale_ramps() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(9), Some(0xff_00_00));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));
    // 6x6x6 cube corners: 16=(0,0,0), 21=(0,0,255), 196=(255,0,0), 231=(255,255,255)
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_ff));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));
    // Grayscale ramp: 232 -> 8, 255 -> 238
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));
}

#[test]
fn styled_rows_coalesces_adjacent_runs_and_sanitizes_line_breaks() {
    let surface = json!({
        "kind": "screen",
        "version": 1,
        "width": 3,
        "height": 2,
        "cells": [
            screen_cell("H", 9, 0, true),
            screen_cell("i", 9, 0, true),
            screen_cell("\n", 0, 0, false),
            screen_cell("a", 0, 21, false),
            screen_cell("b", 0, 21, false),
            screen_cell("c", 15, 0, false),
        ],
    });
    let rows = styled_rows(&surface);
    assert!(rows.is_some());
    if let Some(rows) = rows {
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            vec![
                StyledRun {
                    text: "Hi".to_owned(),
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
            ]
        );
        assert_eq!(
            rows[1],
            vec![
                StyledRun {
                    text: "ab".to_owned(),
                    fg: None,
                    bg: Some(0x00_00_ff),
                    bold: false,
                },
                StyledRun {
                    text: "c".to_owned(),
                    fg: Some(0xff_ff_ff),
                    bg: None,
                    bold: false,
                },
            ]
        );
    }

    assert_eq!(styled_rows(&json!({"kind": "text", "lines": []})), None);
    assert_eq!(
        styled_rows(&json!({"kind": "screen", "width": 0, "height": 1, "cells": []})),
        None
    );
    assert_eq!(
        styled_rows(&json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [screen_cell("x", 256, 0, false)],
        })),
        None
    );
}

#[test]
fn share_kind_codes_scopes_and_attenuate_frame_bounds_match_contract() {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);

    let now_ms = 1_700_000_000_000_u64;
    let built = share_frame(ShareKind::PlayAndChat, "  Sam  ", 24, now_ms);
    assert!(built.is_ok());
    if let Ok(frame) = built {
        assert_eq!(frame["type"], "attenuate");
        assert_eq!(frame["name"], "Sam");
        assert_eq!(frame["scopes"], json!(["join", "chat", "input"]));
        assert_eq!(frame["expires_at"], json!(now_ms + 24 * 3_600_000));
    }

    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    assert!(share_frame(ShareKind::Watch, &max_name, MAX_SHARE_HOURS, now_ms).is_ok());

    let too_long_name = "a".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, &too_long_name, 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Watch, "   ", 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Watch, "line1\nline2", 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Watch, "Sam", 0, now_ms).is_err());
    assert!(share_frame(ShareKind::Watch, "Sam", MAX_SHARE_HOURS + 1, now_ms).is_err());
    assert!(share_frame(ShareKind::Watch, "Sam", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_decodes_invite_and_rejects_incomplete_frames() {
    let invite = json!({
        "type": "invite",
        "capability": "cap-token-2134z",
        "display_name": "Sam",
    });
    let parsed = shared_capability(&invite);
    assert!(parsed.is_ok());
    if let Ok(cap) = parsed {
        assert_eq!(
            cap,
            SharedCapability {
                capability: "cap-token-2134z".to_owned(),
                display_name: "Sam".to_owned(),
            }
        );
    }

    assert!(
        shared_capability(&json!({"type": "view", "capability": "c", "display_name": "Sam"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "Sam"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
}
