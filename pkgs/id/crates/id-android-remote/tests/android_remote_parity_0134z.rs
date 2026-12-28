//! Android remote pointer tap threshold boundary, multi-sequence view frames,
//! and fail-closed session/endpoint parsing tests for `id-android-remote`
//! (Refs #4403, #3447).

use std::time::Duration;

use id_android_remote::{
    INITIAL_VIEW_TIMEOUT, RECORDED_CAPABILITY_PLACEHOLDER, RemoteSessionUpdate,
    TAP_CLICK_THRESHOLD_MS, check_client_frame, device_input_manifest, parse_endpoint_addr,
    parse_session_update, parse_view_frame, tap_pointer_frames,
};
use serde_json::json;

#[test]
fn tap_pointer_threshold_boundaries_and_device_manifest_validate_cleanly() -> Result<(), String> {
    if INITIAL_VIEW_TIMEOUT != Duration::from_secs(30)
        || TAP_CLICK_THRESHOLD_MS != 250
        || RECORDED_CAPABILITY_PLACEHOLDER != "recorded-capability"
    {
        return Err("android-remote protocol constants drifted".to_owned());
    }

    // Exercise exact tap threshold boundaries (below, equal, above) across screen coordinates.
    let samples = [
        (0_u16, 0_u16, 0_u64),
        (16_u16, 24_u16, TAP_CLICK_THRESHOLD_MS - 1),
        (540_u16, 960_u16, TAP_CLICK_THRESHOLD_MS),
        (1080_u16, 2400_u16, TAP_CLICK_THRESHOLD_MS + 1),
    ];
    for (x, y, held_ms) in samples {
        let frames = tap_pointer_frames(x, y, held_ms);
        if frames.is_empty() {
            return Err(format!(
                "tap_pointer_frames({x}, {y}, {held_ms}) produced no frames"
            ));
        }
        for frame in &frames {
            check_client_frame(frame)
                .map_err(|err| format!("invalid client frame for ({x},{y},{held_ms}): {err}"))?;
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
fn monotonic_view_sequences_and_malformed_session_or_endpoint_inputs_fail_closed()
-> Result<(), String> {
    for seq in [0_u64, 1, 42] {
        let payload = format!("android-super-roc-seq-{seq}");
        let raw = json!({
            "type": "view",
            "sequence": seq,
            "view_revision": seq,
            "data": payload
        });
        let view = parse_view_frame(&raw)
            .map_err(|err| format!("parse_view_frame failed for seq {seq}: {err}"))?
            .ok_or_else(|| format!("expected Some(RemoteView) for seq {seq}"))?;
        if view.sequence != seq || view.data != payload {
            return Err(format!("view mismatch for seq {seq}: {view:?}"));
        }

        let update = parse_session_update(&raw)
            .map_err(|err| format!("parse_session_update failed for seq {seq}: {err}"))?
            .ok_or_else(|| format!("expected Some(RemoteSessionUpdate) for seq {seq}"))?;
        if update != RemoteSessionUpdate::View(view) {
            return Err(format!("session update mismatch for seq {seq}: {update:?}"));
        }
    }

    // Unknown or non-object session frames and malformed endpoints must fail closed.
    for invalid_frame in [
        json!({}),
        json!({"type": "heartbeat_v99"}),
        json!({"type": "view", "sequence": "bad"}),
    ] {
        if parse_session_update(&invalid_frame).is_ok() {
            return Err(format!(
                "expected fail-closed error for invalid session frame {invalid_frame}"
            ));
        }
    }

    for invalid_addr in [
        "",
        "   ",
        "localhost",
        "127.0.0.1:0:extra",
        "999.999.999.999:80",
    ] {
        if parse_endpoint_addr(invalid_addr).is_ok() {
            return Err(format!(
                "expected parse_endpoint_addr error for {invalid_addr:?}"
            ));
        }
    }
    Ok(())
}
