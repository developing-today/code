#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PORTAL_SEND_ACTION,
    PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal, audit_for_refusal,
    audit_for_send, check_portal_message,
};

#[test]
fn mutual_grants_admit_messages_and_revocation_blocks() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();

    assert_eq!(
        check_portal_message(&sender, &receiver, "w-a", "w-b", 64),
        Err(PortalRefusal::SenderNotGranted {
            peer: "w-b".to_owned(),
        })
    );

    sender.grant("w-b");
    receiver.grant("w-a");
    assert!(sender.allows("w-b"));
    assert_eq!(sender.state("w-b"), Some(PortalGrantState::Granted));
    assert!(check_portal_message(&sender, &receiver, "w-a", "w-b", 64).is_ok());

    assert!(receiver.revoke("w-a"));
    assert_eq!(
        check_portal_message(&sender, &receiver, "w-a", "w-b", 64),
        Err(PortalRefusal::PeerRevoked {
            peer: "w-a".to_owned(),
        })
    );
}

#[test]
fn oversize_message_is_refused_and_audited() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();
    sender.grant("w-b");
    receiver.grant("w-a");

    let too_big = MAX_PORTAL_MESSAGE_BYTES + 1;
    let err = check_portal_message(&sender, &receiver, "w-a", "w-b", too_big).unwrap_err();
    assert_eq!(
        err,
        PortalRefusal::MessageTooLarge {
            bytes: too_big,
            max: MAX_PORTAL_MESSAGE_BYTES,
        }
    );

    let send_audit = audit_for_send("w-a", "w-b", 128);
    assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
    let refusal_audit = audit_for_refusal(PORTAL_SEND_ACTION, &err, "w-a", "w-b", too_big);
    assert!(!refusal_audit.outcome.is_empty());
}

#[test]
fn rate_window_enforces_limit_and_recovers_after_window() {
    let mut window = PortalRateWindow::new();
    for _ in 0..PORTAL_RATE_LIMIT {
        window.admit(1_000).unwrap();
    }
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
    assert_eq!(
        window.admit(1_000),
        Err(PortalRefusal::RateLimited {
            limit: PORTAL_RATE_LIMIT,
            window_ms: PORTAL_RATE_WINDOW_MS,
        })
    );
    assert!(window.admit(1_000 + PORTAL_RATE_WINDOW_MS + 1).is_ok());
}
