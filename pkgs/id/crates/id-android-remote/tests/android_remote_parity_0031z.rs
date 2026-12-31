//! Additive Android remote session resume, IME text/key framing, and surface
//! grid sizing parity tests for `id-android-remote` (Refs #1831, Refs #32029).

use std::time::Duration;

use id_android_remote::resume::{RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, RemoteKey, grid_for_surface, key_frame, resize_frame,
    text_frame,
};

#[test]
fn resume_backoff_schedule_and_drop_classification_match_android_contract() -> Result<(), String> {
    if RESUME_BACKOFF
        != [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    {
        return Err(format!(
            "unexpected RESUME_BACKOFF schedule: {RESUME_BACKOFF:?}"
        ));
    }

    for kind in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ] {
        let wrapped = anyhow::Error::msg("transport reset").context(kind);
        if !is_session_drop(&wrapped) || kind.to_string().is_empty() {
            return Err(format!("{kind:?} failed drop classification or Display"));
        }
    }

    let policy_refusal = anyhow::anyhow!("capability denied by host");
    if is_session_drop(&policy_refusal) {
        return Err("non-drop host refusal must not trigger reconnect backoff".to_owned());
    }

    let exhausted = ResumeExhausted {
        attempts: RESUME_BACKOFF.len(),
        last_error: "peer unreachable".to_owned(),
    };
    let rendered = exhausted.to_string();
    if !rendered.contains("3 reconnect attempts") || !rendered.contains("peer unreachable") {
        return Err(format!("unexpected ResumeExhausted Display: {rendered}"));
    }
    Ok(())
}

#[test]
fn ime_text_key_and_surface_grid_framing_enforce_exact_bounds() -> Result<(), String> {
    let key_cases = [
        (0, RemoteKey::Enter, b"\r".as_slice()),
        (1, RemoteKey::Backspace, &[0x7f]),
        (2, RemoteKey::Tab, b"\t"),
        (3, RemoteKey::Escape, &[0x1b]),
        (4, RemoteKey::ArrowUp, b"\x1b[A"),
        (5, RemoteKey::ArrowDown, b"\x1b[B"),
        (6, RemoteKey::ArrowRight, b"\x1b[C"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D"),
    ];
    for (code, expected_key, expected_bytes) in key_cases {
        if RemoteKey::from_code(code) != Some(expected_key)
            || expected_key.bytes() != expected_bytes
        {
            return Err(format!("RemoteKey mapping drifted for code {code}"));
        }
        let frame = key_frame(expected_key)
            .map_err(|e| format!("key_frame({expected_key:?}) failed: {e}"))?;
        if frame["type"] != "input" {
            return Err(format!("expected input frame type, got {frame}"));
        }
    }
    if RemoteKey::from_code(-1).is_some() || RemoteKey::from_code(8).is_some() {
        return Err("out-of-range RemoteKey code was accepted".to_owned());
    }

    if text_frame("").is_ok() {
        return Err("empty IME text_frame must fail closed".to_owned());
    }
    let ok_text =
        text_frame("hello-roc").map_err(|e| format!("non-empty text_frame failed: {e}"))?;
    // Runtime adjudication (lane C r2): production's text_frame emits a
    // "paste" frame on current main, pinned by text_input.rs's own unit
    // test against the shell-contract.v1.json paste oracle; this series
    // expected the older "input" framing.
    if ok_text["type"] != "paste" {
        return Err(format!("unexpected text_frame payload: {ok_text}"));
    }

    for (cols, rows) in [
        (0, 24),
        (80, 0),
        (MAX_GRID_COLUMNS + 1, 24),
        (80, MAX_GRID_ROWS + 1),
    ] {
        if resize_frame(cols, rows).is_ok() {
            return Err(format!(
                "out-of-bounds resize_frame({cols}, {rows}) was accepted"
            ));
        }
    }
    let ok_resize = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)
        .map_err(|e| format!("max-bounds resize_frame failed: {e}"))?;
    if ok_resize["type"] != "resize" {
        return Err(format!("unexpected resize_frame payload: {ok_resize}"));
    }

    if grid_for_surface(0.0, 200.0, 10.0, 20.0).is_some()
        || grid_for_surface(f32::NAN, 200.0, 10.0, 20.0).is_some()
        || grid_for_surface(200.0, 400.0, 0.0, 20.0).is_some()
    {
        return Err("invalid surface dimensions produced a grid".to_owned());
    }
    if grid_for_surface(1_000_000.0, 1_000_000.0, 1.0, 1.0)
        != Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    {
        return Err("oversized surface failed to clamp to max grid dimensions".to_owned());
    }
    Ok(())
}
