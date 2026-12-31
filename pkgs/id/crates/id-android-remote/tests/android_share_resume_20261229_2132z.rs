//! Contract tests for Android remote world sharing and bounded relay resume
//! (`id_android_remote::share` and `id_android_remote::resume`).
//!
//! Refs #32141, Refs #26044.

use std::time::Duration;

use anyhow::{Context, Result, anyhow};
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
fn share_kind_codes_and_scopes_match_android_bridge_contract() {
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
fn share_frame_validates_name_bounds_hours_and_expiry_overflow() -> Result<()> {
    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let frame = share_frame(ShareKind::PlayAndChat, &format!("  {max_name}  "), 1, 5_000)?;
    assert_eq!(
        frame,
        json!({
            "type": "attenuate",
            "name": max_name,
            "scopes": ["join", "chat", "input"],
            "expires_at": 5_000 + 3_600_000,
        })
    );

    let max_hours_frame = share_frame(ShareKind::Watch, "Grace", MAX_SHARE_HOURS, 10_000)?;
    assert_eq!(
        max_hours_frame["expires_at"],
        json!(10_000 + MAX_SHARE_HOURS * 3_600_000)
    );

    // Reject blank, control-char, overlong, out-of-range hours, and u64 overflow.
    assert!(share_frame(ShareKind::Watch, "   ", 2, 1_000).is_err());
    assert!(share_frame(ShareKind::Watch, "line1\tline2", 2, 1_000).is_err());
    assert!(
        share_frame(
            ShareKind::Watch,
            &"z".repeat(MAX_FRIEND_NAME_CHARS + 1),
            2,
            1_000
        )
        .is_err()
    );
    assert!(share_frame(ShareKind::Play, "Ada", 0, 1_000).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", MAX_SHARE_HOURS + 1, 1_000).is_err());
    assert!(share_frame(ShareKind::Play, "Ada", 1, u64::MAX).is_err());
    Ok(())
}

#[test]
fn shared_capability_parses_invite_and_rejects_malformed_replies() -> Result<()> {
    let reply = json!({
        "type": "invite",
        "capability": "cap-token-2132z",
        "display_name": "Ada Lovelace",
    });
    let parsed = shared_capability(&reply)?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: String::from("cap-token-2132z"),
            display_name: String::from("Ada Lovelace"),
        }
    );

    assert!(
        shared_capability(&json!({"type": "error", "capability": "x", "display_name": "Ada"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "Ada"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "capability": "x"})).is_err());
    Ok(())
}

#[test]
fn session_dropped_variants_display_and_discriminate_from_refusals() {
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
        let err = Err::<(), anyhow::Error>(anyhow!("transport io"))
            .context(variant)
            .err();
        assert!(err.is_some());
        if let Some(err) = err {
            assert!(is_session_drop(&err));
            assert_eq!(format!("{err}"), expected_msg);
        }
    }

    let refusal = anyhow!("host refused session: expired capability");
    assert!(!is_session_drop(&refusal));
    assert_eq!(RESUME_BACKOFF.len(), 3);
    assert!(RESUME_BACKOFF.windows(2).all(|pair| pair[0] < pair[1]));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_recovers_exhausts_and_handles_empty_budget() {
    let start = Instant::now();
    let mut attempts_seen = Vec::new();
    let ok = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| attempts_seen.push(attempt),
        |attempt| async move {
            if attempt < 3 {
                Err(anyhow!("transient relay drop {attempt}"))
            } else {
                Ok("reconnected")
            }
        },
    )
    .await;
    assert_eq!(ok, Ok("reconnected"));
    assert_eq!(attempts_seen, vec![1, 2, 3]);
    assert_eq!(start.elapsed(), RESUME_BACKOFF.iter().sum::<Duration>());

    let exhausted = resume_with_backoff::<(), _, _>(
        &[Duration::from_millis(25), Duration::from_millis(50)],
        |_| {},
        |attempt| async move { Err(anyhow!("still down #{attempt}")) },
    )
    .await;
    assert_eq!(
        exhausted,
        Err(ResumeExhausted {
            attempts: 2,
            last_error: String::from("still down #2"),
        })
    );

    let empty = resume_with_backoff::<(), _, _>(&[], |_| {}, |_| async { Ok(()) }).await;
    assert_eq!(
        empty,
        Err(ResumeExhausted {
            attempts: 0,
            last_error: String::from("no reconnect attempt was allowed"),
        })
    );
}
