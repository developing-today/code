//! Android remote-drive pointer tap synthesis, client/server frame validation,
//! device-input manifest, and fail-closed endpoint parsing tests for
//! `id-android-remote` (Refs #1831, Refs #32029).

use std::time::Duration;

use id_android_remote::{
    INITIAL_VIEW_TIMEOUT, RECORDED_CAPABILITY_PLACEHOLDER, RemoteSessionUpdate,
    TAP_CLICK_THRESHOLD_MS, check_client_frame, device_input_manifest, parse_endpoint_addr,
    parse_session_update, parse_view_frame, tap_pointer_frames,
};
use serde_json::json;

#[test]
fn tap_pointer_frames_and_device_input_manifest_satisfy_contract() -> Result<(), String> {
    if INITIAL_VIEW_TIMEOUT != Duration::from_secs(30)
        || TAP_CLICK_THRESHOLD_MS != 250
        || RECORDED_CAPABILITY_PLACEHOLDER != "recorded-capability"
    {
        return Err("android-remote protocol constants drifted".to_owned());
    }

    // Short tap and long press both emit valid client frames.
    for (x, y, held) in [(0u16, 0u16, 40u64), (120, 80, TAP_CLICK_THRESHOLD_MS + 100)] {
        let frames = tap_pointer_frames(x, y, held);
        if frames.is_empty() {
            return Err(format!(
                "tap_pointer_frames({x}, {y}, {held}) returned empty"
            ));
        }
        for frame in &frames {
            check_client_frame(frame)
                .map_err(|e| format!("client frame rejected for ({x},{y},{held}): {e}"))?;
        }
    }

    let manifest = device_input_manifest();
    if !manifest.is_object() {
        return Err(format!(
            "expected JSON object from device_input_manifest, got {manifest}"
        ));
    }
    Ok(())
}

#[test]
fn server_frame_parsing_and_endpoint_addr_validation_fail_closed() -> Result<(), String> {
    let view_frame = json!({
        "type": "view",
        "sequence": 12,
        "view_revision": 12,
        "data": "super-roc-android-view"
    });
    let view = parse_view_frame(&view_frame)
        .map_err(|e| format!("parse_view_frame failed: {e}"))?
        .ok_or_else(|| "expected Some(RemoteView) for view frame".to_owned())?;
    if view.sequence != 12 || view.data != "super-roc-android-view" {
        return Err(format!("unexpected RemoteView fields: {view:?}"));
    }

    let update = parse_session_update(&view_frame)
        .map_err(|e| format!("parse_session_update failed: {e}"))?
        .ok_or_else(|| "expected Some(RemoteSessionUpdate)".to_owned())?;
    if update != RemoteSessionUpdate::View(view) {
        return Err(format!("unexpected RemoteSessionUpdate: {update:?}"));
    }

    for unknown in [json!({"type": "unknown_op"}), json!({"type": "pong"})] {
        if parse_session_update(&unknown).is_ok() {
            return Err(format!("expected fail-closed error for {unknown}"));
        }
    }

    for bad_addr in ["", "not-an-endpoint", "127.0.0.1:99999"] {
        if parse_endpoint_addr(bad_addr).is_ok() {
            return Err(format!(
                "expected parse_endpoint_addr error for {bad_addr:?}"
            ));
        }
    }
    Ok(())
}
