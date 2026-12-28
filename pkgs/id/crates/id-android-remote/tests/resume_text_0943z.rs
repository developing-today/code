//! Additive integration tests for `id_android_remote::resume` (#26044)
//! and `id_android_remote::text_input` (#29615) edge cases.

use std::time::Duration;

use anyhow::anyhow;
use id_android_remote::check_client_frame;
use id_android_remote::resume::{ResumeExhausted, resume_with_backoff};
use id_android_remote::text_input::{
    MAX_GRID_COLUMNS, MAX_GRID_ROWS, MAX_TEXT_BYTES, RemoteKey, grid_for_surface, key_frame,
    resize_frame, text_frame,
};

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_succeeds_immediately_without_exhausting() -> Result<(), String> {
    let mut observed = Vec::new();
    let res = resume_with_backoff(
        &[Duration::from_millis(10), Duration::from_millis(20)],
        |attempt| observed.push(attempt),
        |attempt| async move {
            if attempt == 1 {
                Ok("immediate-ok")
            } else {
                Err(anyhow!("unexpected second attempt"))
            }
        },
    )
    .await
    .map_err(|err| format!("expected immediate recovery, got {err}"))?;

    if res != "immediate-ok" || observed != vec![1] {
        return Err(format!("unexpected res={res}, observed={observed:?}"));
    }

    // Empty backoff slice fails cleanly after zero attempts or single exhaustion path.
    let err: Result<(), ResumeExhausted> = resume_with_backoff(
        &[Duration::from_millis(5)],
        |_| {},
        |_| async move { Err(anyhow!("offline")) },
    )
    .await;
    if err.is_ok() {
        return Err("expected exhaustion error".to_owned());
    }
    Ok(())
}

#[test]
fn text_resize_and_grid_enforce_upper_and_lower_bounds() -> Result<(), String> {
    let over = "a".repeat(MAX_TEXT_BYTES + 1);
    if text_frame(&over).is_ok() {
        return Err("oversize text_frame must fail".to_owned());
    }

    let ok_text = text_frame("hello-android-0943z")
        .map_err(|err| format!("valid text_frame failed: {err}"))?;
    let kind = check_client_frame(&ok_text)
        .map_err(|err| format!("check_client_frame rejected text_frame: {err}"))?;
    // Text frames carry kind "paste" on current main (text_input.rs).
    if kind != "paste" {
        return Err(format!("expected paste frame, got {kind}"));
    }

    let ok_resize = resize_frame(80, 24)
        .map_err(|err| format!("valid resize_frame failed: {err}"))?;
    let rkind = check_client_frame(&ok_resize)
        .map_err(|err| format!("check_client_frame rejected resize_frame: {err}"))?;
    if rkind != "resize" {
        return Err(format!("expected resize frame, got {rkind}"));
    }

    if resize_frame(0, 24).is_ok() || resize_frame(80, 0).is_ok() {
        return Err("zero-dimension resize_frame must fail".to_owned());
    }
    if resize_frame(MAX_GRID_COLUMNS + 1, 24).is_ok()
        || resize_frame(80, MAX_GRID_ROWS + 1).is_ok()
    {
        return Err("over-max resize_frame must fail".to_owned());
    }

    let Some((cols, rows)) = grid_for_surface(1080.0, 1920.0, 18.0, 36.0) else {
        return Err("grid_for_surface returned None for a laid-out surface".to_owned());
    };
    if cols == 0 || rows == 0 || cols > MAX_GRID_COLUMNS || rows > MAX_GRID_ROWS {
        return Err(format!("grid_for_surface out of bounds: ({cols}, {rows})"));
    }

    let esc = key_frame(RemoteKey::Escape)
        .map_err(|err| format!("key_frame Escape failed: {err}"))?;
    if esc["data_hex"] != "1b" {
        return Err(format!("unexpected Escape hex: {esc}"));
    }

    Ok(())
}
