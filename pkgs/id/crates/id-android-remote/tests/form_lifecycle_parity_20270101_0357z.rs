//! Additive integration tests for `id_android_remote::form` and
//! `id_android_remote::styled` (Refs #29663, #29615).
//!
//! Verifies conditional branch validation, cancel-action value stripping,
//! `FormTracker` pending/reissue/accept/fresh transitions, and styled screen
//! run coalescing + xterm-256 palette boundaries without requiring JNI.

use anyhow::{Result, bail};
use id_android_remote::form::{FormStatus, FormTracker, form_result_frame, presented_form};
use id_android_remote::styled::{StyledRun, palette_rgb, styled_rows};
use serde_json::{Map, Value, json};

const TOKEN_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const TOKEN_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const TOKEN_C: &str = "cccccccccccccccccccccccccccccccc";

fn deployment_form_surface(token: Option<&str>) -> Value {
    let mut obj = json!({
        "kind": "form",
        "version": 1,
        "form_id": "deploy-0357z",
        "title": "Deploy Release",
        "fields": [
            {
                "kind": "choice",
                "id": "mode",
                "label": "Mode",
                "required": true,
                "options": ["canary", "full"]
            },
            {
                "kind": "number",
                "id": "percent",
                "label": "Canary Percent",
                "required": true,
                "min": 1,
                "max": 50
            }
        ],
        "branches": [
            {"field_id": "percent", "depends_on": "mode", "equals": "canary"}
        ],
        "actions": [
            {"id": "deploy", "label": "Deploy"},
            {"id": "cancel", "label": "Cancel", "kind": "cancel"}
        ]
    });
    if let Some(tok) = token
        && let Some(map) = obj.as_object_mut()
    {
        map.insert(
            "presentation_token".to_owned(),
            Value::String(tok.to_owned()),
        );
    }
    obj
}

fn screen_cell(symbol: &str, fg: u8, bg: u8, bold: bool) -> Value {
    json!({
        "symbol": symbol,
        "fg": fg,
        "bg": bg,
        "bold": bold,
        "columns": 1
    })
}

#[test]
fn form_branch_validation_and_cancel_stripping_enforce_contract() -> Result<()> {
    assert!(presented_form(&deployment_form_surface(None)).is_none());

    let surface = deployment_form_surface(Some(TOKEN_A));
    let Some(form) = presented_form(&surface) else {
        bail!("expected valid deployment form");
    };

    // Choosing "full" deactivates the conditional "percent" branch, so omitting it succeeds.
    let mut full_vals = Map::new();
    full_vals.insert("mode".to_owned(), json!("full"));
    let full_frame = form_result_frame(&form, "deploy", full_vals)?;
    assert_eq!(full_frame["type"], json!("form_result"));
    assert_eq!(full_frame["action"], json!("deploy"));

    // Choosing "canary" activates "percent"; valid in-range value succeeds.
    let mut canary_ok = Map::new();
    canary_ok.insert("mode".to_owned(), json!("canary"));
    canary_ok.insert("percent".to_owned(), json!(25));
    let canary_frame = form_result_frame(&form, "deploy", canary_ok)?;
    assert_eq!(canary_frame["values"]["percent"], json!(25));

    // Cancel action strips all collected values even when out of range.
    let mut dirty = Map::new();
    dirty.insert("mode".to_owned(), json!("canary"));
    dirty.insert("percent".to_owned(), json!(999));
    let cancel_frame = form_result_frame(&form, "cancel", dirty)?;
    assert_eq!(cancel_frame["action"], json!("cancel"));
    assert_eq!(cancel_frame["values"], json!({}));

    // Undeclared action is rejected before queueing.
    assert!(form_result_frame(&form, "force", Map::new()).is_err());
    Ok(())
}

#[test]
fn form_tracker_lifecycle_and_styled_screen_coalescing_hold() -> Result<()> {
    let surface_a = deployment_form_surface(Some(TOKEN_A));
    let Some(form_a) = presented_form(&surface_a) else {
        bail!("expected form_a");
    };

    let mut tracker = FormTracker::default();
    let Some(init) = tracker.active(Some(&surface_a)) else {
        bail!("expected initial active form");
    };
    assert!(!init.pending);
    assert_eq!(init.form.presentation_token.as_deref(), Some(TOKEN_A));

    let mut vals = Map::new();
    vals.insert("mode".to_owned(), json!("full"));
    let sent = form_result_frame(&form_a, "deploy", vals)?;
    tracker.answered(&sent, Some(&surface_a));
    let Some(pending) = tracker.active(Some(&surface_a)) else {
        bail!("expected pending form");
    };
    assert!(pending.pending);

    // Rejection with TOKEN_B re-presents cleanly and clears pending.
    let rejected = FormStatus::from_frame(&json!({
        "form_id": "deploy-0357z",
        "ok": false,
        "reason": "window closed",
        "presentation_token": TOKEN_B,
    }))?;
    assert_eq!(
        rejected.notice(),
        "form not accepted: window closed; try again"
    );
    tracker.settle(&rejected);

    let Some(reissued) = tracker.active(Some(&surface_a)) else {
        bail!("expected reissued form under TOKEN_B");
    };
    assert!(!reissued.pending);
    assert_eq!(reissued.form.presentation_token.as_deref(), Some(TOKEN_B));

    let cancel_b = form_result_frame(&reissued.form, "cancel", Map::new())?;
    tracker.answered(&cancel_b, Some(&surface_a));
    let ok = FormStatus::from_frame(&json!({
        "form_id": "deploy-0357z",
        "ok": true,
    }))?;
    assert_eq!(ok.notice(), "form accepted");
    tracker.settle(&ok);
    assert!(tracker.active(Some(&surface_a)).is_none());

    // Fresh presentation under TOKEN_C re-opens cleanly.
    let surface_c = deployment_form_surface(Some(TOKEN_C));
    let Some(fresh) = tracker.active(Some(&surface_c)) else {
        bail!("expected fresh presentation under TOKEN_C");
    };
    assert!(!fresh.pending);
    assert_eq!(fresh.form.presentation_token.as_deref(), Some(TOKEN_C));

    // Styled screen coalescing and palette boundaries for the Android terminal surface.
    assert_eq!(palette_rgb(0), None);
    assert_eq!(palette_rgb(15), Some(0xff_ff_ff));
    assert_eq!(palette_rgb(232), Some(0x08_08_08));
    assert_eq!(palette_rgb(255), Some(0xee_ee_ee));

    let screen = json!({
        "kind": "screen",
        "width": 3,
        "height": 1,
        "cells": [
            screen_cell("O", 10, 0, true),
            screen_cell("K", 10, 0, true),
            screen_cell("\n", 0, 0, false)
        ]
    });
    let Some(rows) = styled_rows(&screen) else {
        bail!("expected valid styled rows");
    };
    assert_eq!(
        rows,
        vec![vec![
            StyledRun {
                text: "OK".to_owned(),
                fg: Some(0x00_ff_00),
                bg: None,
                bold: true,
            },
            StyledRun {
                text: " ".to_owned(),
                fg: None,
                bg: None,
                bold: false,
            },
        ]]
    );
    Ok(())
}
