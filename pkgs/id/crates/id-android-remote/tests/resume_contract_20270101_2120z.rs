//! Integration contract tests for `id_android_remote::resume`.
//!
//! Pins the bounded relay-drop resume contract (Refs #26044, #31584):
//! `RESUME_BACKOFF` delays, `SessionDropped` display strings across all
//! four variants, `is_session_drop` classification, `ResumeExhausted`
//! formatting, and `resume_with_backoff` paused-clock behavior.

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn resume_backoff_schedule_is_pinned_and_strictly_increasing() {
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
fn session_dropped_display_and_classification_cover_all_variants() {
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

    for (variant, expected) in cases {
        assert_eq!(variant.to_string(), expected);
        let wrapped = anyhow!("transport fault").context(variant);
        assert!(is_session_drop(&wrapped));
    }

    let refusal = anyhow!("host refused: missing scope");
    assert!(!is_session_drop(&refusal));
    let nested_refusal = refusal.context("joining world");
    assert!(!is_session_drop(&nested_refusal));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_recovers_on_first_and_last_attempt() {
    let start = Instant::now();
    let mut seen = Vec::new();
    let res = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| seen.push(n),
        |n| async move {
            if n == 1 {
                Ok("first")
            } else {
                Err(anyhow!("unexpected attempt {n}"))
            }
        },
    )
    .await;
    assert_eq!(res, Ok("first"));
    assert_eq!(seen, vec![1]);
    assert_eq!(start.elapsed(), RESUME_BACKOFF[0]);

    let start_last = Instant::now();
    let mut seen_last = Vec::new();
    let res_last = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| seen_last.push(n),
        |n| async move {
            if n < 3 {
                Err(anyhow!("drop {n}"))
            } else {
                Ok("third")
            }
        },
    )
    .await;
    assert_eq!(res_last, Ok("third"));
    assert_eq!(seen_last, vec![1, 2, 3]);
    assert_eq!(
        start_last.elapsed(),
        RESUME_BACKOFF.iter().sum::<Duration>()
    );
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_reports_exhaustion_and_empty_budget() {
    let start = Instant::now();
    let exhausted = resume_with_backoff::<(), _, _>(
        &RESUME_BACKOFF,
        |_| {},
        |n| async move { Err(anyhow!("relay fail {n}")) },
    )
    .await;
    let expected = ResumeExhausted {
        attempts: 3,
        last_error: "relay fail 3".to_owned(),
    };
    assert_eq!(exhausted, Err(expected.clone()));
    assert_eq!(start.elapsed(), RESUME_BACKOFF.iter().sum::<Duration>());
    assert_eq!(
        expected.to_string(),
        "relay dropped and 3 reconnect attempts failed: relay fail 3"
    );

    let mut notified = false;
    let mut joined = false;
    let empty = resume_with_backoff::<(), _, _>(
        &[],
        |_| notified = true,
        |_| {
            joined = true;
            async { Err(anyhow!("never called")) }
        },
    )
    .await;
    assert!(!notified);
    assert!(!joined);
    assert_eq!(
        empty,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );
}
