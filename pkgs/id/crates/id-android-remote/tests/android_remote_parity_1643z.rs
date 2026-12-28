//! Android surface-grid clamping, text-frame byte-ceiling enforcement, and
//! reconnect backoff/session-drop classification parity tests for
//! `id-android-remote` (Refs #1831, Refs #7938).

use std::error::Error;

use id_android_remote::resume::{RESUME_BACKOFF, SessionDropped, is_session_drop};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

#[test]
fn grid_for_surface_clamps_to_contract_bounds_and_rejects_invalid_geometry() {
    assert_eq!(
        grid_for_surface(1080.0, 2400.0, 10.0, 20.0),
        Some((108, 120))
    );
    assert_eq!(
        grid_for_surface(1_000_000.0, 1_000_000.0, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );
    assert_eq!(grid_for_surface(5.0, 5.0, 20.0, 20.0), Some((1, 1)));

    assert_eq!(grid_for_surface(0.0, 100.0, 10.0, 10.0), None);
    assert_eq!(grid_for_surface(100.0, -1.0, 10.0, 10.0), None);
    assert_eq!(grid_for_surface(f32::NAN, 100.0, 10.0, 10.0), None);
    assert_eq!(grid_for_surface(100.0, 100.0, f32::INFINITY, 10.0), None);
}

#[test]
fn text_frame_enforces_max_text_bytes_and_remote_key_frames_stay_valid()
-> Result<(), Box<dyn Error>> {
    let at_limit = "a".repeat(MAX_TEXT_BYTES);
    let ok_frame = text_frame(&at_limit)?;
    // Text frames carry type "paste" on current main (text_input.rs); key
    // frames below keep "input".
    assert_eq!(ok_frame["type"], "paste");

    let over_limit = "a".repeat(MAX_TEXT_BYTES + 1);
    assert!(text_frame(&over_limit).is_err());

    let enter_frame = key_frame(RemoteKey::Enter)?;
    assert_eq!(enter_frame["type"], "input");

    let resize = resize_frame(80, 24)?;
    assert_eq!(resize["type"], "resize");

    assert_eq!(RESUME_BACKOFF.len(), 3);
    assert!(RESUME_BACKOFF[0] < RESUME_BACKOFF[1] && RESUME_BACKOFF[1] < RESUME_BACKOFF[2]);
    let drop_err = anyhow::Error::msg("socket closed").context(SessionDropped::Closed);
    assert!(is_session_drop(&drop_err));
    Ok(())
}
