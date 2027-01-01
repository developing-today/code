//! Additive integration tests for `id_android_remote::resume` and
//! `id_android_remote::share` (Refs #26044, Refs #32141, Refs #31584).

use std::error::Error;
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
        assert_eq!(variant.to_string(), expected_msg);
        let wrapped = Err::<(), anyhow::Error>(anyhow!("io reset"))
            .context(variant)
            .err();
        assert!(wrapped.as_ref().is_some_and(is_session_drop));
    }

    let refusal = anyhow!("host refused join: expired capability");
    assert!(!is_session_drop(&refusal));
    assert!(!is_session_drop(&refusal.context("session loop")));
}

#[tokio::test(start_paused = true)]
async fn resume_with_backoff_tracks_delays_attempts_and_exhaustion() -> Result<(), Box<dyn Error>> {
    assert_eq!(RESUME_BACKOFF.len(), 3);
    assert!(RESUME_BACKOFF.windows(2).all(|w| w[0] < w[1]));

    let t0 = Instant::now();
    let mut seen = Vec::new();
    let ok_attempt = resume_with_backoff(
        &RESUME_BACKOFF,
        |attempt| seen.push(attempt),
        |attempt| async move {
            if attempt == 3 {
                Ok(attempt)
            } else {
                Err(anyhow!("transient drop {attempt}"))
            }
        },
    )
    .await?;
    assert_eq!(ok_attempt, 3);
    assert_eq!(seen, vec![1, 2, 3]);
    assert_eq!(t0.elapsed(), RESUME_BACKOFF.iter().sum::<Duration>());

    let empty = resume_with_backoff::<(), _, _>(&[], |_| {}, |_| async { Ok(()) })
        .await
        .err()
        .ok_or("empty backoff must return ResumeExhausted")?;
    assert_eq!(empty.attempts, 0);
    assert!(empty.to_string().contains("0 reconnect attempts failed"));

    let exhausted = resume_with_backoff::<(), _, _>(
        &[Duration::from_millis(10), Duration::from_millis(20)],
        |_| {},
        |attempt| async move { Err(anyhow!("fail-{attempt}")) },
    )
    .await
    .err()
    .ok_or("exhausted backoff must return ResumeExhausted")?;
    assert_eq!(
        exhausted,
        ResumeExhausted {
            attempts: 2,
            last_error: "fail-2".to_owned(),
        }
    );
    assert!(exhausted.to_string().contains("fail-2"));
    Ok(())
}

#[test]
fn share_kind_and_share_frame_enforce_contract_boundaries() -> Result<(), Box<dyn Error>> {
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), ["join"]);
    assert_eq!(ShareKind::Play.scopes(), ["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), ["join", "chat", "input"]);

    let exact_max_name = "n".repeat(MAX_FRIEND_NAME_CHARS);
    let frame = share_frame(
        ShareKind::PlayAndChat,
        &format!("  {exact_max_name}  "),
        MAX_SHARE_HOURS,
        10_000,
    )?;
    assert_eq!(
        frame,
        json!({
            "type": "attenuate",
            "name": exact_max_name,
            "scopes": ["join", "chat", "input"],
            "expires_at": 10_000 + MAX_SHARE_HOURS * 3_600_000,
        })
    );

    assert!(share_frame(ShareKind::Watch, "   ", 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "bad\tname", 1, 0).is_err());
    assert!(
        share_frame(
            ShareKind::Watch,
            &"n".repeat(MAX_FRIEND_NAME_CHARS + 1),
            1,
            0
        )
        .is_err()
    );
    assert!(share_frame(ShareKind::Watch, "Ada", 0, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", MAX_SHARE_HOURS + 1, 0).is_err());
    assert!(share_frame(ShareKind::Watch, "Ada", 1, u64::MAX).is_err());
    Ok(())
}

#[test]
fn shared_capability_validates_invite_frames_and_rejects_malformed_replies()
-> Result<(), Box<dyn Error>> {
    let valid = json!({
        "type": "invite",
        "capability": "cap-token-xyz",
        "display_name": "Grace",
    });
    assert_eq!(
        shared_capability(&valid)?,
        SharedCapability {
            capability: "cap-token-xyz".to_owned(),
            display_name: "Grace".to_owned(),
        }
    );

    assert!(
        shared_capability(&json!({"type": "screen", "capability": "c", "display_name": "g"}))
            .is_err()
    );
    assert!(
        shared_capability(&json!({"type": "invite", "capability": "", "display_name": "g"}))
            .is_err()
    );
    assert!(shared_capability(&json!({"type": "invite", "capability": "c"})).is_err());
    Ok(())
}
