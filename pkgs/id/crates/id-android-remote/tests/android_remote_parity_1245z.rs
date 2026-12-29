//! Android pointer-tap contract, session update parsing, and device input
//! manifest parity tests for `id_android_remote` (Refs #1831, #26044).

use id_android_remote::{
    INITIAL_VIEW_TIMEOUT, RECORDED_CAPABILITY_PLACEHOLDER, RESUME_BACKOFF, RemoteSessionUpdate,
    TAP_CLICK_THRESHOLD_MS, check_client_frame, device_input_manifest, parse_session_update,
    parse_view_frame, tap_pointer_frames,
};
use serde_json::json;

#[test]
fn tap_pointer_frames_classify_click_threshold_and_validate_against_contract() -> Result<(), String>
{
    if TAP_CLICK_THRESHOLD_MS != 250 {
        return Err(format!(
            "expected TAP_CLICK_THRESHOLD_MS=250, got {TAP_CLICK_THRESHOLD_MS}"
        ));
    }
    if INITIAL_VIEW_TIMEOUT.as_secs() == 0 || RESUME_BACKOFF.is_empty() {
        return Err("timeout and resume backoff schedule must be non-empty".to_owned());
    }
    if RECORDED_CAPABILITY_PLACEHOLDER.is_empty() {
        return Err("RECORDED_CAPABILITY_PLACEHOLDER must be non-empty".to_owned());
    }

    let quick_tap = tap_pointer_frames(12, 8, TAP_CLICK_THRESHOLD_MS - 1);
    if quick_tap.len() != 2 {
        return Err(format!(
            "expected 2 pointer frames, got {}",
            quick_tap.len()
        ));
    }
    if quick_tap[0]["event"] != "press" || quick_tap[1]["event"] != "release" {
        return Err("tap must emit press followed by release".to_owned());
    }
    if quick_tap[1]["is_click"] != json!(true) {
        return Err("hold duration strictly below threshold must set is_click=true".to_owned());
    }
    for frame in &quick_tap {
        let kind = check_client_frame(frame)
            .map_err(|err| format!("quick tap frame failed contract check: {err}"))?;
        if kind != "pointer" {
            return Err(format!("expected pointer frame kind, got {kind}"));
        }
    }

    let long_press = tap_pointer_frames(12, 8, TAP_CLICK_THRESHOLD_MS);
    if long_press[1]["is_click"] != json!(false) {
        return Err("hold duration at or above threshold must set is_click=false".to_owned());
    }
    for frame in &long_press {
        let kind = check_client_frame(frame)
            .map_err(|err| format!("long press frame failed contract check: {err}"))?;
        if kind != "pointer" {
            return Err(format!("expected pointer frame kind, got {kind}"));
        }
    }

    if check_client_frame(&json!({"type": "not_a_real_frame"})).is_ok() {
        return Err("unknown client frame type must fail contract check".to_owned());
    }
    Ok(())
}

#[test]
fn parse_view_and_session_updates_handle_views_and_input_refusals() -> Result<(), String> {
    // The embedded shell contract now requires `view_revision` on view
    // frames (production's own fixtures carry it).
    let view_frame = json!({
        "type": "view",
        "sequence": 42,
        "data": "hello android",
        "view_revision": 1
    });
    let parsed_view = parse_view_frame(&view_frame)
        .map_err(|err| format!("parse_view_frame failed: {err}"))?
        .ok_or_else(|| "expected Some(RemoteView)".to_owned())?;
    if parsed_view.sequence != 42 || parsed_view.data != "hello android" {
        return Err(format!("unexpected RemoteView: {parsed_view:?}"));
    }

    let update_view = parse_session_update(&view_frame)
        .map_err(|err| format!("parse_session_update(view) failed: {err}"))?;
    if !matches!(update_view, Some(RemoteSessionUpdate::View(ref v)) if v.sequence == 42) {
        return Err(format!(
            "expected RemoteSessionUpdate::View(42), got {update_view:?}"
        ));
    }

    // The shell contract now enumerates input_refused event/reason values;
    // this pair mirrors production's own contract fixture (lib.rs tests).
    let refusal_frame = json!({
        "type": "input_refused",
        "event": "secondary_press",
        "environment": "android",
        "reason": "no_secondary_button"
    });
    let update_refusal = parse_session_update(&refusal_frame)
        .map_err(|err| format!("parse_session_update(input_refused) failed: {err}"))?;
    match update_refusal {
        Some(RemoteSessionUpdate::InputRefused(refusal)) => {
            if refusal.event != "secondary_press" || refusal.reason != "no_secondary_button" {
                return Err(format!("unexpected refusal fields: {refusal:?}"));
            }
            if !refusal.to_string().contains("secondary_press") {
                return Err("RemoteInputRefusal Display must include event name".to_owned());
            }
        }
        other => return Err(format!("expected InputRefused, got {other:?}")),
    }

    let manifest = device_input_manifest();
    if !manifest.is_object() {
        return Err("device_input_manifest must return a JSON object".to_owned());
    }
    Ok(())
}
