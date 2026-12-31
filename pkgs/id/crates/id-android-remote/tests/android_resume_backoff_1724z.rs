//! Additive bounded relay-drop resume and backoff contract tests for
//! `id-android-remote::resume` (`Refs #26044`).

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn backoff_schedule_and_session_drop_classification() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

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
        assert_eq!(variant.to_string(), expected_msg);
        let wrapped: anyhow::Result<()> = Err(anyhow!("underlying io drop")).context(variant);
        let Err(err) = wrapped else {
            return;
        };
        assert!(is_session_drop(&err));
        assert_eq!(err.to_string(), expected_msg);
    }

    let refusal = anyhow!("world host refused session: unauthorized").context("join world");
    assert!(!is_session_drop(&refusal));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_stops_on_first_success_and_reports_attempts() {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();

    let result = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move {
            if attempt < 3 {
                Err(anyhow!("transient relay outage #{attempt}"))
            } else {
                Ok("reconnected")
            }
        },
    )
    .await;

    assert_eq!(result, Ok("reconnected"));
    assert_eq!(attempts_seen, vec![1, 2, 3]);
    assert_eq!(started.elapsed(), Duration::from_millis(3_500));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_exhaustion_and_empty_budget_errors() {
    let custom_budget = [Duration::from_millis(250), Duration::from_millis(500)];
    let started = Instant::now();
    let mut callbacks = Vec::new();

    let exhausted = resume_with_backoff::<(), _, _>(
        &custom_budget,
        |attempt| callbacks.push(attempt),
        |attempt| async move { Err(anyhow!("relay timeout on try {attempt}")) },
    )
    .await;

    assert_eq!(callbacks, vec![1, 2]);
    assert_eq!(started.elapsed(), Duration::from_millis(750));
    assert_eq!(
        exhausted,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: "relay timeout on try 2".to_owned(),
        })
    );
    if let Err(err) = exhausted {
        assert_eq!(
            err.to_string(),
            "relay dropped and 2 reconnect attempts failed: relay timeout on try 2"
        );
    }

    let mut empty_called = false;
    let empty_err = resume_with_backoff::<(), _, _>(
        &[],
        |_| {
            empty_called = true;
        },
        |_| async { Ok(()) },
    )
    .await;

    assert!(!empty_called);
    assert_eq!(
        empty_err,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );
}
