#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PORTAL_SEND_ACTION,
    PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal, audit_for_refusal,
    audit_for_send, check_portal_message,
};

#[test]
fn mutual_grants_allow_and_revocation_distinguishes_from_ungranted() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();
    sender.grant("world-b");
    assert_eq!(
        check_portal_message(&sender, &receiver, "world-a", "world-b", 64).unwrap_err(),
        PortalRefusal::PeerNotGranted {
            peer: "world-a".to_owned(),
        }
    );

    receiver.grant("world-a");
    assert!(check_portal_message(&sender, &receiver, "world-a", "world-b", 64).is_ok());

    assert!(sender.revoke("world-b"));
    assert_eq!(sender.state("world-b"), Some(PortalGrantState::Revoked));
    assert_eq!(
        check_portal_message(&sender, &receiver, "world-a", "world-b", 64).unwrap_err(),
        PortalRefusal::SenderRevoked {
            peer: "world-b".to_owned(),
        }
    );
}

#[test]
fn message_exceeding_max_bytes_is_refused_with_audit_shape() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();
    sender.grant("world-b");
    receiver.grant("world-a");

    let err = check_portal_message(
        &sender,
        &receiver,
        "world-a",
        "world-b",
        MAX_PORTAL_MESSAGE_BYTES + 1,
    )
    .unwrap_err();
    let audit = audit_for_refusal(
        PORTAL_SEND_ACTION,
        &err,
        "world-a",
        "world-b",
        MAX_PORTAL_MESSAGE_BYTES + 1,
    );
    assert_eq!(audit.outcome, "refused");
    assert_eq!(
        audit_for_send("world-a", "world-b", 128).outcome,
        "accepted"
    );
}

#[test]
fn rate_window_admits_up_to_limit_and_resets_after_window() {
    let mut window = PortalRateWindow::new();
    for _ in 0..PORTAL_RATE_LIMIT {
        window.admit(1_000).unwrap();
    }
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
    assert!(window.admit(1_000).is_err());
    assert!(window.admit(1_000 + PORTAL_RATE_WINDOW_MS).is_ok());
}
