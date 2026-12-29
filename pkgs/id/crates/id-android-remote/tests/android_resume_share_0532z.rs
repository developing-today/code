//! Regression tests for bounded relay-drop resume and attenuated world sharing
//! in `id-android-remote` (#26044, #32141).

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn session_dropped_variants_display_and_classify_as_resumable() {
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
        let err = Err::<(), anyhow::Error>(anyhow!("transport io error"))
            .context(variant)
            .err();
        assert!(err.as_ref().is_some_and(is_session_drop));
    }

    let refusal = anyhow!("host refused join: expired capability");
    assert!(!is_session_drop(&refusal));
}

#[test]
fn resume_backoff_schedule_is_strictly_increasing() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_empty_schedule_fails_immediately() {
    let mut attempts = Vec::new();
    let res: std::result::Result<&str, ResumeExhausted> = resume_with_backoff(
        &[],
        |n| attempts.push(n),
        |_n| async { Ok("unreachable") },
    )
    .await;

    assert!(attempts.is_empty());
    assert_eq!(
        res,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: "no reconnect attempt was allowed".to_owned(),
        })
    );
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_recovers_on_second_attempt_in_order() -> Result<()> {
    let mut observed = Vec::new();
    let schedule = [
        Duration::from_millis(100),
        Duration::from_millis(250),
        Duration::from_millis(500),
    ];
    let joined = resume_with_backoff(
        &schedule,
        |attempt| observed.push(attempt),
        |attempt| async move {
            if attempt < 2 {
                Err(anyhow!("transient relay timeout"))
            } else {
                Ok("rejoined-session")
            }
        },
    )
    .await?;

    assert_eq!(joined, "rejoined-session");
    assert_eq!(observed, vec![1, 2]);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_exhausts_budget_and_reports_last_error() -> Result<()> {
    let mut observed = Vec::new();
    let schedule = [Duration::from_millis(50), Duration::from_millis(100)];
    let res: std::result::Result<(), ResumeExhausted> = resume_with_backoff(
        &schedule,
        |attempt| observed.push(attempt),
        |attempt| async move { Err(anyhow!("relay unreachable on try {attempt}")) },
    )
    .await;

    assert_eq!(observed, vec![1, 2]);
    let Err(err) = res else {
        bail!("expected ResumeExhausted");
    };
    assert_eq!(err.attempts, 2);
    assert!(err.last_error.contains("relay unreachable on try 2"));
    assert!(err.to_string().contains("2 reconnect attempts failed"));
    Ok(())
}

#[test]
fn share_kind_code_mapping_and_scopes_match_contract() {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_enforces_name_lifetime_and_overflow_bounds() -> Result<()> {
    let exact_max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::PlayAndChat, &exact_max_name, MAX_SHARE_HOURS, 42)?;
    assert_eq!(max_frame["type"], "attenuate");
    assert_eq!(max_frame["name"], exact_max_name);
    assert_eq!(max_frame["scopes"], json!(["join", "chat", "input"]));
    assert_eq!(
        max_frame["expires_at"],
        json!(42_u64 + MAX_SHARE_HOURS * 3_600_000)
    );

    let trimmed = share_frame(ShareKind::Watch, "  Grace  ", 1, 1_000)?;
    assert_eq!(trimmed["name"], "Grace");
    assert_eq!(trimmed["scopes"], json!(["join"]));

    // Reject empty, control characters, oversize name, out-of-range hours, and u64 overflow.
    assert!(share_frame(ShareKind::Watch, "   ", 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\nLovelace", 1, 1_000).is_err());
    let too_long = "b".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, &too_long, 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 0, 1_000).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 1, u64::MAX).is_err());
    Ok(())
}

#[test]
fn shared_capability_parses_invite_and_rejects_malformed_frames() -> Result<()> {
    let ok = shared_capability(&json!({
        "type": "invite",
        "capability": "cap-secret-token",
        "display_name": "Grace",
    }))?;
    assert_eq!(
        ok,
        SharedCapability {
            capability: "cap-secret-token".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );

    assert!(
        shared_capability(&json!({
            "type": "view",
            "capability": "cap-secret-token",
            "display_name": "Grace",
        }))
        .is_err()
    );
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "",
            "display_name": "Grace",
        }))
        .is_err()
    );
    assert!(
        shared_capability(&json!({
            "type": "invite",
            "capability": "cap-secret-token",
        }))
        .is_err()
    );
    Ok(())
}
