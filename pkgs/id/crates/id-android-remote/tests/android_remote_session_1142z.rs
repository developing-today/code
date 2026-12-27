//! Bounded resume backoff and presented form contract tests for Android remote-drive.
#![allow(missing_docs)]

use std::time::Duration;

use anyhow::{Context as _, anyhow};
use id_android_remote::form::{FormStatus, presented_form};
use id_android_remote::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use serde_json::json;

#[test]
fn session_drop_classification_distinguishes_transport_drops_from_refusals() {
    assert_eq!(RESUME_BACKOFF.len(), 3);
    assert!(RESUME_BACKOFF[0] < RESUME_BACKOFF[1]);
    assert!(RESUME_BACKOFF[1] < RESUME_BACKOFF[2]);

    for drop_kind in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ] {
        // SessionDropped is Display-only (not std::error::Error): production
        // attaches it as anyhow context (see resume.rs's own tests), and
        // is_session_drop downcasts that context layer.
        let err: anyhow::Error = Err::<(), _>(anyhow!("connection lost"))
            .context(drop_kind)
            .unwrap_err();
        assert!(is_session_drop(&err));
        assert!(!drop_kind.to_string().is_empty());
    }

    let refusal = anyhow!("host refused capability grant");
    assert!(!is_session_drop(&refusal));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_succeeds_on_second_attempt_and_exhausts_on_empty_or_failing_budget()
-> Result<(), Box<dyn std::error::Error>> {
    let empty_err = resume_with_backoff(&[], |_| {}, |_| async { Ok::<usize, anyhow::Error>(1) })
        .await;
    assert_eq!(
        empty_err,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );

    let mut seen = Vec::new();
    let recovered = resume_with_backoff(
        &[Duration::from_millis(10), Duration::from_millis(20)],
        |n| seen.push(n),
        |n| async move {
            if n == 2 {
                Ok("joined")
            } else {
                Err(anyhow!("transient relay drop {n}"))
            }
        },
    )
    .await?;
    assert_eq!(recovered, "joined");
    assert_eq!(seen, vec![1, 2]);

    let exhausted = resume_with_backoff(
        &[Duration::from_millis(5), Duration::from_millis(10)],
        |_| {},
        |n| async move { Err::<(), anyhow::Error>(anyhow!("still offline #{n}")) },
    )
    .await;
    assert_eq!(
        exhausted,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: "still offline #2".to_owned(),
        })
    );
    Ok(())
}

#[test]
fn form_helpers_reject_non_form_surfaces_and_parse_form_status()
-> Result<(), Box<dyn std::error::Error>> {
    assert!(presented_form(&json!({ "kind": "text/1", "text": "hello" })).is_none());
    assert!(presented_form(&json!({})).is_none());

    let accepted = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "confirm-join",
        "ok": true,
    }))?;
    assert_eq!(accepted.form_id, "confirm-join");
    assert!(accepted.ok);
    assert!(accepted.reason.is_none());
    assert!(accepted.presentation_token.is_none());

    let rejected = FormStatus::from_frame(&json!({
        "type": "form_result_status",
        "form_id": "confirm-join",
        "ok": false,
        "reason": "stale token",
        "presentation_token": "tok-2",
    }))?;
    assert!(!rejected.ok);
    assert_eq!(rejected.reason.as_deref(), Some("stale token"));
    assert_eq!(rejected.presentation_token.as_deref(), Some("tok-2"));

    assert!(FormStatus::from_frame(&json!({ "ok": true })).is_err());
    Ok(())
}
