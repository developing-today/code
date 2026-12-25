#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PortalGrantState,
    PortalGrants, PortalRateWindow, PortalRefusal, check_portal_message,
};

#[test]
fn portal_message_requires_mutual_grants_and_respects_size_limit() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();

    assert_eq!(
        check_portal_message(&sender, &receiver, "world-a", "world-b", 64),
        Err(PortalRefusal::SenderNotGranted {
            peer: "world-b".to_owned(),
        })
    );

    sender.grant("world-b");
    assert_eq!(
        check_portal_message(&sender, &receiver, "world-a", "world-b", 64),
        Err(PortalRefusal::PeerNotGranted {
            peer: "world-a".to_owned(),
        })
    );

    receiver.grant("world-a");
    assert_eq!(
        check_portal_message(
            &sender,
            &receiver,
            "world-a",
            "world-b",
            MAX_PORTAL_MESSAGE_BYTES
        ),
        Ok(())
    );
    assert_eq!(
        check_portal_message(
            &sender,
            &receiver,
            "world-a",
            "world-b",
            MAX_PORTAL_MESSAGE_BYTES + 1
        ),
        Err(PortalRefusal::MessageTooLarge {
            bytes: MAX_PORTAL_MESSAGE_BYTES + 1,
            max: MAX_PORTAL_MESSAGE_BYTES,
        })
    );
}

#[test]
fn portal_revocation_distinguishes_revoked_from_ungranted() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();
    sender.grant("world-b");
    receiver.grant("world-a");
    assert!(sender.revoke("world-b"));
    assert_eq!(sender.state("world-b"), Some(PortalGrantState::Revoked));
    assert!(!sender.allows("world-b"));

    assert_eq!(
        check_portal_message(&sender, &receiver, "world-a", "world-b", 16),
        Err(PortalRefusal::SenderRevoked {
            peer: "world-b".to_owned(),
        })
    );
}

#[test]
fn portal_rate_window_enforces_limit_and_resets_after_window() {
    let mut window = PortalRateWindow::new();
    for _ in 0..PORTAL_RATE_LIMIT {
        assert_eq!(window.admit(1_000), Ok(()));
    }
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
    assert_eq!(
        window.admit(1_000),
        Err(PortalRefusal::RateLimited {
            limit: PORTAL_RATE_LIMIT,
            window_ms: PORTAL_RATE_WINDOW_MS,
        })
    );
    assert_eq!(window.admit(1_000 + PORTAL_RATE_WINDOW_MS), Ok(()));
    assert_eq!(window.admitted(), 1);
}
