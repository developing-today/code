//! Contract and backoff tests for `id_android_remote::resume`.
//!
//! Covers `RESUME_BACKOFF` schedule, `SessionDropped` display/downcast
//! classification, `is_session_drop` refusal discrimination, and
//! `resume_with_backoff` early success, empty budget, and exhaustion paths.

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};

#[test]
fn backoff_schedule_and_drop_classification() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );
    assert!(RESUME_BACKOFF.windows(2).all(|w| w[0] < w[1]));

    for (variant, expected_msg) in [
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
    ] {
        let err = Err::<(), _>(anyhow!("transport io")).context(variant).err();
        assert!(err.is_some());
        if let Some(e) = err {
            assert!(is_session_drop(&e));
            assert_eq!(e.to_string(), expected_msg);
        }
    }

    // Non-drop errors must never trigger resume.
    let refused = anyhow!("capability rejected");
    assert!(!is_session_drop(&refused));
    let wrapped = refused.context("handshake");
    assert!(!is_session_drop(&wrapped));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_empty_success_and_exhaustion() {
    // Empty budget fails immediately without invoking callbacks.
    let mut empty_attempts = Vec::new();
    let empty_res =
        resume_with_backoff::<(), _, _>(&[], |n| empty_attempts.push(n), |_n| async { Ok(()) })
            .await;
    assert!(empty_attempts.is_empty());
    assert_eq!(
        empty_res,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_string(),
        })
    );

    // Succeeds on attempt 2 and stops before attempt 3.
    let mut seen = Vec::new();
    let ok_res = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| seen.push(n),
        |attempt| async move {
            if attempt == 2 {
                Ok("joined")
            } else {
                Err(anyhow!("transient #{attempt}"))
            }
        },
    )
    .await;
    assert_eq!(ok_res, Ok("joined"));
    assert_eq!(seen, vec![1, 2]);

    // Exhaustion reports total attempts and the final error text.
    let mut fail_seen = Vec::new();
    let fail_res = resume_with_backoff::<(), _, _>(
        &RESUME_BACKOFF,
        |n| fail_seen.push(n),
        |attempt| async move { Err(anyhow!("boom #{attempt}")) },
    )
    .await;
    assert_eq!(fail_seen, vec![1, 2, 3]);
    let exhausted = match fail_res {
        Err(e) => e,
        Ok(()) => {
            assert!(false, "expected ResumeExhausted");
            return;
        }
    };
    assert_eq!(exhausted.attempts, 3);
    assert!(exhausted.last_error.contains("boom #3"));
    assert!(
        exhausted
            .to_string()
            .contains("3 reconnect attempts failed")
    );
}
