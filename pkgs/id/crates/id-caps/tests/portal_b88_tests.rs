#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};

#[test]
fn bilateral_grants_allow_bounded_message_and_refuse_missing_or_revoked() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();

    assert_eq!(
        check_portal_message(&sender, &receiver, "w-a", "w-b", 64),
        Err(PortalRefusal::SenderNotGranted {
            peer: "w-b".to_owned()
        })
    );

    sender.grant("w-b");
    assert_eq!(
        check_portal_message(&sender, &receiver, "w-a", "w-b", 64),
        Err(PortalRefusal::PeerNotGranted {
            peer: "w-a".to_owned()
        })
    );

    receiver.grant("w-a");
    assert_eq!(
        check_portal_message(&sender, &receiver, "w-a", "w-b", 64),
        Ok(())
    );
    assert!(sender.allows("w-b"));
    assert_eq!(sender.state("w-b"), Some(PortalGrantState::Granted));

    assert!(sender.revoke("w-b"));
    assert_eq!(
        check_portal_message(&sender, &receiver, "w-a", "w-b", 64),
        Err(PortalRefusal::SenderRevoked {
            peer: "w-b".to_owned()
        })
    );
}

#[test]
fn check_portal_message_enforces_max_payload_bytes() {
    let mut sender = PortalGrants::new();
    let mut receiver = PortalGrants::new();
    sender.grant("w-b");
    receiver.grant("w-a");

    assert!(
        check_portal_message(&sender, &receiver, "w-a", "w-b", MAX_PORTAL_MESSAGE_BYTES).is_ok()
    );
    assert_eq!(
        check_portal_message(
            &sender,
            &receiver,
            "w-a",
            "w-b",
            MAX_PORTAL_MESSAGE_BYTES + 1
        ),
        Err(PortalRefusal::MessageTooLarge {
            bytes: MAX_PORTAL_MESSAGE_BYTES + 1,
            max: MAX_PORTAL_MESSAGE_BYTES,
        })
    );
}

#[test]
fn portal_rate_window_enforces_limit_and_resets_after_window() {
    let mut window = PortalRateWindow::new();
    for _ in 0..PORTAL_RATE_LIMIT {
        assert!(window.admit(10_000).is_ok());
    }
    assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
    assert!(matches!(
        window.admit(10_000),
        Err(PortalRefusal::RateLimited { .. })
    ));

    // After window expiry, admission resets cleanly.
    assert!(window.admit(10_000 + PORTAL_RATE_WINDOW_MS).is_ok());
    assert_eq!(window.admitted(), 1);
}

#[test]
fn portal_audit_shapes_carry_stable_action_names() {
    let send = audit_for_send("w-a", "w-b", 128);
    let deliver = audit_for_deliver("w-a", "w-b", 128);
    let refusal = audit_for_refusal(
        PORTAL_SEND_ACTION,
        &PortalRefusal::SenderNotGranted {
            peer: "w-b".to_owned(),
        },
        "w-a",
        "w-b",
        128,
    );
    assert_eq!(send.action, PORTAL_SEND_ACTION);
    assert_eq!(deliver.action, PORTAL_DELIVER_ACTION);
    assert_eq!(refusal.action, PORTAL_SEND_ACTION);
}
