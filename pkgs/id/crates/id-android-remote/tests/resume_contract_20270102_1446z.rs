//! Contract tests for `id_android_remote::resume` (#26044, #31584).

use std::error::Error as _;
use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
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
    let total: Duration = RESUME_BACKOFF.iter().copied().sum();
    assert_eq!(total, Duration::from_millis(3_500));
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
        let res: anyhow::Result<()> = Err(anyhow!("underlying transport reset")).context(variant);
        assert!(res.is_err());
        if let Err(err) = res {
            assert!(is_session_drop(&err));
            assert_eq!(err.to_string(), expected_msg);
        }
    }
}

#[test]
fn non_drop_errors_and_string_contexts_are_not_resumable() {
    let refused = anyhow!("world host refused session: unauthorized");
    assert!(!is_session_drop(&refused));

    let wrapped = refused.context("receive world-session frame");
    assert!(!is_session_drop(&wrapped));
}

#[test]
fn resume_exhausted_implements_display_and_std_error() {
    let err = ResumeExhausted {
        attempts: 3,
        last_error: "relay timeout".to_owned(),
    };
    assert_eq!(
        err.to_string(),
        "relay dropped and 3 reconnect attempts failed: relay timeout"
    );
    assert!(err.source().is_none());
}

#[tokio::test(start_paused = true)]
async fn resume_succeeds_on_first_attempt_after_single_delay() {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();
    let result = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move { Ok::<usize, anyhow::Error>(attempt * 10) },
    )
    .await;

    assert_eq!(result, Ok(10));
    assert_eq!(attempts_seen, vec![1]);
    assert_eq!(started.elapsed(), RESUME_BACKOFF[0]);
}

#[tokio::test(start_paused = true)]
async fn resume_succeeds_on_final_attempt_with_full_delay() {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();
    let result = resume_with_backoff(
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
    .await;

    assert_eq!(result, Ok("reconnected"));
    assert_eq!(attempts_seen, vec![1, 2, 3]);
    let expected_elapsed: Duration = RESUME_BACKOFF.iter().copied().sum();
    assert_eq!(started.elapsed(), expected_elapsed);
}

#[tokio::test(start_paused = true)]
async fn resume_exhaustion_preserves_alternate_error_chain() {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();
    let custom_backoff = [Duration::from_millis(100), Duration::from_millis(250)];
    let result = resume_with_backoff::<(), _, _>(
        &custom_backoff,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move {
            Err(anyhow!("root cause {attempt}")).context("dial relay endpoint")
        },
    )
    .await;

    assert_eq!(attempts_seen, vec![1, 2]);
    assert_eq!(started.elapsed(), Duration::from_millis(350));
    assert_eq!(
        result,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: "dial relay endpoint: root cause 2".to_owned(),
        })
    );
}

#[tokio::test(start_paused = true)]
async fn empty_backoff_budget_fails_immediately_without_invoking_callbacks() {
    let started = Instant::now();
    let mut attempt_callbacks = 0_usize;
    let mut join_calls = 0_usize;
    let result = resume_with_backoff::<(), _, _>(
        &[],
        |_| attempt_callbacks += 1,
        |_| {
            join_calls += 1;
            async { Ok(()) }
        },
    )
    .await;

    assert_eq!(attempt_callbacks, 0);
    assert_eq!(join_calls, 0);
    assert_eq!(started.elapsed(), Duration::ZERO);
    assert_eq!(
        result,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );
}
