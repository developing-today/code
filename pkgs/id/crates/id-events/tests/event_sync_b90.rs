#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::event_sync::{CLOSE_WAIT, SESSION_DEADLINE, SYNC_INTERVAL, gate, open_gate};
use id_events::pull_policy::PullPolicy;
use iroh_base::SecretKey;

#[test]
fn event_sync_timing_constants_are_ordered_and_positive() {
    assert_eq!(SESSION_DEADLINE.as_secs(), 60);
    assert_eq!(SYNC_INTERVAL.as_secs(), 30);
    assert_eq!(CLOSE_WAIT.as_secs(), 5);
    assert!(CLOSE_WAIT < SYNC_INTERVAL);
    assert!(SYNC_INTERVAL < SESSION_DEADLINE);
}

#[test]
fn open_gate_admits_any_peer_for_local_events() {
    let g = open_gate();
    assert_eq!(g.world(), "local-events");
    let peer = SecretKey::from_bytes(&[1u8; 32]).public();
    assert!(g.admits(&peer));
    assert!(!g.peer_blocked(&peer));
}

#[test]
fn members_gate_fails_closed_for_all_peers() {
    let g = gate(PullPolicy::Members);
    assert_eq!(g.world(), "local-events");
    let peer_a = SecretKey::from_bytes(&[2u8; 32]).public();
    let peer_b = SecretKey::from_bytes(&[3u8; 32]).public();
    assert!(!g.admits(&peer_a));
    assert!(!g.admits(&peer_b));
}
