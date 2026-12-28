//! Integration tests for `id_android_remote::resume` (#26044): bounded
//! reconnect backoff schedule, `SessionDropped` resumability classification,
//! early-success short-circuiting, and `ResumeExhausted` failure formatting.

use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn backoff_schedule_and_session_drop_classification() -> Result<()> {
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
    for (variant, expected_text) in variants {
        assert_eq!(variant.to_string(), expected_text);
        let res: Result<()> = Err(anyhow!("transport reset")).context(variant);
        match res {
            Err(err) => assert!(is_session_drop(&err)),
            Ok(()) => anyhow::bail!("expected error"),
        }
    }

    // Non-transport errors (host refusals, schema mismatches) are never resumable.
    assert!(!is_session_drop(&anyhow!("world host refused the session")));
    assert!(!is_session_drop(&anyhow!("bad frame").context("contract check")));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn resume_short_circuits_on_success_and_reports_attempts_in_order() -> Result<()> {
    let start = Instant::now();
    let mut attempts = Vec::new();
    let joined = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts.push(attempt),
        |attempt| async move {
            if attempt == 3 {
                Ok("reconnected")
            } else {
                Err(anyhow!("attempt {attempt} timed out"))
            }
        },
    )
    .await?;

    assert_eq!(joined, "reconnected");
    assert_eq!(attempts, vec![1, 2, 3]);
    assert_eq!(start.elapsed(), Duration::from_millis(3_500));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn resume_exhaustion_and_empty_budget_return_typed_errors() -> Result<()> {
    let start = Instant::now();
    let mut seen = Vec::new();
    let res = resume_with_backoff::<(), _, _>(
        &[Duration::from_millis(100), Duration::from_millis(250)],
        |n| seen.push(n),
        |n| async move { Err(anyhow!("relay error #{n}")) },
    )
    .await;

    assert_eq!(seen, vec![1, 2]);
    assert_eq!(start.elapsed(), Duration::from_millis(350));
    assert_eq!(
        res,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: "relay error #2".to_owned(),
        })
    );
    if let Err(err) = res {
        assert_eq!(
            err.to_string(),
            "relay dropped and 2 reconnect attempts failed: relay error #2"
        );
    }

    let empty = resume_with_backoff::<(), _, _>(
        &[],
        |_| {},
        |_| async { Ok(()) },
    )
    .await;
    assert_eq!(
        empty,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );
    Ok(())
}
