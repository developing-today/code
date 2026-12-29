//! Contract tests for Android remote world sharing (`share`) and styled
//! screen-surface projection (`styled`) (`#32141`, `#29663`, `#1831`).

use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::{Value, json};

fn screen_cell(symbol: &str, fg: u8, bg: u8, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
        "columns": 1,
    })
}

#[test]
fn share_kind_codes_and_scopes_cover_all_variants() {
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(3), None);
    assert_eq!(ShareKind::from_code(i32::MAX), None);

    assert_eq!(ShareKind::Watch.scopes(), ["join"]);
    assert_eq!(ShareKind::Play.scopes(), ["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), ["join", "chat", "input"]);
}

#[test]
fn share_frame_accepts_boundary_names_and_lifetimes() -> Result<(), String> {
    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let padded_max = format!("  {max_name}  ");
    let min_frame = share_frame(ShareKind::Watch, &padded_max, 1, 500)
        .map_err(|err| format!("min lifetime failed: {err}"))?;
    assert_eq!(
        min_frame,
        json!({
            "type": "attenuate",
            "name": max_name,
            "scopes": ["join"],
            "expires_at": 500_u64 + 3_600_000_u64,
        })
    );

    let max_frame = share_frame(ShareKind::PlayAndChat, "Grace", MAX_SHARE_HOURS, 10_000)
        .map_err(|err| format!("max lifetime failed: {err}"))?;
    assert_eq!(
        max_frame,
        json!({
            "type": "attenuate",
            "name": "Grace",
            "scopes": ["join", "chat", "input"],
            "expires_at": 10_000_u64 + MAX_SHARE_HOURS * 3_600_000_u64,
        })
    );
    Ok(())
}

#[test]
fn share_frame_rejects_invalid_names_lifetimes_and_expiry_overflow() {
    let too_long = "z".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Play, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "   \t  ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\nLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\rLovelace", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada\x07", 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, &too_long, 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
}

#[test]
fn shared_capability_parses_valid_invite_and_rejects_malformed_frames() -> Result<(), String> {
    let invite = json!({
        "type": "invite",
        "capability": "cap-secret-1741z",
        "display_name": "Grace",
        "participant_id": 9,
    });
    let parsed = shared_capability(&invite)
        .map_err(|err| format!("valid invite failed: {err}"))?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: "cap-secret-1741z".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );

    let serialized = serde_json::to_value(&parsed)
        .map_err(|err| format!("serialize failed: {err}"))?;
    assert_eq!(
        serialized,
        json!({
            "capability": "cap-secret-1741z",
            "display_name": "Grace",
        })
    );

    let invalid_cases = [
        json!({"type": "view", "capability": "cap", "display_name": "Grace"}),
        json!({"type": "invite", "capability": "", "display_name": "Grace"}),
        json!({"type": "invite", "display_name": "Grace"}),
        json!({"type": "invite", "capability": "cap"}),
        json!({"type": "invite", "capability": 123, "display_name": "Grace"}),
        json!(null),
    ];
    for case in invalid_cases {
        assert!(shared_capability(&case).is_err(), "expected err for {case}");
    }
    Ok(())
}

#[test]
fn palette_rgb_covers_system_cube_and_grayscale_ranges() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(2), Some(0x00_80_00));
    assert_eq!(palette_rgb(4), Some(0x00_00_80));
    assert_eq!(palette_rgb(8), Some(0x80_80_80));
    assert_eq!(palette_rgb(9), Some(0xff_00_00));
    assert_eq!(palette_rgb(10), Some(0x00_ff_00));
    assert_eq!(palette_rgb(12), Some(0x00_00_ff));
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));

    // 6x6x6 color cube: index 16 + 36*r + 6*g + b.
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(21), Some(0x00_00_ff));
    assert_eq!(palette_rgb(46), Some(0x00_ff_00));
    assert_eq!(palette_rgb(196), Some(0xff_00_00));
    assert_eq!(palette_rgb(231), Some(0xff_ff_ff));

    // 24-step grayscale ramp: 8 + 10*(idx - 232).
    for idx in 232_u8..=255_u8 {
        let level = u32::from(8_u8 + (idx - 232_u8) * 10_u8);
        let expected = (level << 16) | (level << 8) | level;
        assert_eq!(palette_rgb(idx), Some(expected));
    }
}

#[test]
fn styled_rows_splits_on_fg_bg_or_bold_and_omits_default_json_fields() -> Result<(), String> {
    let surface = json!({
        "kind": "screen",
        "version": 1,
        "width": 4,
        "height": 2,
        "cells": [
            screen_cell("A", 9, 0, false),
            screen_cell("B", 9, 0, true),
            screen_cell("C", 9, 4, true),
            screen_cell("D", 9, 4, true),
            screen_cell("E", 0, 0, false),
            screen_cell("\r", 0, 0, false),
            screen_cell("\n", 0, 0, false),
            screen_cell("F", 0, 0, false),
        ],
    });
    let Some(rows) = styled_rows(&surface) else {
        return Err("expected Some(rows) for valid screen surface".to_owned());
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        vec![
            StyledRun {
                text: "A".to_owned(),
                fg: Some(0xff_00_00),
                bg: None,
                bold: false,
            },
            StyledRun {
                text: "B".to_owned(),
                fg: Some(0xff_00_00),
                bg: None,
                bold: true,
            },
            StyledRun {
                text: "CD".to_owned(),
                fg: Some(0xff_00_00),
                bg: Some(0x00_00_80),
                bold: true,
            },
        ]
    );
    assert_eq!(
        rows[1],
        vec![StyledRun {
            text: "E  F".to_owned(),
            fg: None,
            bg: None,
            bold: false,
        }]
    );

    let plain_json = serde_json::to_value(&rows[1][0])
        .map_err(|err| format!("serialize plain run failed: {err}"))?;
    assert_eq!(plain_json, json!({ "text": "E  F" }));

    let styled_json = serde_json::to_value(&rows[0][2])
        .map_err(|err| format!("serialize styled run failed: {err}"))?;
    assert_eq!(
        styled_json,
        json!({
            "text": "CD",
            "fg": 0xff_00_00_u32,
            "bg": 0x00_00_80_u32,
            "bold": true,
        })
    );
    Ok(())
}

#[test]
fn styled_rows_rejects_mismatched_dimensions_and_invalid_cells() {
    let valid_cell = screen_cell("x", 1, 2, false);
    let invalid_surfaces = [
        json!({ "kind": "form", "width": 1, "height": 1, "cells": [valid_cell.clone()] }),
        json!({ "kind": "screen", "width": 0, "height": 1, "cells": [] }),
        json!({ "kind": "screen", "width": 1, "height": 0, "cells": [] }),
        json!({ "kind": "screen", "width": 2, "height": 2, "cells": [valid_cell] }),
        json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [{ "symbol": "x", "fg": 0, "bg": 256, "bold": false }],
        }),
        json!({
            "kind": "screen",
            "width": 1,
            "height": 1,
            "cells": [{ "symbol": 7, "fg": 0, "bg": 0, "bold": false }],
        }),
    ];
    for surface in invalid_surfaces {
        assert_eq!(styled_rows(&surface), None, "expected None for {surface}");
    }
}
