//! Integration tests for `id_sync::relay_gate` membership frontier
//! authorization/revocation, `GateRefusal` telemetry codes, and `RelayGate`
//! configuration and dedupe capacity accounting (Refs #3796).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::RelayRefusal;
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};

fn relay_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn allowlist_frontier_authorizes_revokes_and_prunes_empty_groups() {
    let mut frontier = AllowlistFrontier::new();
    assert!(frontier.is_empty());
    assert_eq!(frontier.group_count(), 0);
    assert_eq!(frontier.member_count("g1"), 0);
    assert!(!frontier.is_authorized("alice", "g1"));

    frontier.allow("g1", "alice");
    frontier.allow("g1", "bob");
    frontier.allow("g2", "carol");

    assert!(!frontier.is_empty());
    assert_eq!(frontier.group_count(), 2);
    assert_eq!(frontier.member_count("g1"), 2);
    assert!(frontier.is_authorized("alice", "g1"));
    assert!(frontier.is_authorized("bob", "g1"));
    assert!(!frontier.is_authorized("carol", "g1"));

    // Revoking an absent origin or group returns false.
    assert!(!frontier.revoke("g1", "dave"));
    assert!(!frontier.revoke("unknown", "alice"));

    // Revoking the last member of a group prunes the group entry.
    assert!(frontier.revoke("g2", "carol"));
    assert_eq!(frontier.group_count(), 1);
    assert_eq!(frontier.member_count("g2"), 0);
    assert!(!frontier.is_authorized("carol", "g2"));

    assert!(frontier.revoke("g1", "alice"));
    assert!(frontier.revoke("g1", "bob"));
    assert!(frontier.is_empty());
}

#[test]
fn gate_refusal_codes_and_relay_refusal_conversions_are_stable() {
    assert_eq!(
        GateRefusal::InvalidEnvelope(String::from("bad sig")).code(),
        "invalid_envelope"
    );
    assert_eq!(
        GateRefusal::InvalidChain(String::from("broken link")).code(),
        "invalid_chain"
    );
    assert_eq!(
        GateRefusal::NotAuthorized {
            origin: String::from("a"),
            group: String::from("g"),
        }
        .code(),
        "not_authorized"
    );
    assert_eq!(GateRefusal::Duplicate.code(), "duplicate");
    assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");
    assert_eq!(GateRefusal::CapReached.code(), "cap_reached");

    assert_eq!(
        GateRefusal::from(RelayRefusal::AlreadyInChain),
        GateRefusal::AlreadyInChain
    );
    assert_eq!(
        GateRefusal::from(RelayRefusal::CapReached),
        GateRefusal::CapReached
    );

    let refused = GateDecision::Refuse(GateRefusal::Duplicate);
    assert!(!refused.is_forward());
    assert_eq!(refused.refusal(), Some(&GateRefusal::Duplicate));
}

#[test]
fn relay_gate_exposes_hop_cap_dedupe_bounds_and_live_frontier_updates() {
    let key = relay_key(42);
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("ops", "origin-1");

    let mut gate = RelayGate::with_max_hops(&key, frontier, 4).with_dedupe_limit(16);
    assert_eq!(gate.relay_id().len(), 64);
    assert_eq!(gate.max_hops(), 4);
    assert_eq!(gate.dedupe_capacity(), 16);
    assert_eq!(gate.dedupe_len(), 0);
    assert_eq!(gate.forwarded(), 0);
    assert_eq!(gate.evicted_count(), 0);
    assert_eq!(gate.dedupe_remaining_capacity(), 16);
    assert_eq!(gate.dedupe_remaining(), 16);
    assert!(!gate.is_dedupe_full());

    // Live frontier updates preserve gate configuration.
    assert!(gate.frontier().is_authorized("origin-1", "ops"));
    gate.frontier_mut().allow("ops", "origin-2");
    assert!(gate.frontier().is_authorized("origin-2", "ops"));
    assert_eq!(gate.dedupe_capacity(), 16);

    // Debug output redacts the relay secret.
    let dbg_str = format!("{gate:?}");
    assert!(dbg_str.contains("<redacted>"));
}
