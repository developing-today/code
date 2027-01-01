//! Contract tests for `id_android_remote::share` (`ShareKind`, `share_frame`,
//! `shared_capability`) and `id_android_remote::resume` (`RESUME_BACKOFF`,
//! `SessionDropped`, `is_session_drop`, `resume_with_backoff`)
//! (Refs #1831, Refs #32141, Refs #26044).

use std::error::Error;
use std::time::Duration;

use anyhow::{Context as _, anyhow};
use id_android_remote::resume::{
    RESUME_BACKOFF, ResumeExhausted, SessionDropped, is_session_drop, resume_with_backoff,
};
use id_android_remote::share::{
    MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, SharedCapability, share_frame,
    shared_capability,
};
use serde_json::json;

#[test]
fn share_kind_codes_and_scopes_match_android_contract() {
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);
    assert_eq!(ShareKind::from_code(i32::MAX), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);
}

#[test]
fn share_frame_enforces_name_hours_control_chars_and_expiry_overflow() -> Result<(), Box<dyn Error>>
{
    let frame = share_frame(ShareKind::PlayAndChat, "  Grace  ", 1, 10_000)?;
    assert_eq!(
        frame,
        json!({
            "type": "attenuate",
            "name": "Grace",
            "scopes": ["join", "chat", "input"],
            "expires_at": 10_000_u64 + 3_600_000_u64,
        })
    );

    let max_name = "a".repeat(MAX_FRIEND_NAME_CHARS);
    let max_frame = share_frame(ShareKind::Watch, &max_name, MAX_SHARE_HOURS, 5_000)?;
    assert_eq!(max_frame["name"], max_name);
    assert_eq!(
        max_frame["expires_at"],
        5_000_u64 + MAX_SHARE_HOURS * 3_600_000_u64
    );

    let over_name = "a".repeat(MAX_FRIEND_NAME_CHARS + 1);
    assert!(share_frame(ShareKind::Watch, "", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, &over_name, 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\nBob", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada\x00", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
    Ok(())
}

#[test]
fn shared_capability_parses_invite_and_rejects_malformed_frames() -> Result<(), Box<dyn Error>> {
    let valid = json!({
        "type": "invite",
        "capability": "cap-secret-1542z",
        "display_name": "Grace",
    });
    let parsed = shared_capability(&valid)?;
    assert_eq!(
        parsed,
        SharedCapability {
            capability: "cap-secret-1542z".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );

    let bad_frames = [
        json!({"type": "view", "capability": "c", "display_name": "Ada"}),
        json!({"type": "invite", "capability": "", "display_name": "Ada"}),
        json!({"type": "invite", "display_name": "Ada"}),
        json!({"type": "invite", "capability": "c"}),
    ];
    for frame in &bad_frames {
        assert!(shared_capability(frame).is_err());
    }
    Ok(())
}

#[tokio::test]
async fn resume_with_backoff_tracks_attempts_distinguishes_drops_and_reports_exhaustion()
-> Result<(), Box<dyn Error>> {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

    for drop_kind in [
        SessionDropped::Receive,
        SessionDropped::Closed,
        SessionDropped::Send,
        SessionDropped::Patch,
    ] {
        let Err(err) = Err::<(), _>(anyhow!("transport closed")).context(drop_kind) else {
            return Err("expected Err".into());
        };
        assert!(is_session_drop(&err));
    }
    let refusal = anyhow!("host refused capability");
    assert!(!is_session_drop(&refusal));

    let mut seen_attempts = Vec::new();
    let recovered = resume_with_backoff(
        &[Duration::ZERO, Duration::ZERO],
        |attempt| seen_attempts.push(attempt),
        |attempt| async move {
            if attempt == 2 {
                Ok("reconnected")
            } else {
                Err(anyhow!("attempt {attempt} failed"))
            }
        },
    )
    .await?;
    assert_eq!(recovered, "reconnected");
    assert_eq!(seen_attempts, vec![1, 2]);

    let Err(empty_err) = resume_with_backoff(&[], |_| {}, |_| async { Ok::<(), _>(()) }).await
    else {
        return Err("expected ResumeExhausted for empty backoff".into());
    };
    assert_eq!(empty_err.attempts, 0);

    let Err(exhausted) = resume_with_backoff(
        &[Duration::ZERO, Duration::ZERO],
        |_| {},
        |attempt| async move { Err::<(), _>(anyhow!("err-{attempt}")) },
    )
    .await
    else {
        return Err("expected ResumeExhausted after 2 failing attempts".into());
    };
    assert_eq!(
        exhausted,
        ResumeExhausted {
            attempts: 2,
            last_error: "err-2".to_owned(),
        }
    );
    Ok(())
}
