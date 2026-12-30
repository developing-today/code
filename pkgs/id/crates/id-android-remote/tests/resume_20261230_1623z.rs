//! Integration tests for `id_android_remote::resume` (#26044, #31584).
//!
//! Covers `RESUME_BACKOFF` budget constants, `SessionDropped` display text and
//! `is_session_drop` classification across wrapped anyhow context chains,
//! `ResumeExhausted` formatting, and `resume_with_backoff` success, retry,
//! empty-budget, and exhaustion behavior under paused Tokio time.

use std::time::Duration;

use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};

#[test]
fn resume_backoff_and_session_dropped_classification() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

    let cases = [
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

    for (variant, expected_text) in cases {
        assert_eq!(variant.to_string(), expected_text);
        let wrapped = anyhow::anyhow!("io reset").context(variant);
        assert!(is_session_drop(&wrapped));
    }

    let non_drop = anyhow::anyhow!("host refused capability");
    assert!(!is_session_drop(&non_drop));
}

#[test]
fn resume_exhausted_display_format() {
    let err = ResumeExhausted {
        attempts: 3,
        last_error: String::from("connection refused"),
    };
    assert_eq!(
        err.to_string(),
        "relay dropped and 3 reconnect attempts failed: connection refused"
    );
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_empty_budget_fails_immediately() {
    let mut attempts_seen = Vec::new();
    let result = resume_with_backoff::<u32, _, _>(
        &[],
        |n| attempts_seen.push(n),
        |_| async { Ok(42) },
    )
    .await;

    assert!(attempts_seen.is_empty());
    assert_eq!(
        result,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: String::from("no reconnect attempt was allowed"),
        })
    );
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_succeeds_after_transient_failures() {
    let mut attempts_seen = Vec::new();
    let result = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| attempts_seen.push(n),
        |attempt| async move {
            if attempt < 3 {
                Err(anyhow::anyhow!("transient relay failure #{attempt}"))
            } else {
                Ok("rejoined-session")
            }
        },
    )
    .await;

    assert_eq!(result, Ok("rejoined-session"));
    assert_eq!(attempts_seen, vec![1, 2, 3]);
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_reports_last_error_when_budget_exhausted() {
    let schedule = [Duration::from_millis(10), Duration::from_millis(20)];
    let mut attempts_seen = Vec::new();
    let result = resume_with_backoff::<(), _, _>(
        &schedule,
        |n| attempts_seen.push(n),
        |attempt| async move { Err(anyhow::anyhow!("join attempt {attempt} timed out")) },
    )
    .await;

    assert_eq!(attempts_seen, vec![1, 2]);
    assert_eq!(
        result,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: String::from("join attempt 2 timed out"),
        })
    );
}
