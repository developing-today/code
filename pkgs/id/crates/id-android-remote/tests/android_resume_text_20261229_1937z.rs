//! Integration tests for `id-android-remote` bounded relay resume and Android
//! IME text/key/resize frame + surface-grid clamping contracts
//! (Refs #26044, #29615, #31584).

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};
use tokio::time::Instant;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn session_dropped_variants_are_resumable_while_refusals_are_not() {
    let variants = [
        (SessionDropped::Receive, "receive world-session frame"),
        (
            SessionDropped::Closed,
            "world host closed before sending an update",
        ),
        (SessionDropped::Send, "send pointer frame to world host"),
        (
            SessionDropped::Patch,
            "screen patch did not apply to the held screen",
        ),
    ];

    for (variant, expected_msg) in variants {
        assert_eq!(format!("{variant}"), expected_msg);
        let err: anyhow::Result<()> = Err(anyhow!("underlying stream error")).context(variant);
        assert!(err.is_err());
        if let Err(wrapped) = err {
            assert!(is_session_drop(&wrapped));
        }
    }

    let host_refusal = anyhow!("host refused join").context("join world");
    assert!(!is_session_drop(&host_refusal));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_recovers_on_third_attempt_and_reports_exhaustion() -> TestResult {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();
    let recovered = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move {
            if attempt < 3 {
                Err(anyhow!("transient relay drop {attempt}"))
            } else {
                Ok("rejoined")
            }
        },
    )
    .await?;

    assert_eq!(recovered, "rejoined");
    assert_eq!(attempts_seen, vec![1, 2, 3]);
    assert_eq!(started.elapsed(), RESUME_BACKOFF.iter().sum::<Duration>());

    let empty_err = resume_with_backoff::<(), _, _>(
        &[],
        |_| {},
        |_| async { Err(anyhow!("should not run")) },
    )
    .await;
    assert_eq!(
        empty_err,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );
    Ok(())
}

#[test]
fn android_text_and_key_frames_honor_utf8_bounds_and_terminal_bytes() -> TestResult {
    assert!(text_frame("").is_err());

    let exact_utf8 = "a".repeat(MAX_TEXT_BYTES);
    let paste = text_frame(&exact_utf8)?;
    assert_eq!(paste["type"], "paste");
    assert_eq!(paste["text"].as_str().map(str::len), Some(MAX_TEXT_BYTES));

    let too_long = format!("{exact_utf8}!");
    assert!(text_frame(&too_long).is_err());

    let key_table = [
        (0, RemoteKey::Enter, "0d"),
        (1, RemoteKey::Backspace, "7f"),
        (2, RemoteKey::Tab, "09"),
        (3, RemoteKey::Escape, "1b"),
        (4, RemoteKey::ArrowUp, "1b5b41"),
        (5, RemoteKey::ArrowDown, "1b5b42"),
        (6, RemoteKey::ArrowRight, "1b5b43"),
        (7, RemoteKey::ArrowLeft, "1b5b44"),
    ];
    for (code, expected_key, expected_hex) in key_table {
        assert_eq!(RemoteKey::from_code(code), Some(expected_key));
        let frame = key_frame(expected_key)?;
        assert_eq!(frame["type"], "input");
        assert_eq!(frame["data_hex"], expected_hex);
    }
    assert_eq!(RemoteKey::from_code(-1), None);
    assert_eq!(RemoteKey::from_code(8), None);
    Ok(())
}

#[test]
fn resize_frame_and_surface_grid_enforce_contract_bounds() -> TestResult {
    let min_resize = resize_frame(1, 1)?;
    assert_eq!(min_resize["type"], "resize");
    assert_eq!(min_resize["width"].as_u64(), Some(1));
    assert_eq!(min_resize["height"].as_u64(), Some(1));

    let max_resize = resize_frame(MAX_GRID_COLUMNS, MAX_GRID_ROWS)?;
    assert_eq!(
        max_resize["width"].as_u64(),
        Some(u64::from(MAX_GRID_COLUMNS))
    );
    assert_eq!(
        max_resize["height"].as_u64(),
        Some(u64::from(MAX_GRID_ROWS))
    );

    assert!(resize_frame(0, 24).is_err());
    assert!(resize_frame(80, 0).is_err());
    assert!(resize_frame(MAX_GRID_COLUMNS + 1, 24).is_err());
    assert!(resize_frame(80, MAX_GRID_ROWS + 1).is_err());

    assert_eq!(grid_for_surface(1080.0, 2000.0, 20.0, 40.0), Some((54, 50)));
    assert_eq!(grid_for_surface(5.0, 5.0, 20.0, 20.0), Some((1, 1)));
    assert_eq!(
        grid_for_surface(1_000_000.0, 1_000_000.0, 1.0, 1.0),
        Some((MAX_GRID_COLUMNS, MAX_GRID_ROWS))
    );
    assert_eq!(grid_for_surface(0.0, 100.0, 10.0, 10.0), None);
    assert_eq!(grid_for_surface(100.0, -5.0, 10.0, 10.0), None);
    assert_eq!(grid_for_surface(f32::NAN, 100.0, 10.0, 10.0), None);
    assert_eq!(grid_for_surface(100.0, 100.0, f32::INFINITY, 10.0), None);
    Ok(())
}
