//! Contract tests for `id_android_remote::resume` (#26044, #31584).

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn backoff_schedule_is_strictly_increasing_three_step_budget() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );
    assert!(RESUME_BACKOFF.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn session_dropped_variants_display_and_classify_as_resumable() {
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

    for (variant, expected_msg) in cases {
        assert_eq!(variant.to_string(), expected_msg);
        let direct = anyhow::Error::msg("transport reset").context(variant);
        assert!(is_session_drop(&direct));
        assert_eq!(direct.to_string(), expected_msg);

        // Even with outer context attached, the underlying SessionDropped remains discoverable.
        let wrapped = direct.context("remote world loop exited");
        assert!(is_session_drop(&wrapped));
    }

    let refusal = anyhow!("world host refused the session: capability expired");
    assert!(!is_session_drop(&refusal));
    let wrapped_refusal = refusal.context("join world");
    assert!(!is_session_drop(&wrapped_refusal));
}

#[tokio::test(start_paused = true)]
async fn empty_backoff_fails_immediately_without_calling_join() {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();
    let mut join_calls = 0usize;

    let result: Result<(), ResumeExhausted> = resume_with_backoff(
        &[],
        |attempt| attempts_seen.push(attempt),
        |_| {
            join_calls += 1;
            async { Ok(()) }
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
            last_error: String::from("no reconnect attempt was allowed"),
        })
    );
}

#[tokio::test(start_paused = true)]
async fn resumes_on_second_attempt_after_cumulative_backoff() {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();

    let result = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move {
            if attempt < 2 {
                Err(anyhow!("relay unreachable on attempt {attempt}"))
            } else {
                Ok(format!("joined-on-{attempt}"))
            }
        },
    )
    .await;

    assert_eq!(result, Ok(String::from("joined-on-2")));
    assert_eq!(attempts_seen, vec![1, 2]);
    assert_eq!(started.elapsed(), Duration::from_millis(1_500));
}

#[tokio::test(start_paused = true)]
async fn exhaustion_reports_attempt_count_and_final_error_chain() {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();

    let result: Result<(), ResumeExhausted> = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move {
            Err(anyhow!("socket closed")
                .context(format!("dial relay attempt {attempt}")))
        },
    )
    .await;

    assert_eq!(attempts_seen, vec![1, 2, 3]);
    assert_eq!(started.elapsed(), Duration::from_millis(3_500));

    let Err(exhausted) = result else {
        assert!(result.is_err(), "expected ResumeExhausted after 3 failures");
        return;
    };
    assert_eq!(exhausted.attempts, 3);
    assert!(exhausted.last_error.contains("dial relay attempt 3"));
    assert!(exhausted.last_error.contains("socket closed"));
    let display = exhausted.to_string();
    assert!(display.starts_with("relay dropped and 3 reconnect attempts failed: "));
    assert!(display.contains("dial relay attempt 3"));
}
