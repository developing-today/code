//! Cross-platform Android shell input, key-code mapping, resize bounds,
//! and session-drop resume classification parity tests for
//! `id-android-remote` (Refs #29615, Refs #26044, Refs #5855, Refs #5781).

use std::error::Error;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{RESUME_BACKOFF, SessionDropped, is_session_drop};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, key_frame, resize_frame,
    text_frame,
};
use id_android_remote::{
    TAP_CLICK_THRESHOLD_MS, check_client_frame, device_input_manifest, tap_pointer_frames,
};

#[test]
fn android_remote_key_codes_and_text_frames_match_shell_contract() -> Result<(), Box<dyn Error>> {
    assert_eq!(MAX_TEXT_BYTES, 4096);
    assert_eq!(MAX_GRID_COLUMNS, 500);
    assert_eq!(MAX_GRID_ROWS, 200);

    // Every NativeBridge.kt key code 0..=7 maps to a RemoteKey whose frame validates.
    for code in 0..=7 {
        let key = RemoteKey::from_code(code)
            .ok_or_else(|| format!("missing RemoteKey for NativeBridge code {code}"))?;
        assert!(!key.bytes().is_empty());
        let frame = key_frame(key)?;
        check_client_frame(&frame)?;
        assert_eq!(frame["type"], "input");
    }
    assert!(RemoteKey::from_code(-1).is_none());
    assert!(RemoteKey::from_code(8).is_none());

    // Exact MAX_TEXT_BYTES succeeds; MAX_TEXT_BYTES + 1 fails closed.
    let at_cap = text_frame(&"a".repeat(MAX_TEXT_BYTES))?;
    check_client_frame(&at_cap)?;
    assert_eq!(at_cap["type"], "paste");
    assert!(text_frame(&"a".repeat(MAX_TEXT_BYTES + 1)).is_err());

    // Resize bounds align with native and TUI shells (500x200).
    let at_grid_cap = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    check_client_frame(&at_grid_cap)?;
    assert_eq!(at_grid_cap["type"], "resize");
    assert!(resize_frame(0, 24).is_err());
    assert!(resize_frame(80, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());
    Ok(())
}

#[test]
fn android_tap_synthesis_manifest_and_session_drop_classification() -> Result<(), Box<dyn Error>> {
    assert_eq!(TAP_CLICK_THRESHOLD_MS, 250);
    assert_eq!(RESUME_BACKOFF.len(), 3);

    let frames = tap_pointer_frames(64, 48, 80);
    assert!(!frames.is_empty());
    for frame in &frames {
        check_client_frame(frame)?;
    }

    let manifest = device_input_manifest();
    assert!(manifest.is_object());

    for variant in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
    ] {
        let err = Err::<(), _>(anyhow!("socket reset"))
            .context(variant)
            .err()
            .ok_or_else(|| format!("expected context error for {variant:?}"))?;
        assert!(is_session_drop(&err));
    }

    let auth_refusal = anyhow!("unauthorized capability");
    assert!(!is_session_drop(&auth_refusal));
    Ok(())
}
