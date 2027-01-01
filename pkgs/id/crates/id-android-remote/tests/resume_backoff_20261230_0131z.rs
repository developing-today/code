//! Integration tests for `id_android_remote::resume` bounded relay-drop
//! reconnection, `SessionDropped` classification, and exhaustion reporting
//! (Refs #26044, #31584).

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn resume_backoff_constants_are_strictly_increasing_and_bounded() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );
    let total: Duration = RESUME_BACKOFF.iter().sum();
    assert_eq!(total, Duration::from_millis(3_500));
}

#[test]
fn session_dropped_variants_classify_through_nested_context_and_reject_refusals() {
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
        let err = Err::<(), _>(anyhow!("underlying transport reset"))
            .context(variant)
            .context("android session loop");
        assert!(err.is_err());
        if let Err(e) = err {
            assert!(is_session_drop(&e));
        }
    }

    let refusal = anyhow!("host refused join: capability expired");
    assert!(!is_session_drop(&refusal));
    let nested_refusal = Err::<(), _>(refusal).context("session handshake");
    if let Err(e) = nested_refusal {
        assert!(!is_session_drop(&e));
    }
}

#[tokio::test(start_paused = true)]
async fn resume_succeeds_on_first_attempt_without_extra_delays() {
    let started = Instant::now();
    let mut attempts = Vec::new();
    let res = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| attempts.push(n),
        |n| async move { Ok(format!("joined-{n}")) },
    )
    .await;

    assert_eq!(res, Ok(String::from("joined-1")));
    assert_eq!(attempts, vec![1]);
    assert_eq!(started.elapsed(), RESUME_BACKOFF[0]);
}

#[tokio::test(start_paused = true)]
async fn resume_succeeds_on_final_attempt_after_full_backoff_schedule() {
    let started = Instant::now();
    let mut attempts = Vec::new();
    let res = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| attempts.push(n),
        |n| async move {
            if n < 3 {
                Err(anyhow!("transient relay timeout on try {n}"))
            } else {
                Ok(n)
            }
        },
    )
    .await;

    assert_eq!(res, Ok(3));
    assert_eq!(attempts, vec![1, 2, 3]);
    assert_eq!(started.elapsed(), RESUME_BACKOFF.iter().sum::<Duration>());
}

#[tokio::test(start_paused = true)]
async fn resume_exhaustion_preserves_full_anyhow_chain_and_empty_budget_short_circuits() {
    let empty = resume_with_backoff::<(), _, _>(
        &[],
        |_| {},
        |_| async { Err(anyhow!("should never run")) },
    )
    .await;
    assert_eq!(
        empty,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: String::from("no reconnect attempt was allowed"),
        })
    );

    let custom_backoff = [Duration::from_millis(100), Duration::from_millis(250)];
    let started = Instant::now();
    let mut seen = Vec::new();
    let failed = resume_with_backoff::<(), _, _>(
        &custom_backoff,
        |n| seen.push(n),
        |n| async move { Err(anyhow!("root cause {n}")).context(format!("dial attempt {n}")) },
    )
    .await;

    assert_eq!(seen, vec![1, 2]);
    assert_eq!(started.elapsed(), Duration::from_millis(350));
    assert!(failed.is_err());
    if let Err(err) = failed {
        assert_eq!(err.attempts, 2);
        assert!(err.last_error.contains("dial attempt 2"));
        assert!(err.last_error.contains("root cause 2"));
        let msg = err.to_string();
        assert!(msg.contains("2 reconnect attempts failed"));
        assert!(msg.contains("dial attempt 2"));
    }
}
