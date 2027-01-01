//! Contract & parity tests for `id-android-remote` bounded relay resume and
//! attenuated friend-sharing frames (Refs #26044, #32141, #1831).

use std::time::Duration;

use anyhow::{Context, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;
use tokio::time::Instant;

#[test]
fn session_dropped_variants_and_resumable_classification() -> Result<(), String> {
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
        let err_res: anyhow::Result<()> = Err(anyhow!("transport io error")).context(variant);
        let Err(err) = err_res else {
            return Err("expected Err with SessionDropped context".to_owned());
        };
        assert!(is_session_drop(&err));
    }

    let refusal = anyhow!("world host refused join: capability expired");
    assert!(!is_session_drop(&refusal));
    let wrapped_refusal = refusal.context("join_world");
    assert!(!is_session_drop(&wrapped_refusal));
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_succeeds_on_third_attempt_and_exhausts_cleanly() -> Result<(), String>
{
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

    let start = Instant::now();
    let mut attempts_seen = Vec::new();
    let joined = resume_with_backoff(
        &RESUME_BACKOFF,
        |n| attempts_seen.push(n),
        |n| async move {
            if n < 3 {
                Err(anyhow!("transient drop on attempt {n}"))
            } else {
                Ok("rejoined-session")
            }
        },
    )
    .await;
    assert_eq!(joined, Ok("rejoined-session"));
    assert_eq!(attempts_seen, vec![1, 2, 3]);
    assert_eq!(start.elapsed(), Duration::from_millis(3_500));

    let custom_budget = [Duration::from_millis(100), Duration::from_millis(250)];
    let exhaust_start = Instant::now();
    let exhausted = resume_with_backoff::<(), _, _>(
        &custom_budget,
        |_| {},
        |n| async move { Err(anyhow!("relay timeout #{n}")) },
    )
    .await;
    let Err(err) = exhausted else {
        return Err("expected ResumeExhausted when every attempt fails".to_owned());
    };
    assert_eq!(
        err,
        ResumeExhausted {
            attempts: 2,
            last_error: "relay timeout #2".to_owned(),
        }
    );
    assert_eq!(exhaust_start.elapsed(), Duration::from_millis(350));
    assert_eq!(
        err.to_string(),
        "relay dropped and 2 reconnect attempts failed: relay timeout #2"
    );

    let empty =
        resume_with_backoff::<(), _, _>(&[], |_| {}, |_| async { Err(anyhow!("never called")) })
            .await;
    let Err(empty_err) = empty else {
        return Err("expected ResumeExhausted for empty backoff budget".to_owned());
    };
    assert_eq!(empty_err.attempts, 0);
    Ok(())
}

#[test]
fn share_frame_validates_kinds_friend_name_bounds_and_expiry_overflow() -> Result<(), String> {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);

    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let frame = share_frame(ShareKind::PlayAndChat, &format!("  {max_name}  "), 1, 5_000)
        .map_err(|e| format!("valid max-length share_frame failed: {e}"))?;
    assert_eq!(
        frame,
        json!({
            "type": "attenuate",
            "name": max_name,
            "scopes": ["join", "chat", "input"],
            "expires_at": 5_000u64 + 3_600_000u64,
        })
    );

    let max_hours_frame = share_frame(ShareKind::Watch, "Grace", MAX_SHARE_HOURS, 0)
        .map_err(|e| format!("max hours share_frame failed: {e}"))?;
    assert_eq!(
        max_hours_frame
            .get("expires_at")
            .and_then(serde_json::Value::as_u64),
        Some(MAX_SHARE_HOURS * 3_600_000)
    );

    // Invalid names, lifetimes, and expiry overflow must all be refused.
    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "line1\nline2", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "tab\there", 1, 0).is_err());
    assert!(
        share_frame(
            ShareKind::Watch,
            &"z".repeat(MAX_FRIEND_NAME_CHARS + 1),
            1,
            0
        )
        .is_err()
    );
    assert!(share_frame(ShareKind::Play, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 1, u64::MAX).is_err());
    Ok(())
}

#[test]
fn shared_capability_parses_invite_and_rejects_malformed_replies() -> Result<(), String> {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-token",
        "display_name": "Grace Hopper",
    });
    let parsed =
        shared_capability(&valid).map_err(|e| format!("valid invite failed to parse: {e}"))?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: "cap-secret-token".to_owned(),
            display_name: "Grace Hopper".to_owned(),
        }
    );

    assert!(
        shared_capability(&json!({"type": "hello", "capability": "c", "display_name": "x"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "x"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "display_name": "x"})).is_err());
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
    Ok(())
}
