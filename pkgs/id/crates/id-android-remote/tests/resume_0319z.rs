//! Integration tests for `id_android_remote::resume` covering `RESUME_BACKOFF`,
//! `SessionDropped` error classification, `ResumeExhausted` diagnostics, and
//! `resume_with_backoff` retry/recovery/exhaustion behavior.
//!
//! Refs #26044.

use std::time::Duration;

use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};

#[test]
fn backoff_constants_and_session_dropped_classification() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

    for kind in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ] {
        let wrapped = anyhow::anyhow!("transport EOF").context(kind);
        assert!(is_session_drop(&wrapped));
        assert!(!format!("{kind}").is_empty());
    }

    // Non-drop errors (e.g. host refusal or malformed frame) must not trigger resume.
    let refusal = anyhow::anyhow!("host refused capability");
    assert!(!is_session_drop(&refusal));
}

#[tokio::test]
async fn resume_with_backoff_recovers_on_later_attempt_and_reports_indices(
) -> Result<(), Box<dyn std::error::Error>> {
    let delays = [
        Duration::from_millis(0),
        Duration::from_millis(0),
        Duration::from_millis(0),
    ];
    let mut seen_attempts = Vec::new();
    let recovered = resume_with_backoff(
        &delays,
        |attempt| seen_attempts.push(attempt),
        |attempt| async move {
            if attempt < 2 {
                Err(anyhow::anyhow!("transient relay drop {attempt}"))
            } else {
                Ok(format!("session-attempt-{attempt}"))
            }
        },
    )
    .await?;

    assert_eq!(recovered, "session-attempt-2");
    assert_eq!(seen_attempts, vec![1, 2]);
    Ok(())
}

#[tokio::test]
async fn resume_with_backoff_exhausts_budget_and_handles_empty_backoff() {
    let empty_err = resume_with_backoff::<u32, _, _>(
        &[],
        |_| {},
        |_| async { Ok(1_u32) },
    )
    .await;
    assert_eq!(
        empty_err,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );

    let delays = [Duration::from_millis(0), Duration::from_millis(0)];
    let mut attempts = Vec::new();
    let exhausted = resume_with_backoff::<u32, _, _>(
        &delays,
        |n| attempts.push(n),
        |n| async move { Err(anyhow::anyhow!("relay unreachable #{n}")) },
    )
    .await;
    assert_eq!(attempts, vec![1, 2]);
    assert_eq!(
        exhausted,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: "relay unreachable #2".to_owned(),
        })
    );
    if let Err(err) = exhausted {
        let msg = format!("{err}");
        assert!(msg.contains("2 reconnect attempts failed"));
        assert!(msg.contains("relay unreachable #2"));
    }
}
