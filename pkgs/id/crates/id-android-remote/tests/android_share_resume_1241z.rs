//! Integration contract tests for `id-android-remote` capability sharing
//! (`ShareKind`, `share_frame`) and session resume backoff / drop detection
//! (`RESUME_BACKOFF`, `SessionDropped`, `is_session_drop`) (`Refs #1831`,
//! `Refs #26044`, `Refs #29663`).

use std::time::Duration;

use id_android_remote::resume::{RESUME_BACKOFF, SessionDropped, is_session_drop};
use id_android_remote::share::{MAX_FRIEND_NAME_CHARS, MAX_SHARE_HOURS, ShareKind, share_frame};

#[test]
fn share_kind_codes_scopes_and_frame_bounds_are_pinned() {
    assert_eq!(MAX_FRIEND_NAME_CHARS, 64);
    assert_eq!(MAX_SHARE_HOURS, 168);

    assert_eq!(ShareKind::from_code(0), Some(ShareKind::Watch));
    assert_eq!(ShareKind::from_code(1), Some(ShareKind::Play));
    assert_eq!(ShareKind::from_code(2), Some(ShareKind::PlayAndChat));
    assert_eq!(ShareKind::from_code(-1), None);
    assert_eq!(ShareKind::from_code(3), None);

    assert_eq!(ShareKind::Watch.scopes(), &["join"]);
    assert_eq!(ShareKind::Play.scopes(), &["join", "input"]);
    assert_eq!(ShareKind::PlayAndChat.scopes(), &["join", "chat", "input"]);

    assert!(share_frame(ShareKind::Watch, "Alice", 24, 1_700_000_000_000).is_ok());
    assert!(share_frame(ShareKind::Play, "", 24, 1_700_000_000_000).is_err());
    assert!(share_frame(ShareKind::Play, "Bob", 0, 1_700_000_000_000).is_err());
    assert!(
        share_frame(
            ShareKind::PlayAndChat,
            "Bob",
            MAX_SHARE_HOURS + 1,
            1_700_000_000_000
        )
        .is_err()
    );
}

#[test]
fn resume_backoff_schedule_and_session_drop_detection_hold() {
    assert_eq!(
        RESUME_BACKOFF,
        [
            Duration::from_millis(500),
            Duration::from_millis(1_000),
            Duration::from_millis(2_000),
        ]
    );

    let dropped = anyhow::anyhow!("io reset").context(SessionDropped::Receive);
    assert!(is_session_drop(&dropped));

    let patch_drop = anyhow::anyhow!("screen mismatch").context(SessionDropped::Patch);
    assert!(is_session_drop(&patch_drop));

    let unrelated = anyhow::anyhow!("permission denied");
    assert!(!is_session_drop(&unrelated));
}
