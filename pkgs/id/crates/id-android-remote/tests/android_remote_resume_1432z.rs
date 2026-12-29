//! Integration tests for `id_android_remote::resume` bounded relay reconnects,
//! typed drop classification, and exhaustion semantics (`Refs #26044`, `#31584`).

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn all_session_dropped_variants_classify_as_resumable_while_refusals_do_not() {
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
        let res: anyhow::Result<()> = Err(anyhow!("underlying io")).context(variant);
        let Err(err) = res else {
            assert!(false, "expected error result");
            return;
        };
        assert!(is_session_drop(&err));
        assert_eq!(format!("{err}"), expected_msg);
    }

    let refusal = anyhow!("host refused capability token");
    assert!(!is_session_drop(&refusal));
    let wrapped_refusal = refusal.context("join world");
    assert!(!is_session_drop(&wrapped_refusal));
}

#[tokio::test(start_paused = true)]
async fn resume_succeeds_on_third_attempt_with_cumulative_backoff() {
    let start = Instant::now();
    let mut attempts_seen = Vec::new();

    let result = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| attempts_seen.push(n),
        |n| async move {
            if n < 3 {
                Err(anyhow!("transient relay reset on attempt {n}"))
            } else {
                Ok("rejoined-session")
            }
        },
    )
    .await;

    assert_eq!(result, Ok("rejoined-session"));
    assert_eq!(attempts_seen, vec![1, 2, 3]);
    let expected_elapsed: Duration = RESUME_BACKOFF.iter().sum();
    assert_eq!(start.elapsed(), expected_elapsed);
}

#[tokio::test(start_paused = true)]
async fn resume_exhaustion_and_empty_budget_report_typed_errors() {
    let custom_backoff = [Duration::from_millis(250), Duration::from_millis(750)];
    let start = Instant::now();

    let failed = resume_with_backoff::<(), _, _>(
        &custom_backoff,
        |_| {},
        |attempt| async move { Err(anyhow!("relay timeout #{attempt}")) },
    )
    .await;

    assert_eq!(
        failed,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: "relay timeout #2".to_owned(),
        })
    );
    assert_eq!(start.elapsed(), Duration::from_millis(1_000));
    if let Err(err) = failed {
        assert_eq!(
            format!("{err}"),
            "relay dropped and 2 reconnect attempts failed: relay timeout #2"
        );
    }

    let empty = resume_with_backoff::<(), _, _>(
        &[],
        |_| {},
        |_| async { Err(anyhow!("should not execute")) },
    )
    .await;
    assert_eq!(
        empty,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );
}
