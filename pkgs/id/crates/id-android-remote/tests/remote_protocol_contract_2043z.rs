//! Integration tests for `id_android_remote` tap pointer frames, contract checks, and bounded resume.
//!
//! Refs #1831, #26044.

use std::time::Duration;

use anyhow::anyhow;
use id_android_remote::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, TAP_CLICK_THRESHOLD_MS, check_client_frame,
    is_session_drop, resume_with_backoff, tap_pointer_frames,
};
use serde_json::json;

#[test]
fn tap_pointer_frames_classify_click_boundary_and_pass_shell_contract() {
    let quick_frames = tap_pointer_frames(12, 5, TAP_CLICK_THRESHOLD_MS - 1);
    assert_eq!(quick_frames.len(), 2);
    assert_eq!(quick_frames[0]["type"], "pointer");
    assert_eq!(quick_frames[0]["event"], "press");
    assert_eq!(quick_frames[0]["environment"], "android");
    assert_eq!(quick_frames[0]["x"], 12);
    assert_eq!(quick_frames[0]["y"], 5);

    assert_eq!(quick_frames[1]["event"], "release");
    assert_eq!(quick_frames[1]["button"], "primary");
    assert_eq!(quick_frames[1]["is_click"], true);

    for frame in &quick_frames {
        assert!(check_client_frame(frame).is_ok());
    }

    let long_press = tap_pointer_frames(3, 9, TAP_CLICK_THRESHOLD_MS);
    assert_eq!(long_press.len(), 2);
    assert_eq!(long_press[1]["is_click"], false);
    for frame in &long_press {
        assert!(check_client_frame(frame).is_ok());
    }

    let malformed = json!({
        "type": "not_a_real_frame_kind",
        "environment": "android"
    });
    assert!(check_client_frame(&malformed).is_err());
}

#[test]
fn is_session_drop_distinguishes_typed_drops_from_plain_errors() {
    for variant in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ] {
        let direct = anyhow::Error::new(variant);
        assert!(is_session_drop(&direct));
        let wrapped = anyhow!("underlying transport reset").context(variant);
        assert!(is_session_drop(&wrapped));
        assert!(!variant.to_string().is_empty());
    }

    let refusal = anyhow!("host refused join capability");
    assert!(!is_session_drop(&refusal));
}

#[tokio::test]
async fn resume_with_backoff_handles_empty_recovery_and_exhaustion() {
    assert_eq!(RESUME_BACKOFF.len(), 3);
    assert!(RESUME_BACKOFF[0] < RESUME_BACKOFF[1]);
    assert!(RESUME_BACKOFF[1] < RESUME_BACKOFF[2]);

    // Empty budget fails immediately with 0 attempts.
    let empty_res: Result<(), ResumeExhausted> =
        resume_with_backoff(&[], |_| {}, |_| async { Ok(()) }).await;
    assert!(matches!(
        empty_res,
        Err(ResumeExhausted { attempts: 0, .. })
    ));

    // Succeeding on attempt 2 stops retrying and returns the joined value.
    let mut seen_attempts = Vec::new();
    let zero_delays = [Duration::ZERO, Duration::ZERO, Duration::ZERO];
    let recovered = resume_with_backoff(
        &zero_delays,
        |attempt| seen_attempts.push(attempt),
        |attempt| async move {
            if attempt < 2 {
                Err(anyhow!("transient relay drop {attempt}"))
            } else {
                Ok("joined-session")
            }
        },
    )
    .await;
    assert_eq!(recovered, Ok("joined-session"));
    assert_eq!(seen_attempts, vec![1, 2]);

    // Failing all attempts returns ResumeExhausted with the final error.
    let mut exhausted_attempts = Vec::new();
    let exhausted: Result<(), ResumeExhausted> = resume_with_backoff(
        &zero_delays,
        |attempt| exhausted_attempts.push(attempt),
        |attempt| async move { Err(anyhow!("relay unreachable #{attempt}")) },
    )
    .await;
    assert_eq!(exhausted_attempts, vec![1, 2, 3]);
    assert!(matches!(
        exhausted,
        Err(ResumeExhausted {
            attempts: 3,
            ref last_error,
        }) if last_error.contains("relay unreachable #3")
    ));
}
