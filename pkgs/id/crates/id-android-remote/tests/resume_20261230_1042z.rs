//! Integration tests for `id_android_remote::resume` bounded reconnect
//! backoff, transport-drop classification, and exhaustion reporting
//! (Refs #26044).

use std::time::Duration;

use anyhow::anyhow;
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};

#[test]
fn resume_backoff_and_session_drop_classification_match_contract() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

    for (variant, expected_msg) in [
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
    ] {
        assert_eq!(variant.to_string(), expected_msg);
        let wrapped = anyhow!("underlying io failure").context(variant);
        assert!(is_session_drop(&wrapped));
    }

    let refusal = anyhow!("host refused join: capability expired");
    assert!(!is_session_drop(&refusal));
}

#[tokio::test(start_paused = true)]
async fn empty_backoff_fails_immediately_with_zero_attempts() {
    let mut observed = Vec::new();
    let result: Result<(), ResumeExhausted> = resume_with_backoff(
        &[],
        |attempt| observed.push(attempt),
        |_| async { Ok(()) },
    )
    .await;

    assert!(observed.is_empty());
    assert_eq!(
        result,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: String::from("no reconnect attempt was allowed"),
        })
    );
}

#[tokio::test(start_paused = true)]
async fn resume_succeeds_on_later_attempt_and_stops_retrying()
-> Result<(), Box<dyn std::error::Error>> {
    let mut observed = Vec::new();
    let backoff = [
        Duration::from_millis(100),
        Duration::from_millis(200),
        Duration::from_millis(400),
    ];

    let value = resume_with_backoff(
        &backoff,
        |attempt| observed.push(attempt),
        |attempt| async move {
            if attempt < 2 {
                Err(anyhow!("transient relay reset on attempt {attempt}"))
            } else {
                Ok("reconnected-session")
            }
        },
    )
    .await?;

    assert_eq!(value, "reconnected-session");
    assert_eq!(observed, vec![1, 2]);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn resume_exhausted_reports_attempt_count_and_last_error() {
    let mut observed = Vec::new();
    let backoff = [Duration::from_millis(50), Duration::from_millis(75)];

    let result: Result<(), ResumeExhausted> = resume_with_backoff(
        &backoff,
        |attempt| observed.push(attempt),
        |attempt| async move { Err(anyhow!("dial timeout #{attempt}")) },
    )
    .await;

    assert_eq!(observed, vec![1, 2]);
    let Err(exhausted) = result else {
        assert!(result.is_err());
        return;
    };
    assert_eq!(exhausted.attempts, 2);
    assert_eq!(exhausted.last_error, "dial timeout #2");
    assert_eq!(
        exhausted.to_string(),
        "relay dropped and 2 reconnect attempts failed: dial timeout #2"
    );
}
