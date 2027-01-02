//! Cross-platform parity tests for `id_android_remote::resume`
//! (#26044, #31584, #1831, #25105).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Result, anyhow, ensure};
use id_android_remote::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};

#[test]
fn resume_backoff_defaults_match_bounded_schedule() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1000),
            Duration::from_millis(2000),
        ]
    );
}

#[test]
fn session_drop_classification_distinguishes_transport_drops() {
    for variant in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ] {
        let direct = anyhow::Error::new(variant);
        assert!(is_session_drop(&direct), "direct {variant} should be classified as drop");
        let wrapped = anyhow!("outer io error").context(variant);
        assert!(is_session_drop(&wrapped), "wrapped {variant} should be classified as drop");
        assert!(!variant.to_string().is_empty());
    }

    let non_drop = anyhow!("capability revoked by host");
    assert!(!is_session_drop(&non_drop));
}

#[tokio::test]
async fn resume_with_backoff_recovers_on_subsequent_attempt() -> Result<()> {
    let schedule = [Duration::ZERO, Duration::ZERO, Duration::ZERO];
    let calls = AtomicUsize::new(0);
    let mut seen_attempts = Vec::new();

    let outcome = resume_with_backoff(
        &schedule,
        |attempt| seen_attempts.push(attempt),
        || {
            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
            async move {
                if n < 2 {
                    Err(anyhow!("relay dropped on attempt {n}"))
                } else {
                    Ok("session-restored")
                }
            }
        },
    )
    .await?;

    assert_eq!(outcome, "session-restored");
    assert_eq!(seen_attempts, vec![1, 2]);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn resume_with_backoff_exhausts_and_preserves_last_error() -> Result<()> {
    let schedule = [Duration::ZERO, Duration::ZERO];
    let calls = AtomicUsize::new(0);
    let mut seen_attempts = Vec::new();

    let result: std::result::Result<(), ResumeExhausted> = resume_with_backoff(
        &schedule,
        |attempt| seen_attempts.push(attempt),
        || {
            let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
            async move { Err(anyhow!("relay timeout #{n}")) }
        },
    )
    .await;

    let exhausted = match result {
        Ok(()) => anyhow::bail!("expected exhaustion error"),
        Err(err) => err,
    };
    assert_eq!(exhausted.attempts, 2);
    assert!(
        exhausted.last_error.contains("relay timeout #2"),
        "unexpected last_error: {}",
        exhausted.last_error
    );
    assert_eq!(seen_attempts, vec![1, 2]);
    ensure!(!exhausted.to_string().is_empty(), "Display output must be non-empty");
    Ok(())
}

#[tokio::test]
async fn resume_with_backoff_single_attempt_exhaustion() -> Result<()> {
    let schedule = [Duration::ZERO];
    let result: std::result::Result<(), ResumeExhausted> =
        resume_with_backoff(&schedule, |_| {}, || async { Err(anyhow!("unreachable")) }).await;

    let exhausted = match result {
        Ok(()) => anyhow::bail!("expected single-attempt exhaustion"),
        Err(err) => err,
    };
    assert_eq!(exhausted.attempts, 1);
    assert!(exhausted.last_error.contains("unreachable"));
    Ok(())
}
