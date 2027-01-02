//! Contract tests for `id_android_remote::resume` (bounded relay-drop resume
//! budget, typed `SessionDropped` classification, `ResumeExhausted` formatting,
//! and paused-clock backoff execution).
//!
//! Refs #26044.
//! Refs #31584.
//! Refs #1831.

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn resume_backoff_budget_and_session_drop_variants_are_stable() {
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
        assert_eq!(format!("{variant}"), expected_msg);
        let err = Err::<(), _>(anyhow!("underlying transport reset")).context(variant);
        assert!(matches!(err, Err(ref e) if is_session_drop(e)));
    }

    let refusal = anyhow!("world host refused join: invalid capability");
    assert!(!is_session_drop(&refusal));
}

#[tokio::test(start_paused = true)]
async fn resume_succeeds_on_third_attempt_after_full_backoff_schedule() {
    let started = Instant::now();
    let mut callbacks = Vec::new();

    let result = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| callbacks.push(attempt),
        |attempt| async move {
            if attempt == 3 {
                Ok("reconnected")
            } else {
                Err(anyhow!("transient relay drop {attempt}"))
            }
        },
    )
    .await;

    assert_eq!(result, Ok("reconnected"));
    assert_eq!(callbacks, vec![1, 2, 3]);
    assert_eq!(started.elapsed(), Duration::from_millis(3_500));
}

#[tokio::test(start_paused = true)]
async fn resume_exhausted_reports_attempts_and_last_error_chain() {
    let custom_schedule = [Duration::from_millis(100), Duration::from_millis(250)];
    let started = Instant::now();
    let mut seen = Vec::new();

    let outcome = resume_with_backoff::<(), _, _>(
        &custom_schedule,
        |attempt| seen.push(attempt),
        |attempt| async move {
            Err(anyhow!("socket closed")).context(format!("join attempt {attempt}"))
        },
    )
    .await;

    assert_eq!(seen, vec![1, 2]);
    assert_eq!(started.elapsed(), Duration::from_millis(350));

    let expected = ResumeExhausted {
        attempts: 2,
        last_error: "join attempt 2: socket closed".to_owned(),
    };
    assert_eq!(outcome, Err(expected.clone()));
    assert_eq!(
        format!("{expected}"),
        "relay dropped and 2 reconnect attempts failed: join attempt 2: socket closed"
    );

    let empty = resume_with_backoff::<(), _, _>(&[], |_| {}, |_| async { Ok(()) }).await;
    assert_eq!(
        empty,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );
}
