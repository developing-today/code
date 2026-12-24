#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill};

#[test]
fn dispatch_spill_invokes_sender_only_when_allowed() {
    let allow = SpillDecision::Allow;
    assert!(allow.is_allow());

    let mut sent = Vec::new();
    dispatch_spill(&allow, b"journal-bytes", |bytes| {
        sent.extend_from_slice(bytes);
    })
    .unwrap();
    assert_eq!(sent, b"journal-bytes");

    let deny = SpillDecision::Deny(vec![SpillDeny::ReplayPending {
        replayed_position: 4,
        required_position: 10,
    }]);
    assert!(!deny.is_allow());

    let mut called = false;
    let err = dispatch_spill(&deny, b"journal-bytes", |_| {
        called = true;
    })
    .unwrap_err();
    assert!(!called);
    assert_eq!(err.len(), 1);
}
