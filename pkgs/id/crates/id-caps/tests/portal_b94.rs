#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};

#[test]
fn bilateral_grant_admits_and_revocation_refuses() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();

    assert!(matches!(
        check_portal_message(&sender, &receiver, "world-a", "world-b", 64),
        Err(PortalRefusal::SenderNotGranted { .. })
    ));

    sender.grant("world-b");
    assert!(matches!(
        check_portal_message(&sender, &receiver, "world-a", "world-b", 64),
        Err(PortalRefusal::PeerNotGranted { .. })
    ));

    receiver.grant("world-a");
    assert!(check_portal_message(&sender, &receiver, "world-a", "world-b", 64).is_ok());

    assert!(receiver.revoke("world-a"));
    assert_eq!(receiver.state("world-a"), Some(PortalGrantState::Revoked));
    assert!(matches!(
        check_portal_message(&sender, &receiver, "world-a", "world-b", 64),
        Err(PortalRefusal::PeerRevoked { .. })
    ));
}

#[test]
fn oversized_message_and_rate_window_exhaustion_are_refused() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();
    sender.grant("world-b");
    receiver.grant("world-a");

    let too_big = check_portal_message(
        &sender,
        &receiver,
        "world-a",
        "world-b",
        MAX_PORTAL_MESSAGE_BYTES + 1,
    );
    assert!(matches!(
        too_big,
        Err(PortalRefusal::MessageTooLarge { .. })
    ));

    let mut window = PortalRateWindow::new();
    for i in 0..PORTAL_RATE_LIMIT {
        assert!(window.admit(1_000 + u64::from(i)).is_ok());
    }
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
    assert!(matches!(
        window.admit(1_000 + u64::from(PORTAL_RATE_LIMIT)),
        Err(PortalRefusal::RateLimited { .. })
    ));
    assert!(window.admit(1_000 + PORTAL_RATE_WINDOW_MS + 100).is_ok());
}

#[test]
fn audit_shapes_carry_expected_actions_and_outcomes() {
    let send = audit_for_send("a", "b", 128);
    assert_eq!(send.action, PORTAL_SEND_ACTION);
    assert_eq!(send.outcome, "accepted");

    let deliver = audit_for_deliver("a", "b", 128);
    assert_eq!(deliver.action, PORTAL_DELIVER_ACTION);
    assert_eq!(deliver.outcome, "accepted");

    let refusal = PortalRefusal::SenderNotGranted {
        peer: "b".to_owned(),
    };
    let refused = audit_for_refusal(PORTAL_SEND_ACTION, &refusal, "a", "b", 128);
    assert_eq!(refused.outcome, "refused");
}
