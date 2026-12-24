#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_android_remote::{
    INITIAL_VIEW_TIMEOUT, RECORDED_CAPABILITY_PLACEHOLDER, RemoteSessionUpdate,
    TAP_CLICK_THRESHOLD_MS, check_client_frame, parse_endpoint_addr, parse_session_update,
    parse_view_frame, tap_pointer_frames,
};
use serde_json::json;

#[test]
fn tap_pointer_frames_and_constants_match_contract() {
    assert_eq!(INITIAL_VIEW_TIMEOUT, Duration::from_secs(30));
    assert_eq!(TAP_CLICK_THRESHOLD_MS, 250);
    assert_eq!(RECORDED_CAPABILITY_PLACEHOLDER, "recorded-capability");

    let frames = tap_pointer_frames(10, 20, 50);
    assert!(!frames.is_empty());
    for frame in &frames {
        assert!(check_client_frame(frame).is_ok());
    }
}

#[test]
fn parse_view_and_session_update_handle_view_and_invalid_endpoint() {
    let view_frame = json!({
        "type": "view",
        "sequence": 4,
        "view_revision": 4,
        "data": "hello screen"
    });
    let view = parse_view_frame(&view_frame).unwrap().unwrap();
    assert_eq!(view.sequence, 4);
    assert_eq!(view.data, "hello screen");

    let update = parse_session_update(&view_frame).unwrap().unwrap();
    assert_eq!(update, RemoteSessionUpdate::View(view));

    // The embedded contract check is fail-closed: a frame kind the
    // contract does not name as a server frame is an error, not an
    // ignored frame.
    assert!(parse_session_update(&json!({"type": "pong"})).is_err());

    assert!(parse_endpoint_addr("not-a-valid-endpoint").is_err());
}
