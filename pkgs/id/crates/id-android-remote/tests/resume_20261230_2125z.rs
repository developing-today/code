//! Integration tests for `id_android_remote::resume` covering `SessionDropped`
//! classification, `RESUME_BACKOFF` budget ordering, `ResumeExhausted` error
//! formatting, and `resume_with_backoff` timing and callback invariants.
//!
//! Refs #26044.

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn session_dropped_variants_display_and_classification() {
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
        let err = match Err::<(), anyhow::Error>(anyhow!("underlying transport reset"))
            .context(variant)
        {
            Err(err) => err,
            Ok(()) => continue,
        };
        assert!(is_session_drop(&err));
        assert_eq!(err.to_string(), expected_msg);
    }

    // Refusals and plain string context errors must not be classified as drops.
    let refusal = anyhow!("world host refused the session: unauthorized");
    assert!(!is_session_drop(&refusal));
    let wrapped_refusal = refusal.context("joining remote world");
    assert!(!is_session_drop(&wrapped_refusal));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_recovers_on_first_and_final_attempt() {
    // Immediate recovery on attempt 1 waits only for the first backoff slot.
    let start_first = Instant::now();
    let mut attempts_first = Vec::new();
    let res_first = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| attempts_first.push(n),
        |n| async move { Ok::<usize, anyhow::Error>(n * 10) },
    )
    .await;
    assert_eq!(res_first, Ok(10));
    assert_eq!(attempts_first, vec![1]);
    assert_eq!(start_first.elapsed(), RESUME_BACKOFF[0]);

    // Recovery on the final (3rd) attempt waits for the full sum of delays.
    let start_last = Instant::now();
    let mut attempts_last = Vec::new();
    let res_last = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| attempts_last.push(n),
        |n| async move {
            if n < 3 {
                Err(anyhow!("transient relay timeout on attempt {n}"))
            } else {
                Ok("reconnected")
            }
        },
    )
    .await;
    assert_eq!(res_last, Ok("reconnected"));
    assert_eq!(attempts_last, vec![1, 2, 3]);
    assert_eq!(
        start_last.elapsed(),
        RESUME_BACKOFF.iter().copied().sum::<Duration>()
    );
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_exhaustion_preserves_cause_chain_and_error_trait() {
    let start = Instant::now();
    let mut seen_attempts = Vec::new();
    let result = resume_with_backoff::<(), _, _>(
        &RESUME_BACKOFF,
        |n| seen_attempts.push(n),
        |n| async move {
            Err(anyhow!("socket closed")).with_context(|| format!("join try {n}"))
        },
    )
    .await;

    assert_eq!(seen_attempts, vec![1, 2, 3]);
    assert_eq!(
        start.elapsed(),
        RESUME_BACKOFF.iter().copied().sum::<Duration>()
    );

    let expected = ResumeExhausted {
        attempts: 3,
        last_error: "join try 3: socket closed".to_owned(),
    };
    assert_eq!(result, Err(expected.clone()));

    if let Err(exhausted) = result {
        let dyn_err: &dyn std::error::Error = &exhausted;
        assert_eq!(
            dyn_err.to_string(),
            "relay dropped and 3 reconnect attempts failed: join try 3: socket closed"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_empty_and_zero_duration_budgets() {
    let mut callback_called = false;
    let empty_res = resume_with_backoff::<(), _, _>(
        &[],
        |_| {
            callback_called = true;
        },
        |_| async { Err(anyhow!("should not run")) },
    )
    .await;
    assert!(!callback_called);
    assert_eq!(
        empty_res,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );

    let zero_start = Instant::now();
    let mut zero_attempts = Vec::new();
    let zero_res = resume_with_backoff(
        &[Duration::ZERO, Duration::ZERO],
        |n| zero_attempts.push(n),
        |n| async move {
            if n == 2 {
                Ok("ok")
            } else {
                Err(anyhow!("retry"))
            }
        },
    )
    .await;
    assert_eq!(zero_res, Ok("ok"));
    assert_eq!(zero_attempts, vec![1, 2]);
    assert_eq!(zero_start.elapsed(), Duration::ZERO);
}
