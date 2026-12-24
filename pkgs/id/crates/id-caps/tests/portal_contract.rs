#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};

#[test]
fn mutual_portal_grants_and_revocation_refusals() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();

    let err = check_portal_message(&sender, &receiver, "world-a", "world-b", 64).unwrap_err();
    assert!(matches!(err, PortalRefusal::SenderNotGranted { .. }));
    assert!(!err.code().is_empty());

    sender.grant("world-b");
    assert_eq!(sender.state("world-b"), Some(PortalGrantState::Granted));
    assert!(sender.allows("world-b"));

    let err = check_portal_message(&sender, &receiver, "world-a", "world-b", 64).unwrap_err();
    assert!(matches!(err, PortalRefusal::PeerNotGranted { .. }));

    receiver.grant("world-a");
    assert!(
        check_portal_message(
            &sender,
            &receiver,
            "world-a",
            "world-b",
            MAX_PORTAL_MESSAGE_BYTES
        )
        .is_ok()
    );
    assert!(
        check_portal_message(
            &sender,
            &receiver,
            "world-a",
            "world-b",
            MAX_PORTAL_MESSAGE_BYTES + 1
        )
        .is_err()
    );

    assert!(receiver.revoke("world-a"));
    assert_eq!(receiver.state("world-a"), Some(PortalGrantState::Revoked));
    let revoked_err =
        check_portal_message(&sender, &receiver, "world-a", "world-b", 32).unwrap_err();
    assert!(matches!(revoked_err, PortalRefusal::PeerRevoked { .. }));

    let send_audit = audit_for_send("world-a", "world-b", 32);
    assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
    assert_eq!(send_audit.outcome, "accepted");

    let deliver_audit = audit_for_deliver("world-a", "world-b", 32);
    assert_eq!(deliver_audit.action, PORTAL_DELIVER_ACTION);

    let refusal_audit =
        audit_for_refusal(PORTAL_SEND_ACTION, &revoked_err, "world-a", "world-b", 32);
    assert_eq!(refusal_audit.outcome, "refused");
}

#[test]
fn portal_rate_window_enforces_limit_and_resets_after_window() {
    let mut window = PortalRateWindow::new();
    for i in 0..PORTAL_RATE_LIMIT {
        assert!(window.admit(1_000).is_ok(), "call {i} should be admitted");
    }
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
    assert!(window.admit(1_000).is_err());
    assert!(window.admit(1_000 + PORTAL_RATE_WINDOW_MS).is_ok());
}
