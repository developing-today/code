//! Integration tests for `id_android_remote::resume` (Refs #26044, Refs #31584).

use std::error::Error;
use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use tokio::time::Instant;

#[test]
fn session_dropped_variants_display_and_classification() -> Result<(), Box<dyn Error>> {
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
        let err = match Err::<(), _>(anyhow!("underlying io failure")).context(variant) {
            Err(e) => e,
            Ok(()) => return Err(String::from("expected error").into()),
        };
        assert!(is_session_drop(&err));
        assert_eq!(err.to_string(), expected_msg);
    }

    let host_refusal = anyhow!("world host refused the session: capability expired");
    assert!(!is_session_drop(&host_refusal));
    let wrapped_refusal = host_refusal.context("receive world-session frame");
    assert!(!is_session_drop(&wrapped_refusal));

    Ok(())
}

#[test]
fn resume_backoff_schedule_is_strictly_increasing_and_bounded() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );
    assert!(RESUME_BACKOFF.windows(2).all(|pair| pair[0] < pair[1]));
    let total: Duration = RESUME_BACKOFF.iter().sum();
    assert_eq!(total, Duration::from_millis(3_500));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_succeeds_on_third_attempt_with_expected_elapsed()
-> Result<(), Box<dyn Error>> {
    let started = Instant::now();
    let mut attempts_seen = Vec::new();

    let result = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move {
            if attempt < 3 {
                Err(anyhow!("transient relay drop on attempt {attempt}"))
            } else {
                Ok(String::from("rejoined-session"))
            }
        },
    )
    .await?;

    assert_eq!(result, "rejoined-session");
    assert_eq!(attempts_seen, vec![1, 2, 3]);
    assert_eq!(started.elapsed(), Duration::from_millis(3_500));

    Ok(())
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_exhaustion_and_empty_budget() -> Result<(), Box<dyn Error>> {
    let custom_backoff = [Duration::from_millis(250), Duration::from_millis(750)];
    let started = Instant::now();
    let mut callbacks = Vec::new();

    let exhausted =
        match resume_with_backoff::<(), _, _>(
            &custom_backoff,
            |attempt| callbacks.push(attempt),
            |attempt| async move {
                Err(anyhow!("socket reset").context(format!("dial attempt {attempt}")))
            },
        )
        .await
        {
            Err(e) => e,
            Ok(()) => return Err(String::from("expected ResumeExhausted").into()),
        };

    assert_eq!(callbacks, vec![1, 2]);
    assert_eq!(started.elapsed(), Duration::from_millis(1_000));
    assert_eq!(
        exhausted,
        ResumeExhausted {
            attempts: 2,
            last_error: String::from("dial attempt 2: socket reset"),
        }
    );
    assert_eq!(
        exhausted.to_string(),
        "relay dropped and 2 reconnect attempts failed: dial attempt 2: socket reset"
    );

    let mut empty_calls = 0usize;
    let empty_err = match resume_with_backoff::<(), _, _>(
        &[],
        |_| empty_calls += 1,
        |_| async { Ok(()) },
    )
    .await
    {
        Err(e) => e,
        Ok(()) => return Err(String::from("expected empty budget failure").into()),
    };
    assert_eq!(empty_calls, 0);
    assert_eq!(empty_err.attempts, 0);
    assert_eq!(empty_err.last_error, "no reconnect attempt was allowed");

    Ok(())
}
