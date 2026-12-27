#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_events::event_sync::{CLOSE_WAIT, SESSION_DEADLINE, SYNC_INTERVAL, gate, open_gate};
use id_events::pull_policy::PullPolicy;
use iroh_base::SecretKey;
use std::time::Duration;

#[test]
fn event_sync_timing_constants_are_ordered() {
    assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));
    assert_eq!(SYNC_INTERVAL, Duration::from_secs(30));
    assert_eq!(CLOSE_WAIT, Duration::from_secs(5));
    assert!(CLOSE_WAIT < SYNC_INTERVAL);
    assert!(SYNC_INTERVAL < SESSION_DEADLINE);
}

#[test]
fn open_gate_admits_any_peer_and_members_gate_denies_without_worlds() {
    let peer = SecretKey::from_bytes(&[7u8; 32]).public();

    let open = open_gate();
    assert!(open.admits(&peer));

    let open_explicit = gate(PullPolicy::Open);
    assert!(open_explicit.admits(&peer));

    let members = gate(PullPolicy::Members);
    assert!(!members.admits(&peer));
}
