#![forbid(unsafe_code)]
//! Integration tests for `id_android_remote::resume` (#26044).
//!
//! Covers `RESUME_BACKOFF` schedule constants, `SessionDropped` classification
//! and `Display` strings, `is_session_drop` discrimination against host
//! refusals, and `resume_with_backoff` timing, empty-budget, recovery, and
//! exhaustion behavior under paused Tokio time.

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn resume_backoff_matches_expected_three_step_schedule() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );
}

#[test]
fn session_dropped_variants_are_resumable_while_refusals_are_not() {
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

    for (variant, expected_display) in cases {
        assert_eq!(variant.to_string(), expected_display);
        let err = Err::<(), _>(anyhow!("transport failure"))
            .context(variant)
            .err();
        let Some(err) = err else {
            assert!(false, "context error must be present");
            return;
        };
        assert!(is_session_drop(&err));
        assert_eq!(err.to_string(), expected_display);
    }

    let refusal = anyhow!("world host refused the session: capability expired");
    assert!(!is_session_drop(&refusal));
    let wrapped_refusal = refusal.context("joining world");
    assert!(!is_session_drop(&wrapped_refusal));
}

#[tokio::test(start_paused = true)]
async fn empty_backoff_schedule_fails_immediately_without_joining() {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();
    let mut join_calls = 0usize;

    let result = resume_with_backoff::<u32, _, _>(
        &[],
        |attempt| attempts_seen.push(attempt),
        |_attempt| {
            join_calls += 1;
            async { Ok(1) }
        },
    )
    .await;

    assert_eq!(started.elapsed(), Duration::ZERO);
    assert!(attempts_seen.is_empty());
    assert_eq!(join_calls, 0);
    assert_eq!(
        result,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_string(),
        })
    );
}

#[tokio::test(start_paused = true)]
async fn resume_succeeds_on_first_or_final_attempt_with_exact_elapsed_delay() {
    let started_first = Instant::now();
    let mut first_seen = Vec::new();
    let first_ok = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| first_seen.push(attempt),
        |attempt| async move { Ok(attempt * 10) },
    )
    .await;
    assert_eq!(first_ok, Ok(10));
    assert_eq!(first_seen, vec![1]);
    assert_eq!(started_first.elapsed(), RESUME_BACKOFF[0]);

    let started_third = Instant::now();
    let mut third_seen = Vec::new();
    let third_ok = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| third_seen.push(attempt),
        |attempt| async move {
            if attempt < 3 {
                Err(anyhow!("attempt {attempt} timed out"))
            } else {
                Ok("reconnected")
            }
        },
    )
    .await;
    assert_eq!(third_ok, Ok("reconnected"));
    assert_eq!(third_seen, vec![1, 2, 3]);
    assert_eq!(
        started_third.elapsed(),
        RESUME_BACKOFF[0] + RESUME_BACKOFF[1] + RESUME_BACKOFF[2]
    );
}

#[tokio::test(start_paused = true)]
async fn exhausting_backoff_returns_typed_error_with_final_attempt_reason() {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();

    let result = resume_with_backoff::<(), _, _>(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move { Err(anyhow!("relay failure #{attempt}")) },
    )
    .await;

    assert_eq!(attempts_seen, vec![1, 2, 3]);
    assert_eq!(
        started.elapsed(),
        RESUME_BACKOFF[0] + RESUME_BACKOFF[1] + RESUME_BACKOFF[2]
    );
    let Err(exhausted) = result else {
        assert!(false, "expected ResumeExhausted");
        return;
    };
    assert_eq!(exhausted.attempts, 3);
    assert_eq!(exhausted.last_error, "relay failure #3");
    assert_eq!(
        exhausted.to_string(),
        "relay dropped and 3 reconnect attempts failed: relay failure #3"
    );
}
