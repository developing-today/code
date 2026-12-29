//! Integration contract tests for `id_sync::relay_gate` (#3796).
//!
//! Exercises `AllowlistFrontier` authorization and group pruning, `GateRefusal`
//! stable telemetry codes and `RelayRefusal` conversion, and `GateDecision`
//! helper invariants.

use id_sync::chained_message::RelayRefusal;
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier};

#[test]
fn allowlist_frontier_tracks_groups_members_and_prunes_empty_groups_on_revoke() {
    let mut frontier = AllowlistFrontier::new();
    assert!(frontier.is_empty());
    assert_eq!(frontier.group_count(), 0);
    assert_eq!(frontier.member_count("g-alpha"), 0);
    assert!(!frontier.is_authorized("acct-1", "g-alpha"));

    frontier.allow("g-alpha", "acct-1");
    frontier.allow("g-alpha", "acct-2");
    frontier.allow("g-beta", "acct-1");

    assert!(!frontier.is_empty());
    assert_eq!(frontier.group_count(), 2);
    assert_eq!(frontier.member_count("g-alpha"), 2);
    assert_eq!(frontier.member_count("g-beta"), 1);
    assert!(frontier.is_authorized("acct-1", "g-alpha"));
    assert!(frontier.is_authorized("acct-2", "g-alpha"));
    assert!(!frontier.is_authorized("acct-2", "g-beta"));

    assert!(frontier.revoke("g-beta", "acct-1"));
    assert!(!frontier.revoke("g-beta", "acct-1"));
    assert_eq!(frontier.group_count(), 1);
    assert_eq!(frontier.member_count("g-beta"), 0);
    assert!(!frontier.is_authorized("acct-1", "g-beta"));

    assert!(frontier.revoke("g-alpha", "acct-1"));
    assert!(frontier.revoke("g-alpha", "acct-2"));
    assert!(frontier.is_empty());
    assert_eq!(frontier.group_count(), 0);
}

#[test]
fn gate_refusal_codes_conversions_and_decision_helpers_are_stable() {
    let cases = [
        (
            GateRefusal::InvalidEnvelope(String::from("bad sig")),
            "invalid_envelope",
        ),
        (
            GateRefusal::InvalidChain(String::from("broken link")),
            "invalid_chain",
        ),
        (
            GateRefusal::NotAuthorized {
                origin: String::from("acct-9"),
                group: String::from("g-priv"),
            },
            "not_authorized",
        ),
        (GateRefusal::Duplicate, "duplicate"),
        (GateRefusal::AlreadyInChain, "already_in_chain"),
        (GateRefusal::CapReached, "cap_reached"),
    ];

    for (refusal, expected_code) in cases {
        assert_eq!(refusal.code(), expected_code);
        let decision = GateDecision::Refuse(refusal.clone());
        assert!(!decision.is_forward());
        assert_eq!(decision.refusal(), Some(&refusal));
    }

    assert_eq!(
        GateRefusal::from(RelayRefusal::AlreadyInChain),
        GateRefusal::AlreadyInChain
    );
    assert_eq!(
        GateRefusal::from(RelayRefusal::CapReached),
        GateRefusal::CapReached
    );
}
