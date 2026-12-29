//! Contract tests for Android shell styled screen surfaces and document viewing.
//!
//! Exercises `id_android_remote::styled` (`#29663`) and
//! `id_android_remote::documents` (`#30953`) without requiring a live host
//! or Android NDK toolchain.

use id_android_remote::documents::{
    MAX_DOCUMENT_CHARS, MAX_DOCUMENT_NAMES, MAX_NAME_BYTES, document_frame, document_text,
    documents_frame, documents_page,
};
use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::json;

#[test]
fn xterm_256_palette_covers_default_system_cube_and_grayscale_ramps() {
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(1), Some(0x80_00_00));
    assert_eq!(palette_rgb(15), Some(0xFF_FF_FF));
    assert_eq!(palette_rgb(16), Some(0x00_00_00));
    assert_eq!(palette_rgb(196), Some(0xFF_00_00));
    assert_eq!(palette_rgb(231), Some(0xFF_FF_FF));
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(255), Some(0xEE_EE_EE));
}

#[test]
fn styled_rows_coalesces_adjacent_cells_and_rejects_malformed_surfaces() {
    let surface = json!({
        "kind": "screen",
        "width": 3,
        "height": 2,
        "cells": [
            {"symbol": "H", "fg": 9, "bg": 0, "bold": true},
            {"symbol": "i", "fg": 9, "bg": 0, "bold": true},
            {"symbol": "!", "fg": 15, "bg": 4, "bold": false},
            {"symbol": "a", "fg": 0, "bg": 0, "bold": false},
            {"symbol": "\n", "fg": 0, "bg": 0, "bold": false},
            {"symbol": "b", "fg": 0, "bg": 0, "bold": false}
        ]
    });

    let rows = match styled_rows(&surface) {
        Some(r) => r,
        None => {
            assert!(
                styled_rows(&surface).is_some(),
                "expected valid styled rows"
            );
            return;
        }
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        vec![
            StyledRun {
                text: "Hi".to_owned(),
                fg: Some(0xFF_00_00),
                bg: None,
                bold: true,
            },
            StyledRun {
                text: "!".to_owned(),
                fg: Some(0xFF_FF_FF),
                bg: Some(0x00_00_80),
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

    assert_eq!(
        styled_rows(&json!({"kind": "scene", "width": 1, "height": 1, "cells": []})),
        None
    );
    assert_eq!(
        styled_rows(&json!({"kind": "screen", "width": 0, "height": 1, "cells": []})),
        None
    );
    assert_eq!(
        styled_rows(&json!({"kind": "screen", "width": 2, "height": 2, "cells": []})),
        None
    );
}

#[test]
fn documents_frame_and_page_enforce_bounds_and_filter_unsendable_names() -> Result<(), String> {
    let bare = documents_frame("cap-1", Some("   "), None)
        .map_err(|err| format!("documents_frame bare failed: {err}"))?;
    assert_eq!(bare, json!({"type": "documents", "capability": "cap-1"}));

    let paged = documents_frame("cap-1", Some(" notes/ "), Some("notes/a.md"))
        .map_err(|err| format!("documents_frame paged failed: {err}"))?;
    assert_eq!(
        paged,
        json!({
            "type": "documents",
            "capability": "cap-1",
            "prefix": "notes/",
            "after": "notes/a.md"
        })
    );

    assert!(documents_frame("cap-1", Some("bad\nline"), None).is_err());
    let oversized = "x".repeat(MAX_NAME_BYTES + 1);
    assert!(documents_frame("cap-1", Some(&oversized), None).is_err());
    assert!(document_frame("cap-1", "   ").is_err());
    assert!(document_frame("cap-1", "bad\tname").is_err());

    let doc_req = document_frame("cap-1", " guide.md ")
        .map_err(|err| format!("document_frame failed: {err}"))?;
    assert_eq!(
        doc_req,
        json!({"type": "document", "capability": "cap-1", "name": "guide.md"})
    );

    let mut names = vec![
        json!("a.md"),
        json!("   "),
        json!("bad\nname"),
        json!(oversized),
    ];
    for i in 0..MAX_DOCUMENT_NAMES {
        names.push(json!(format!("doc-{i:03}.md")));
    }
    let reply = json!({"names": names, "next_after": "doc-199.md"});
    let page = documents_page(&reply, Some(" doc "))
        .map_err(|err| format!("documents_page failed: {err}"))?;
    assert_eq!(page.prefix.as_deref(), Some("doc"));
    assert_eq!(page.names.len(), MAX_DOCUMENT_NAMES);
    assert_eq!(page.hidden, 4);
    assert_eq!(page.next_after.as_deref(), Some("doc-199.md"));
    Ok(())
}

#[test]
fn document_text_sanitizes_control_chars_and_truncates_at_max_chars() -> Result<(), String> {
    let raw = format!("line1\r\n\t\x07{}", "a".repeat(MAX_DOCUMENT_CHARS));
    let reply = json!({
        "name": "readme\n.md",
        "size": 70000_u64,
        "text": raw,
    });
    let parsed = document_text(&reply).map_err(|err| format!("document_text failed: {err}"))?;
    assert_eq!(parsed.name, "readme.md");
    assert_eq!(parsed.size, 70_000);
    assert!(parsed.cut);
    assert_eq!(parsed.text.chars().count(), MAX_DOCUMENT_CHARS);
    assert!(parsed.text.starts_with("line1\n\t a"));
    assert!(!parsed.text.contains('\r'));
    assert!(!parsed.text.contains('\x07'));
    Ok(())
}
