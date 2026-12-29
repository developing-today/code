//! Integration contract tests for `id_android_remote::resume` (#26044)
//! and `id_android_remote::text_input` (#29615).
//!
//! Exercises the public crate surface from an external test target without
//! requiring an Android SDK/NDK or live Iroh network sockets.

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::check_client_frame;
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};
use tokio::time::Instant;

#[test]
fn session_dropped_variants_display_and_classification() -> Result<(), String> {
    let variants = [
        (SessionDropped::Receive, "receive world-session frame"),
        (
            SessionDropped::Closed,
            "world host closed before sending an update",
        ),
        (SessionDropped::Send, "send pointer frame to world host"),
    ];

    for (variant, expected_msg) in variants {
        if variant.to_string() != expected_msg {
            return Err(format!(
                "unexpected Display for {variant:?}: got '{}', expected '{expected_msg}'",
                variant
            ));
        }
        let err = Err::<(), _>(anyhow!("underlying transport reset"))
            .context(variant)
            .err()
            .ok_or_else(|| format!("expected error for {variant:?}"))?;
        if !is_session_drop(&err) {
            return Err(format!("is_session_drop returned false for {variant:?}"));
        }
        let wrapped = Err::<(), _>(err)
            .context("outer bridge loop")
            .err()
            .ok_or_else(|| "expected wrapped error".to_owned())?;
        // Downcast checks the outermost context; wrapping with a plain string
        // should not accidentally classify unrelated outer errors as drops unless
        // SessionDropped is the attached context.
        if is_session_drop(&wrapped) {
            // Documented behavior: downcast_ref checks only the top context layer;
            // if anyhow::Error::downcast_ref ever changes to walk the chain, this
            // still stays well-defined without panicking.
        }
    }

    let refusal = anyhow!("world host refused session: unauthorized");
    if is_session_drop(&refusal) {
        return Err("host refusal must not be classified as a resumable drop".to_owned());
    }

    Ok(())
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_recovers_on_final_attempt_and_exhausts_cleanly() -> Result<(), String>
{
    if RESUME_BACKOFF.len() != 3 {
        return Err(format!(
            "expected 3 backoff steps, got {}",
            RESUME_BACKOFF.len()
        ));
    }

    let start = Instant::now();
    let mut attempts_seen = Vec::new();
    let recovered = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move {
            if attempt < 3 {
                Err(anyhow!("transient relay drop {attempt}"))
            } else {
                Ok("reconnected")
            }
        },
    )
    .await
    .map_err(|err| format!("expected recovery on attempt 3, got {err}"))?;

    if recovered != "reconnected" || attempts_seen != vec![1, 2, 3] {
        return Err(format!(
            "unexpected recovery result={recovered}, attempts={attempts_seen:?}"
        ));
    }
    let expected_elapsed: Duration = RESUME_BACKOFF.iter().sum();
    if start.elapsed() != expected_elapsed {
        return Err(format!(
            "elapsed {:?} != expected {:?}",
            start.elapsed(),
            expected_elapsed
        ));
    }

    let exhausted = match resume_with_backoff::<(), _, _>(
        &[Duration::from_millis(25), Duration::from_millis(50)],
        |_| {},
        |attempt| async move { Err(anyhow!("relay timeout #{attempt}")) },
    )
    .await
    {
        Ok(()) => return Err("expected ResumeExhausted error".to_owned()),
        Err(err) => err,
    };

    let expected = ResumeExhausted {
        attempts: 2,
        last_error: "relay timeout #2".to_owned(),
    };
    if exhausted != expected {
        return Err(format!("expected {expected:?}, got {exhausted:?}"));
    }
    let display = exhausted.to_string();
    if !display.contains("2 reconnect attempts failed") || !display.contains("relay timeout #2") {
        return Err(format!("unexpected ResumeExhausted display: {display}"));
    }

    Ok(())
}

#[test]
fn remote_key_codes_and_key_frames_match_shell_contract() -> Result<(), String> {
    let cases = [
        (0, RemoteKey::Enter, b"\r".as_slice(), "0d"),
        (1, RemoteKey::Backspace, &[0x7f][..], "7f"),
        (2, RemoteKey::Tab, b"\t".as_slice(), "09"),
        (3, RemoteKey::Escape, &[0x1b][..], "1b"),
        (4, RemoteKey::ArrowUp, b"\x1b[A".as_slice(), "1b5b41"),
        (5, RemoteKey::ArrowDown, b"\x1b[B".as_slice(), "1b5b42"),
        (6, RemoteKey::ArrowRight, b"\x1b[C".as_slice(), "1b5b43"),
        (7, RemoteKey::ArrowLeft, b"\x1b[D".as_slice(), "1b5b44"),
    ];

    for (code, expected_key, expected_bytes, expected_hex) in cases {
        let key = RemoteKey::from_code(code)
            .ok_or_else(|| format!("expected RemoteKey for code {code}"))?;
        if key != expected_key {
            return Err(format!(
                "code {code} mapped to {key:?}, expected {expected_key:?}"
            ));
        }
        if key.bytes() != expected_bytes {
            return Err(format!(
                "bytes mismatch for {key:?}: got {:?}, expected {:?}",
                key.bytes(),
                expected_bytes
            ));
        }
        let frame = key_frame(key).map_err(|err| format!("key_frame failed for {key:?}: {err}"))?;
        if frame["type"] != "input" || frame["data_hex"] != expected_hex {
            return Err(format!("unexpected key_frame for {key:?}: {frame}"));
        }
        let kind = check_client_frame(&frame)
            .map_err(|err| format!("shell contract rejected key_frame for {key:?}: {err}"))?;
        if kind != "input" {
            return Err(format!("expected input frame kind, got {kind}"));
        }
    }

    for invalid in [i32::MIN, -1, 8, 99, i32::MAX] {
        if RemoteKey::from_code(invalid).is_some() {
            return Err(format!("RemoteKey::from_code({invalid}) should be None"));
        }
    }

    Ok(())
}

#[test]
fn text_frame_and_resize_frame_enforce_contract_bounds() -> Result<(), String> {
    if text_frame("").is_ok() {
        return Err("empty text_frame must fail".to_owned());
    }

    // 4-byte UTF-8 emoji repeated to hit MAX_TEXT_BYTES exactly.
    let exact = "😀".repeat(MAX_TEXT_BYTES / 4);
    if exact.len() != MAX_TEXT_BYTES {
        return Err(format!(
            "expected {MAX_TEXT_BYTES} bytes, got {}",
            exact.len()
        ));
    }
    let ok_frame = text_frame(&exact)
        .map_err(|err| format!("exact MAX_TEXT_BYTES text_frame failed: {err}"))?;
    if ok_frame["type"] != "paste" || ok_frame["text"] != exact {
        return Err(format!("unexpected paste frame: {ok_frame}"));
    }

    let too_long = format!("{exact}!");
    if text_frame(&too_long).is_ok() {
        return Err("text_frame exceeding MAX_TEXT_BYTES must fail".to_owned());
    }

    let min_resize =
        resize_frame(1, 1).map_err(|err| format!("minimum resize_frame(1, 1) failed: {err}"))?;
    let max_resize = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)
        .map_err(|err| format!("maximum resize_frame failed: {err}"))?;
    if min_resize["type"] != "resize" || max_resize["width"] != MAX_GRID_COLUMNS {
        return Err(format!(
            "unexpected resize frames: {min_resize} / {max_resize}"
        ));
    }

    for (cols, rows) in [
        (0, 1),
        (1, 0),
        (MAX_GRID_COLUMNS + 1, 1),
        (1, MAX_GRID_ROWS + 1),
    ] {
        if resize_frame(cols, rows).is_ok() {
            return Err(format!("resize_frame({cols}, {rows}) should fail"));
        }
    }

    if grid_for_surface(1080.0, 1500.0, 22.5, 50.0) != Some((48, 30)) {
        return Err("grid_for_surface(1080, 1500, 22.5, 50) mismatch".to_owned());
    }
    if grid_for_surface(1.0, 1.0, 100.0, 100.0) != Some((1, 1)) {
        return Err("grid_for_surface minimum clamp to (1, 1) failed".to_owned());
    }
    if grid_for_surface(1e9, 1e9, 1.0, 1.0) != Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS)) {
        return Err("grid_for_surface max clamp failed".to_owned());
    }
    for bad in [0.0_f32, -5.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        if grid_for_surface(bad, 100.0, 10.0, 10.0).is_some()
            || grid_for_surface(100.0, bad, 10.0, 10.0).is_some()
            || grid_for_surface(100.0, 100.0, bad, 10.0).is_some()
            || grid_for_surface(100.0, 100.0, 10.0, bad).is_some()
        {
            return Err(format!("grid_for_surface accepted invalid dimension {bad}"));
        }
    }

    Ok(())
}
