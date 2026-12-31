//! Integration tests for [`id_sync::relay_gate`] admission, dedupe eviction,
//! hop-chain enforcement, and live frontier updates (Refs #2036, #3796).

use std::error::Error;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, HopRecord, RelayRefusal, RelayedMessage,
};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn origin_hex(key: &SigningKey) -> String {
    RelayGate::new(key, AllowlistFrontier::new()).relay_id()
}

fn make_relayed(
    origin_key: &SigningKey,
    group: &str,
    sequence: u64,
    payload: &[u8],
) -> Result<RelayedMessage, Box<dyn Error>> {
    let envelope = ChainedEnvelope::signed(
        origin_key,
        group,
        sequence,
        Vec::new(),
        "sync.delta",
        ChainedContent::Inline {
            bytes: payload.to_vec(),
        },
        1_735_653_750 + sequence,
    )?;
    Ok(RelayedMessage::new(envelope))
}

#[test]
fn allowlist_frontier_allow_revoke_and_counts() {
    let mut frontier = AllowlistFrontier::new();
    assert!(frontier.is_empty());
    assert_eq!(frontier.group_count(), 0);
    assert_eq!(frontier.member_count("alpha"), 0);

    frontier.allow("alpha", "node-a");
    frontier.allow("alpha", "node-a");
    frontier.allow("alpha", "node-b");
    frontier.allow("beta", "node-c");

    assert!(!frontier.is_empty());
    assert_eq!(frontier.group_count(), 2);
    assert_eq!(frontier.member_count("alpha"), 2);
    assert_eq!(frontier.member_count("beta"), 1);
    assert!(frontier.is_authorized("node-a", "alpha"));
    assert!(frontier.is_authorized("node-c", "beta"));
    assert!(!frontier.is_authorized("node-c", "alpha"));

    assert!(frontier.revoke("beta", "node-c"));
    assert!(!frontier.revoke("beta", "node-c"));
    assert_eq!(frontier.group_count(), 1);
    assert_eq!(frontier.member_count("beta"), 0);
    assert!(!frontier.is_authorized("node-c", "beta"));
}

#[test]
fn gate_forwards_authorized_envelope_and_appends_verified_hop() -> Result<(), Box<dyn Error>> {
    let origin_key = signing_key(1);
    let relay_key = signing_key(2);

    let mut frontier = AllowlistFrontier::new();
    frontier.allow("ops-group", &origin_hex(&origin_key));

    let mut gate = RelayGate::new(&relay_key, frontier);
    assert_eq!(gate.max_hops(), DEFAULT_MAX_HOPS);
    assert_eq!(gate.forwarded(), 0);
    assert_eq!(gate.dedupe_len(), 0);

    let incoming = make_relayed(&origin_key, "ops-group", 1, b"hello-cloud")?;
    let decision = gate.decide(&incoming, 1_735_653_800);
    assert!(decision.is_forward());
    assert!(decision.refusal().is_none());

    let GateDecision::Forward(forwarded) = decision else {
        return Err(String::from("expected Forward decision").into());
    };
    assert_eq!(forwarded.hops.len(), 1);
    assert_eq!(forwarded.hops[0].relay, gate.relay_id());
    assert_eq!(forwarded.hops[0].received_at, 1_735_653_800);
    forwarded.verify_envelope()?;
    forwarded.check_hops()?;

    assert_eq!(gate.forwarded(), 1);
    assert_eq!(gate.dedupe_len(), 1);
    Ok(())
}

#[test]
fn gate_refuses_unauthorized_origin_without_consuming_dedupe_slot() -> Result<(), Box<dyn Error>> {
    let origin_key = signing_key(10);
    let relay_key = signing_key(11);
    let origin_id = origin_hex(&origin_key);

    let mut gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
    let msg = make_relayed(&origin_key, "restricted", 1, b"payload")?;

    let denied = gate.decide(&msg, 1_735_653_810);
    assert!(!denied.is_forward());
    let Some(refusal) = denied.refusal() else {
        return Err(String::from("expected refusal for unauthorized origin").into());
    };
    assert_eq!(refusal.code(), "not_authorized");
    assert_eq!(
        refusal,
        &GateRefusal::NotAuthorized {
            origin: origin_id.clone(),
            group: String::from("restricted"),
        }
    );
    assert_eq!(gate.forwarded(), 0);
    assert_eq!(gate.dedupe_len(), 0);

    gate.frontier_mut().allow("restricted", &origin_id);
    let allowed = gate.decide(&msg, 1_735_653_811);
    assert!(allowed.is_forward());
    assert_eq!(gate.forwarded(), 1);
    assert_eq!(gate.dedupe_len(), 1);
    Ok(())
}

#[test]
fn gate_refuses_duplicate_message_and_re_admits_after_fifo_eviction() -> Result<(), Box<dyn Error>>
{
    let origin_key = signing_key(20);
    let relay_key = signing_key(21);

    let mut frontier = AllowlistFrontier::new();
    frontier.allow("cache-group", &origin_hex(&origin_key));

    let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier, 2);
    assert_eq!(gate.dedupe_capacity(), 2);
    assert_eq!(gate.dedupe_remaining_capacity(), 2);
    assert_eq!(gate.dedupe_remaining(), 2);
    assert!(!gate.is_dedupe_full());
    assert_eq!(gate.evicted_count(), 0);

    let msg1 = make_relayed(&origin_key, "cache-group", 1, b"m1")?;
    let msg2 = make_relayed(&origin_key, "cache-group", 2, b"m2")?;
    let msg3 = make_relayed(&origin_key, "cache-group", 3, b"m3")?;

    assert!(gate.decide(&msg1, 100).is_forward());
    let dup = gate.decide(&msg1, 101);
    assert_eq!(dup.refusal(), Some(&GateRefusal::Duplicate));
    assert_eq!(GateRefusal::Duplicate.code(), "duplicate");

    assert!(gate.decide(&msg2, 102).is_forward());
    assert!(gate.is_dedupe_full());
    assert_eq!(gate.dedupe_remaining_capacity(), 0);
    assert_eq!(gate.dedupe_remaining(), 0);
    assert_eq!(gate.evicted_count(), 0);

    assert!(gate.decide(&msg3, 103).is_forward());
    assert_eq!(gate.dedupe_len(), 2);
    assert_eq!(gate.evicted_count(), 1);

    // msg1 was evicted when msg3 entered, so it can now be forwarded again.
    assert!(gate.decide(&msg1, 104).is_forward());
    // `forwarded()` is the number of IDs currently retained in the bounded
    // dedupe set, not a cumulative forward total (relay_gate.rs:306-310),
    // so at capacity 2 it stays 2 however many messages were forwarded;
    // the two evictions are counted separately.
    assert_eq!(gate.forwarded(), 2);
    assert_eq!(gate.dedupe_len(), 2);
    assert_eq!(gate.evicted_count(), 2);
    Ok(())
}

#[test]
fn gate_refuses_hop_loop_and_hop_cap_reached() -> Result<(), Box<dyn Error>> {
    let origin_key = signing_key(30);
    let relay_a = signing_key(31);
    let relay_b = signing_key(32);

    let mut frontier_a = AllowlistFrontier::new();
    frontier_a.allow("mesh", &origin_hex(&origin_key));
    let mut gate_a = RelayGate::new(&relay_a, frontier_a);

    let mut frontier_b = AllowlistFrontier::new();
    frontier_b.allow("mesh", &origin_hex(&origin_key));
    let mut gate_b = RelayGate::with_max_hops(&relay_b, frontier_b, 1);

    let initial = make_relayed(&origin_key, "mesh", 1, b"hop-test")?;
    let GateDecision::Forward(after_a) = gate_a.decide(&initial, 200) else {
        return Err(String::from("expected gate_a to forward initial message").into());
    };

    // Sending back to gate_a triggers loop detection (AlreadyInChain).
    let loop_check = gate_a.decide(&after_a, 201);
    assert_eq!(loop_check.refusal(), Some(&GateRefusal::AlreadyInChain));
    assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");

    // Sending to gate_b with max_hops == 1 triggers CapReached.
    let cap_check = gate_b.decide(&after_a, 202);
    assert_eq!(cap_check.refusal(), Some(&GateRefusal::CapReached));
    assert_eq!(GateRefusal::CapReached.code(), "cap_reached");

    assert_eq!(
        GateRefusal::from(RelayRefusal::AlreadyInChain),
        GateRefusal::AlreadyInChain
    );
    assert_eq!(
        GateRefusal::from(RelayRefusal::CapReached),
        GateRefusal::CapReached
    );
    Ok(())
}

#[test]
fn gate_refuses_tampered_envelope_and_broken_hop_chain() -> Result<(), Box<dyn Error>> {
    let origin_key = signing_key(40);
    let relay_key = signing_key(41);
    let other_relay = signing_key(42);

    let mut frontier = AllowlistFrontier::new();
    frontier.allow("integrity", &origin_hex(&origin_key));
    let mut gate = RelayGate::new(&relay_key, frontier);

    let mut tampered = make_relayed(&origin_key, "integrity", 1, b"original")?;
    tampered.envelope.sequence = 999;
    let bad_env = gate.decide(&tampered, 300);
    let Some(env_refusal) = bad_env.refusal() else {
        return Err(String::from("expected InvalidEnvelope refusal").into());
    };
    assert_eq!(env_refusal.code(), "invalid_envelope");
    assert!(matches!(env_refusal, GateRefusal::InvalidEnvelope(_)));

    let mut broken_chain = make_relayed(&origin_key, "integrity", 2, b"valid-body")?;
    // A hop signed for a *different* message: the ID must still be
    // well-formed (32-byte hex, chained_message.rs:341-344 — a literal
    // "wrong-message-id" makes `HopRecord::signed` itself fail in setup),
    // so transplant a hop signed over another envelope's real ID. The
    // gate then verifies it against this message's ID
    // (relay_gate.rs:376-378 -> chained_message.rs:365-378) and the
    // signature does not verify: InvalidChain.
    let other = make_relayed(&origin_key, "integrity", 3, b"other-body")?;
    let bogus_hop = HopRecord::signed(&other_relay, &other.message_id()?, None, 299)?;
    broken_chain.hops.push(bogus_hop);
    let bad_chain = gate.decide(&broken_chain, 301);
    let Some(chain_refusal) = bad_chain.refusal() else {
        return Err(String::from("expected InvalidChain refusal").into());
    };
    assert_eq!(chain_refusal.code(), "invalid_chain");
    assert!(matches!(chain_refusal, GateRefusal::InvalidChain(_)));

    assert_eq!(gate.forwarded(), 0);
    assert_eq!(gate.dedupe_len(), 0);
    Ok(())
}

#[test]
fn gate_debug_redacts_secret_and_frontier_mut_revokes_live() -> Result<(), Box<dyn Error>> {
    let origin_key = signing_key(50);
    let relay_key = signing_key(51);
    let origin_id = origin_hex(&origin_key);

    let mut frontier = AllowlistFrontier::new();
    frontier.allow("live", &origin_id);

    let mut gate = RelayGate::new(&relay_key, frontier).with_dedupe_limit(16);
    assert_eq!(gate.dedupe_capacity(), 16);
    assert_eq!(gate.frontier().member_count("live"), 1);

    let debug_repr = format!("{gate:?}");
    assert!(debug_repr.contains("<redacted>"));

    let msg1 = make_relayed(&origin_key, "live", 1, b"before-revoke")?;
    assert!(gate.decide(&msg1, 400).is_forward());

    assert!(gate.frontier_mut().revoke("live", &origin_id));
    let msg2 = make_relayed(&origin_key, "live", 2, b"after-revoke")?;
    let denied = gate.decide(&msg2, 401);
    assert_eq!(
        denied.refusal(),
        Some(&GateRefusal::NotAuthorized {
            origin: origin_id,
            group: String::from("live"),
        })
    );
    Ok(())
}
