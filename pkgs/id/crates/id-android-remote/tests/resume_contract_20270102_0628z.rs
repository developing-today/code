//! Contract tests for `id_android_remote::resume` (Refs #26044).
//!
//! Exercises `RESUME_BACKOFF` schedule, `SessionDropped` variants and
//! `is_session_drop` downcast discrimination against non-drop errors,
//! `ResumeExhausted` display formatting, and `resume_with_backoff`
//! retry/success/exhaustion/empty-budget behavior without unwrap/expect/panic.

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};

#[test]
fn resume_backoff_schedule_is_strictly_increasing_three_step_budget() {
    assert_eq!(RESUME_BACKOFF.len(), 3);
    assert_eq!(RESUME_BACKOFF[0], Duration::from_millis(500));
    assert_eq!(RESUME_BACKOFF[1], Duration::from_millis(1_000));
    assert_eq!(RESUME_BACKOFF[2], Duration::from_millis(2_000));
    assert!(RESUME_BACKOFF[0] < RESUME_BACKOFF[1]);
    assert!(RESUME_BACKOFF[1] < RESUME_BACKOFF[2]);
}

#[test]
fn is_session_drop_distinguishes_all_session_dropped_variants_from_refusals() {
    let variants = [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ];
    for variant in variants {
        let wrapped = Err::<(), anyhow::Error>(anyhow!("underlying io reset")).context(variant);
        if let Err(err) = wrapped {
            assert!(
                is_session_drop(&err),
                "expected session drop for {variant:?}"
            );
            assert!(!variant.to_string().is_empty());
        }
    }

    let refusal = anyhow!("host refused capability");
    assert!(!is_session_drop(&refusal));
}

#[test]
fn resume_exhausted_display_reports_attempt_count_and_last_error() {
    let err = ResumeExhausted {
        attempts: 3,
        last_error: "relay timeout".to_owned(),
    };
    let rendered = err.to_string();
    assert!(rendered.contains("3"));
    assert!(rendered.contains("relay timeout"));
}

#[tokio::test]
async fn resume_with_backoff_empty_budget_fails_immediately_without_calling_join() {
    let mut attempts_seen = Vec::new();
    let result: Result<&str, ResumeExhausted> = resume_with_backoff(
        &[],
        |n| attempts_seen.push(n),
        |_n| async { Ok("unreachable") },
    )
    .await;

    assert!(attempts_seen.is_empty());
    assert_eq!(
        result,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );
}

#[tokio::test]
async fn resume_with_backoff_succeeds_on_later_attempt_and_reports_one_based_indices()
-> Result<(), String> {
    let zero_delays = [Duration::ZERO, Duration::ZERO, Duration::ZERO];
    let mut notified = Vec::new();

    let value = resume_with_backoff(
        &zero_delays,
        |n| notified.push(n),
        |n| async move {
            if n < 2 {
                Err(anyhow!("transient drop on attempt {n}"))
            } else {
                Ok(format!("connected-on-{n}"))
            }
        },
    )
    .await
    .map_err(|err| format!("expected reconnect success: {err}"))?;

    assert_eq!(value, "connected-on-2");
    assert_eq!(notified, vec![1, 2]);
    Ok(())
}

#[tokio::test]
async fn resume_with_backoff_returns_resume_exhausted_with_final_error() {
    let zero_delays = [Duration::ZERO, Duration::ZERO];
    let mut notified = Vec::new();

    let result: Result<(), ResumeExhausted> = resume_with_backoff(
        &zero_delays,
        |n| notified.push(n),
        |n| async move { Err(anyhow!("join failure #{n}")) },
    )
    .await;

    assert_eq!(notified, vec![1, 2]);
    assert_eq!(
        result,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: "join failure #2".to_owned(),
        })
    );
}
