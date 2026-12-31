#![forbid(unsafe_code)]
//! Integration tests for `id_sync::relay_gate` (#3796).
//!
//! Covers `AllowlistFrontier` membership isolation, `GateRefusal` codes and
//! `From<RelayRefusal>` conversions, §4.2 validation-before-forward precedence,
//! bounded dedupe eviction, loop/hop-cap enforcement, and multi-hop chaining.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, HopRecord, RelayRefusal, RelayedMessage,
};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier as _, RelayGate,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const HEX_CHARS: &[u8; 16] = b"0123456789abcdef";

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX_CHARS[usize::from(byte >> 4)]));
        out.push(char::from(HEX_CHARS[usize::from(byte & 0x0f)]));
    }
    out
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(seed: u8) -> String {
    hex_lower(&key(seed).verifying_key().to_bytes())
}

fn signed_envelope(
    origin_seed: u8,
    group: &str,
    sequence: u64,
) -> Result<ChainedEnvelope, Box<dyn std::error::Error>> {
    let env = ChainedEnvelope::signed(
        &key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: format!("payload-{sequence}").into_bytes(),
        },
        1_000 + sequence,
    )?;
    Ok(env)
}

fn gate_with_member(relay_seed: u8, group: &str, origin_seed: u8) -> RelayGate<AllowlistFrontier> {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow(group, &key_id(origin_seed));
    RelayGate::new(&key(relay_seed), frontier)
}

#[test]
fn allowlist_frontier_manages_group_and_member_isolation() {
    let mut frontier = AllowlistFrontier::new();
    assert!(frontier.is_empty());
    assert_eq!(frontier.group_count(), 0);
    assert_eq!(frontier.member_count("alpha"), 0);
    assert!(!frontier.is_authorized("alice", "alpha"));

    frontier.allow("alpha", "alice");
    frontier.allow("alpha", "alice");
    frontier.allow("alpha", "bob");
    frontier.allow("beta", "alice");

    assert!(!frontier.is_empty());
    assert_eq!(frontier.group_count(), 2);
    assert_eq!(frontier.member_count("alpha"), 2);
    assert_eq!(frontier.member_count("beta"), 1);
    assert!(frontier.is_authorized("alice", "alpha"));
    assert!(frontier.is_authorized("bob", "alpha"));
    assert!(!frontier.is_authorized("bob", "beta"));

    assert!(frontier.revoke("alpha", "bob"));
    assert!(!frontier.revoke("alpha", "bob"));
    assert!(!frontier.is_authorized("bob", "alpha"));
    assert_eq!(frontier.member_count("alpha"), 1);

    assert!(frontier.revoke("alpha", "alice"));
    assert_eq!(frontier.member_count("alpha"), 0);
    assert!(!frontier.revoke("missing", "alice"));
}

#[test]
fn gate_refusal_codes_and_relay_refusal_conversions_are_stable() {
    let already: GateRefusal = RelayRefusal::AlreadyInChain.into();
    let capped: GateRefusal = RelayRefusal::CapReached.into();
    assert_eq!(already, GateRefusal::AlreadyInChain);
    assert_eq!(capped, GateRefusal::CapReached);
    assert_eq!(already.code(), "already_in_chain");
    assert_eq!(capped.code(), "cap_reached");
    assert_eq!(GateRefusal::Duplicate.code(), "duplicate");
    assert_eq!(
        GateRefusal::InvalidEnvelope("bad".into()).code(),
        "invalid_envelope"
    );
    assert_eq!(
        GateRefusal::InvalidChain("broken".into()).code(),
        "invalid_chain"
    );
    assert_eq!(
        GateRefusal::NotAuthorized {
            origin: "o".into(),
            group: "g".into(),
        }
        .code(),
        "not_authorized"
    );
}

#[test]
fn forged_and_unauthorized_messages_are_refused_without_consuming_dedupe() -> TestResult {
    let mut gate = RelayGate::new(&key(10), AllowlistFrontier::new());

    let mut forged = signed_envelope(1, "group-a", 0)?;
    forged.content = ChainedContent::Inline {
        bytes: b"tampered".to_vec(),
    };
    let forged_decision = gate.decide(&RelayedMessage::new(forged), 2_000);
    assert!(!forged_decision.is_forward());
    assert!(matches!(
        forged_decision.refusal(),
        Some(GateRefusal::InvalidEnvelope(_))
    ));
    assert_eq!(gate.forwarded(), 0);
    assert_eq!(gate.dedupe_len(), 0);

    let valid = RelayedMessage::new(signed_envelope(1, "group-a", 1)?);
    let origin_id = key_id(1);
    let unauth = gate.decide(&valid, 2_001);
    assert!(matches!(
        unauth.refusal(),
        Some(GateRefusal::NotAuthorized { origin, group })
            if origin.as_str() == origin_id.as_str() && group.as_str() == "group-a"
    ));
    assert_eq!(gate.forwarded(), 0);
    assert_eq!(gate.dedupe_len(), 0);

    gate.frontier_mut().allow("group-a", &origin_id);
    assert!(gate.frontier().is_authorized(&origin_id, "group-a"));

    let allowed = gate.decide(&valid, 2_002);
    assert!(allowed.is_forward());
    assert_eq!(gate.forwarded(), 1);
    assert_eq!(gate.dedupe_len(), 1);
    Ok(())
}

#[test]
fn loop_echo_and_hop_cap_refuse_before_dedupe_and_forwarding() -> TestResult {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-b", &key_id(1));
    let mut gate = RelayGate::with_max_hops(&key(20), frontier, 2);
    assert_eq!(gate.max_hops(), 2);

    let msg = RelayedMessage::new(signed_envelope(1, "group-b", 0)?);
    let GateDecision::Forward(forwarded) = gate.decide(&msg, 3_000) else {
        return Err("expected initial message to forward".into());
    };
    assert_eq!(forwarded.hops.len(), 1);
    assert_eq!(forwarded.hops[0].relay, gate.relay_id());
    assert_eq!(forwarded.hops[0].previous_hop, None);

    // Echo carrying our own hop must report AlreadyInChain before Duplicate.
    let echo = gate.decide(&forwarded, 3_001);
    assert_eq!(echo, GateDecision::Refuse(GateRefusal::AlreadyInChain));

    // Redelivery without our hop reports Duplicate.
    let dup = gate.decide(&msg, 3_002);
    assert_eq!(dup, GateDecision::Refuse(GateRefusal::Duplicate));

    // A message already at max_hops (2) is refused with CapReached.
    let cap_env = signed_envelope(1, "group-b", 1)?;
    let cap_id = RelayedMessage::new(cap_env.clone()).message_id()?;
    let h1 = HopRecord::signed(&key(21), &cap_id, None, 3_010)?;
    let h2 = HopRecord::signed(&key(22), &cap_id, Some(&key_id(21)), 3_011)?;
    let at_cap = RelayedMessage {
        envelope: cap_env,
        hops: vec![h1, h2],
    };
    assert_eq!(
        gate.decide(&at_cap, 3_012),
        GateDecision::Refuse(GateRefusal::CapReached)
    );
    assert_eq!(gate.forwarded(), 1);
    Ok(())
}

#[test]
fn bounded_dedupe_evicts_oldest_and_tracks_capacity_metrics() -> TestResult {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-c", &key_id(1));
    let mut gate = RelayGate::with_dedupe_capacity(&key(30), frontier, 2);

    assert_eq!(gate.dedupe_capacity(), 2);
    assert_eq!(gate.dedupe_remaining_capacity(), 2);
    assert_eq!(gate.dedupe_remaining(), 2);
    assert!(!gate.is_dedupe_full());
    assert_eq!(gate.evicted_count(), 0);

    let m0 = RelayedMessage::new(signed_envelope(1, "group-c", 0)?);
    let m1 = RelayedMessage::new(signed_envelope(1, "group-c", 1)?);
    let m2 = RelayedMessage::new(signed_envelope(1, "group-c", 2)?);

    assert!(gate.decide(&m0, 4_000).is_forward());
    assert_eq!(gate.dedupe_remaining(), 1);
    assert!(!gate.is_dedupe_full());

    assert!(gate.decide(&m1, 4_001).is_forward());
    assert_eq!(gate.dedupe_remaining(), 0);
    assert!(gate.is_dedupe_full());
    assert_eq!(gate.evicted_count(), 0);

    assert!(gate.decide(&m2, 4_002).is_forward());
    assert_eq!(gate.dedupe_len(), 2);
    assert!(gate.is_dedupe_full());
    assert_eq!(gate.evicted_count(), 1);

    // m1 is still in the dedupe cache; m0 was evicted and can forward again.
    assert_eq!(
        gate.decide(&m1, 4_003),
        GateDecision::Refuse(GateRefusal::Duplicate)
    );
    assert!(gate.decide(&m0, 4_004).is_forward());
    assert_eq!(gate.evicted_count(), 2);
    Ok(())
}

#[test]
fn multi_hop_bridge_to_leaf_preserves_envelope_and_links_previous_hop() -> TestResult {
    let mut bridge = gate_with_member(40, "group-d", 2);
    let mut leaf = gate_with_member(41, "group-d", 2);

    let origin_msg = RelayedMessage::new(signed_envelope(2, "group-d", 0)?);
    let expected_id = origin_msg.message_id()?;

    let GateDecision::Forward(after_bridge) = bridge.decide(&origin_msg, 5_000) else {
        return Err("bridge must forward authorized message".into());
    };
    let GateDecision::Forward(after_leaf) = leaf.decide(&after_bridge, 5_005) else {
        return Err("leaf must forward bridged message".into());
    };

    assert_eq!(after_leaf.message_id()?, expected_id);
    assert_eq!(after_leaf.envelope, origin_msg.envelope);
    assert_eq!(after_leaf.hops.len(), 2);
    assert_eq!(after_leaf.hops[0].relay, bridge.relay_id());
    assert_eq!(after_leaf.hops[0].previous_hop, None);
    assert_eq!(after_leaf.hops[1].relay, leaf.relay_id());
    assert_eq!(after_leaf.hops[1].previous_hop, Some(bridge.relay_id()));
    assert_eq!(bridge.forwarded(), 1);
    assert_eq!(leaf.forwarded(), 1);
    Ok(())
}
