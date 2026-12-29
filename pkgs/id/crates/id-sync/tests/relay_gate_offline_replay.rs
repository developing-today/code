//! Defensive offline-replay verification tests for `id_sync::relay_gate`
//! (Refs #3796, Refs #2036, Refs #2035; design §4.2 validate-before-forward).
//!
//! Covers check-ordering precedence under compound failures, live frontier
//! revocation without dedupe reset, multi-hop echo loop detection vs alternate-
//! path deduplication, tampered hop-chain and cap-exhaustion refusal, and
//! bounded dedupe cache eviction accounting.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;

use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn account_id(seed: u8) -> String {
    hex_lower(&signing_key(seed).verifying_key().to_bytes())
}

fn signed_envelope(origin_seed: u8, group: &str, sequence: u64, body: &[u8]) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &signing_key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: body.to_vec(),
        },
        1_000 + sequence,
    )
    .expect("sign chained envelope")
}

fn authorized_gate(relay_seed: u8, group: &str, origin_seed: u8) -> RelayGate<AllowlistFrontier> {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow(group, &account_id(origin_seed));
    RelayGate::new(&signing_key(relay_seed), frontier)
}

#[test]
fn forged_unauthorized_envelope_fails_envelope_check_first_without_dedupe_pollution() {
    let mut gate = RelayGate::new(&signing_key(10), AllowlistFrontier::new());
    let mut forged = signed_envelope(1, "group-a", 0, b"legit");
    forged.content = ChainedContent::Inline {
        bytes: b"tampered".to_vec(),
    };

    let decision = gate.decide(&RelayedMessage::new(forged), 2_000);
    assert!(!decision.is_forward());
    assert!(matches!(
        decision.refusal(),
        Some(GateRefusal::InvalidEnvelope(_))
    ));
    assert_eq!(
        decision.refusal().map(GateRefusal::code),
        Some("invalid_envelope")
    );
    assert_eq!(gate.forwarded(), 0);
    assert_eq!(gate.dedupe_len(), 0);
}

#[test]
fn live_revocation_blocks_subsequent_and_replayed_messages_without_clearing_dedupe() {
    let mut gate = authorized_gate(11, "group-a", 2);
    let msg0 = RelayedMessage::new(signed_envelope(2, "group-a", 0, b"first"));
    let msg1 = RelayedMessage::new(signed_envelope(2, "group-a", 1, b"second"));

    let first = gate.decide(&msg0, 2_000);
    assert!(first.is_forward());
    assert_eq!(gate.forwarded(), 1);

    // Revoke origin mid-stream via mutable frontier handle.
    assert!(gate.frontier_mut().revoke("group-a", &account_id(2)));
    assert_eq!(gate.frontier().member_count("group-a"), 0);
    assert!(gate.frontier().is_empty());

    // New message from revoked origin is refused as NotAuthorized.
    let second = gate.decide(&msg1, 2_010);
    assert_eq!(
        second.refusal(),
        Some(&GateRefusal::NotAuthorized {
            origin: account_id(2),
            group: "group-a".to_owned(),
        })
    );
    assert_eq!(
        second.refusal().map(GateRefusal::code),
        Some("not_authorized")
    );

    // Replaying msg0 after revocation also fails authorization (runs before dedupe)
    // while retaining the original dedupe entry count.
    let replay_after_revoke = gate.decide(&msg0, 2_020);
    assert_eq!(
        replay_after_revoke.refusal().map(GateRefusal::code),
        Some("not_authorized")
    );
    assert_eq!(gate.forwarded(), 1);
}

#[test]
fn multi_hop_echo_reports_already_in_chain_while_alternate_path_reports_duplicate() {
    let mut relay_a = authorized_gate(21, "group-mesh", 3);
    let mut relay_b = authorized_gate(22, "group-mesh", 3);

    let inbound = RelayedMessage::new(signed_envelope(3, "group-mesh", 0, b"mesh-msg"));
    let msg_id = inbound.message_id().expect("compute message_id");

    let GateDecision::Forward(after_a) = relay_a.decide(&inbound, 3_000) else {
        panic!("relay A must forward authorized origin message");
    };
    assert_eq!(after_a.message_id().expect("id after A"), msg_id);
    assert_eq!(after_a.hops.len(), 1);

    let GateDecision::Forward(after_b) = relay_b.decide(&after_a, 3_005) else {
        panic!("relay B must forward single-hop message from relay A");
    };
    assert_eq!(after_b.message_id().expect("id after B"), msg_id);
    assert_eq!(after_b.hops.len(), 2);
    assert_eq!(
        after_b.hops[1].previous_hop.as_deref(),
        Some(relay_a.relay_id().as_str())
    );

    // Echoing relay B's output back to relay A triggers AlreadyInChain before Duplicate.
    let echo = relay_a.decide(&after_b, 3_010);
    assert_eq!(echo, GateDecision::Refuse(GateRefusal::AlreadyInChain));
    assert_eq!(
        echo.refusal().map(GateRefusal::code),
        Some("already_in_chain")
    );

    // Re-delivering the original 0-hop message via an alternate path triggers Duplicate.
    let alt_path = relay_a.decide(&inbound, 3_015);
    assert_eq!(alt_path, GateDecision::Refuse(GateRefusal::Duplicate));
    assert_eq!(alt_path.refusal().map(GateRefusal::code), Some("duplicate"));
}

#[test]
fn tampered_hop_chain_and_hop_cap_exhaustion_refuse_without_occupying_dedupe() {
    let mut relay_a = authorized_gate(31, "group-cap", 4);
    let mut relay_b = {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-cap", &account_id(4));
        RelayGate::with_max_hops(&signing_key(32), frontier, 1)
    };
    assert_eq!(relay_b.max_hops(), 1);

    let inbound = RelayedMessage::new(signed_envelope(4, "group-cap", 0, b"bounded"));
    let GateDecision::Forward(after_a) = relay_a.decide(&inbound, 4_000) else {
        panic!("relay A must forward");
    };

    // Tamper with relay A's hop timestamp -> InvalidChain.
    let mut tampered = after_a.clone();
    tampered.hops[0].received_at = tampered.hops[0].received_at.saturating_add(1);
    let tampered_decision = relay_b.decide(&tampered, 4_005);
    assert!(matches!(
        tampered_decision.refusal(),
        Some(GateRefusal::InvalidChain(_))
    ));
    assert_eq!(
        tampered_decision.refusal().map(GateRefusal::code),
        Some("invalid_chain")
    );
    assert_eq!(relay_b.forwarded(), 0);

    // Valid 1-hop message arriving at a gate with max_hops == 1 hits CapReached.
    let cap_decision = relay_b.decide(&after_a, 4_010);
    assert_eq!(cap_decision, GateDecision::Refuse(GateRefusal::CapReached));
    assert_eq!(
        cap_decision.refusal().map(GateRefusal::code),
        Some("cap_reached")
    );
    assert_eq!(relay_b.forwarded(), 0);
}

#[test]
fn bounded_dedupe_capacity_tracks_occupancy_and_evictions_deterministically() {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-dedupe", &account_id(5));
    let mut gate = RelayGate::with_dedupe_capacity(&signing_key(41), frontier, 2);

    assert_eq!(gate.dedupe_capacity(), 2);
    assert_eq!(gate.dedupe_remaining(), 2);
    assert!(!gate.is_dedupe_full());
    assert_eq!(gate.evicted_count(), 0);

    let m0 = RelayedMessage::new(signed_envelope(5, "group-dedupe", 0, b"m0"));
    let m1 = RelayedMessage::new(signed_envelope(5, "group-dedupe", 1, b"m1"));
    let m2 = RelayedMessage::new(signed_envelope(5, "group-dedupe", 2, b"m2"));

    assert!(gate.decide(&m0, 5_000).is_forward());
    assert_eq!(gate.dedupe_remaining_capacity(), 1);

    assert!(gate.decide(&m1, 5_001).is_forward());
    assert!(gate.is_dedupe_full());
    assert_eq!(gate.dedupe_remaining(), 0);
    assert_eq!(gate.evicted_count(), 0);

    // Third distinct message evicts one entry under capacity cap 2.
    assert!(gate.decide(&m2, 5_002).is_forward());
    assert_eq!(gate.dedupe_len(), 2);
    assert_eq!(gate.evicted_count(), 1);
    assert_eq!(
        gate.decide(&m2, 5_003),
        GateDecision::Refuse(GateRefusal::Duplicate)
    );
}
