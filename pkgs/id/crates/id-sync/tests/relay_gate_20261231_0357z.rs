//! Additive contract tests for `id_sync::relay_gate` (Refs #2036).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::RelayRefusal;
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};

#[test]
fn allowlist_frontier_tracks_groups_members_and_prunes_on_revoke() {
    let mut frontier = AllowlistFrontier::new();
    assert!(frontier.is_empty());
    assert_eq!(frontier.group_count(), 0);
    assert_eq!(frontier.member_count("g1"), 0);
    assert!(!frontier.is_authorized("alice", "g1"));

    frontier.allow("g1", "alice");
    frontier.allow("g1", "bob");
    frontier.allow("g2", "alice");
    assert!(!frontier.is_empty());
    assert_eq!(frontier.group_count(), 2);
    assert_eq!(frontier.member_count("g1"), 2);
    assert_eq!(frontier.member_count("g2"), 1);
    assert!(frontier.is_authorized("alice", "g1"));
    assert!(frontier.is_authorized("bob", "g1"));
    assert!(!frontier.is_authorized("bob", "g2"));

    // Revoking an absent origin or group returns false.
    assert!(!frontier.revoke("g1", "charlie"));
    assert!(!frontier.revoke("missing", "alice"));

    // Revoking the last member of g2 prunes the empty group entry.
    assert!(frontier.revoke("g2", "alice"));
    assert_eq!(frontier.group_count(), 1);
    assert_eq!(frontier.member_count("g2"), 0);
    assert!(!frontier.is_authorized("alice", "g2"));
}

#[test]
fn gate_refusal_codes_conversions_and_relay_gate_observability() {
    let cases = [
        (
            GateRefusal::InvalidEnvelope("bad".to_owned()),
            "invalid_envelope",
        ),
        (
            GateRefusal::InvalidChain("broken".to_owned()),
            "invalid_chain",
        ),
        (
            GateRefusal::NotAuthorized {
                origin: "o1".to_owned(),
                group: "g1".to_owned(),
            },
            "not_authorized",
        ),
        (GateRefusal::Duplicate, "duplicate"),
        (
            GateRefusal::from(RelayRefusal::AlreadyInChain),
            "already_in_chain",
        ),
        (GateRefusal::from(RelayRefusal::CapReached), "cap_reached"),
    ];
    for (refusal, expected_code) in cases {
        assert_eq!(refusal.code(), expected_code);
        assert!(!refusal.to_string().is_empty());
        let decision = GateDecision::Refuse(refusal.clone());
        assert!(!decision.is_forward());
        assert_eq!(decision.refusal(), Some(&refusal));
    }

    // RelayGate debug output redacts secret key bytes and exposes bounded dedupe headroom.
    let key = SigningKey::from_bytes(&[0x42u8; 32]);
    let mut gate =
        RelayGate::with_dedupe_capacity(&key, AllowlistFrontier::new(), 16).with_dedupe_limit(8);
    assert_eq!(gate.relay_id().len(), 64);
    assert_eq!(gate.forwarded(), 0);
    assert_eq!(gate.dedupe_len(), 0);
    assert_eq!(gate.dedupe_remaining_capacity(), 8);
    assert_eq!(gate.dedupe_remaining(), 8);
    assert!(!gate.is_dedupe_full());

    let dbg_str = format!("{gate:?}");
    assert!(dbg_str.contains("<redacted>"));

    gate.frontier_mut().allow("g1", "origin-1");
    assert_eq!(gate.frontier_mut().member_count("g1"), 1);
}
