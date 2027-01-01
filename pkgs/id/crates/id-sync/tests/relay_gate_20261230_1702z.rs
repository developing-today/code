//! Integration tests for `id_sync::relay_gate` covering membership
//! frontier lifecycle, bounded dedupe eviction accounting, hop-cap and
//! loop refusal paths, secret redaction in `Debug`, and refusal codes.
//!
//! Refs #2036, Refs #3796.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayRefusal, RelayedMessage};
use id_sync::relay_gate::{
    AllowlistFrontier, GateDecision, GateRefusal, MembershipFrontier, RelayGate,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(seed: u8) -> String {
    hex_encode(&key(seed).verifying_key().to_bytes())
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

#[test]
fn allowlist_frontier_lifecycle_and_revocation_pruning() {
    let mut frontier = AllowlistFrontier::new();
    assert!(frontier.is_empty());
    assert_eq!(frontier.group_count(), 0);
    assert_eq!(frontier.member_count("g1"), 0);
    assert!(!frontier.is_authorized("origin-a", "g1"));

    frontier.allow("g1", "origin-a");
    frontier.allow("g1", "origin-b");
    frontier.allow("g2", "origin-a");

    assert!(!frontier.is_empty());
    assert_eq!(frontier.group_count(), 2);
    assert_eq!(frontier.member_count("g1"), 2);
    assert_eq!(frontier.member_count("g2"), 1);
    assert!(frontier.is_authorized("origin-a", "g1"));
    assert!(frontier.is_authorized("origin-b", "g1"));
    assert!(!frontier.is_authorized("origin-b", "g2"));

    assert!(!frontier.revoke("g1", "missing"));
    assert!(!frontier.revoke("unknown", "origin-a"));

    assert!(frontier.revoke("g1", "origin-a"));
    assert_eq!(frontier.member_count("g1"), 1);
    assert!(!frontier.is_authorized("origin-a", "g1"));
    assert!(frontier.is_authorized("origin-b", "g1"));

    assert!(frontier.revoke("g1", "origin-b"));
    assert_eq!(frontier.group_count(), 1);
    assert_eq!(frontier.member_count("g1"), 0);

    assert!(frontier.revoke("g2", "origin-a"));
    assert!(frontier.is_empty());
    assert_eq!(frontier.group_count(), 0);
}

#[test]
fn relay_gate_debug_redacts_secret_and_allows_frontier_updates() -> TestResult {
    let mut gate = RelayGate::new(&key(9), AllowlistFrontier::new());
    let dbg_text = format!("{gate:?}");
    assert!(dbg_text.contains("<redacted>"));
    assert_eq!(gate.relay_id(), key_id(9));
    assert!(gate.frontier().is_empty());

    let inbound = RelayedMessage::new(signed_envelope(1, "group-alpha", 0)?);
    let refused = gate.decide(&inbound, 2_000);
    assert!(!refused.is_forward());
    match refused.refusal() {
        Some(GateRefusal::NotAuthorized { origin, group }) => {
            assert_eq!(origin, &key_id(1));
            assert_eq!(group, "group-alpha");
            assert_eq!(
                GateRefusal::NotAuthorized {
                    origin: origin.clone(),
                    group: group.clone()
                }
                .code(),
                "not_authorized"
            );
        }
        other => return Err(format!("expected NotAuthorized, got {other:?}").into()),
    }
    assert_eq!(gate.forwarded(), 0);
    assert_eq!(gate.dedupe_len(), 0);

    gate.frontier_mut().allow("group-alpha", &key_id(1));
    let forwarded = gate.decide(&inbound, 2_001);
    assert!(forwarded.is_forward());
    assert!(forwarded.refusal().is_none());
    assert_eq!(gate.forwarded(), 1);
    assert_eq!(gate.dedupe_len(), 1);
    Ok(())
}

#[test]
fn relay_gate_dedupe_capacity_eviction_and_remaining_accounting() -> TestResult {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-1", &key_id(1));

    let mut gate = RelayGate::with_dedupe_capacity(&key(7), frontier.clone(), 2);
    assert_eq!(gate.dedupe_capacity(), 2);
    assert_eq!(gate.dedupe_len(), 0);
    assert_eq!(gate.dedupe_remaining(), 2);
    assert_eq!(gate.dedupe_remaining_capacity(), 2);
    assert!(!gate.is_dedupe_full());
    assert_eq!(gate.evicted_count(), 0);

    let m0 = RelayedMessage::new(signed_envelope(1, "group-1", 0)?);
    assert!(gate.decide(&m0, 3_000).is_forward());
    assert_eq!(gate.dedupe_len(), 1);
    assert_eq!(gate.dedupe_remaining(), 1);
    assert!(!gate.is_dedupe_full());

    let dup = gate.decide(&m0, 3_001);
    assert_eq!(dup, GateDecision::Refuse(GateRefusal::Duplicate));
    assert_eq!(GateRefusal::Duplicate.code(), "duplicate");
    assert_eq!(gate.forwarded(), 1);

    let m1 = RelayedMessage::new(signed_envelope(1, "group-1", 1)?);
    assert!(gate.decide(&m1, 3_002).is_forward());
    assert_eq!(gate.dedupe_len(), 2);
    assert_eq!(gate.dedupe_remaining(), 0);
    assert!(gate.is_dedupe_full());
    assert_eq!(gate.evicted_count(), 0);

    let m2 = RelayedMessage::new(signed_envelope(1, "group-1", 2)?);
    assert!(gate.decide(&m2, 3_003).is_forward());
    assert_eq!(gate.dedupe_len(), 2);
    assert_eq!(gate.dedupe_remaining(), 0);
    assert!(gate.is_dedupe_full());
    assert_eq!(gate.evicted_count(), 1);
    // `forwarded()` is the retained dedupe-set length, not a cumulative
    // forward counter (crates/id-sync/src/relay_gate.rs:308), so after
    // the eviction above it stays at capacity 2.
    assert_eq!(gate.forwarded(), 2);

    let builder_gate = RelayGate::new(&key(7), frontier).with_dedupe_limit(4);
    assert_eq!(builder_gate.dedupe_capacity(), 4);
    assert_eq!(builder_gate.dedupe_remaining_capacity(), 4);
    Ok(())
}

#[test]
fn relay_gate_hop_cap_and_loop_detection() -> TestResult {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-1", &key_id(1));

    let mut gate_loop = RelayGate::with_max_hops(&key(11), frontier.clone(), 4);
    assert_eq!(gate_loop.max_hops(), 4);

    let inbound = RelayedMessage::new(signed_envelope(1, "group-1", 10)?);
    let first_out = match gate_loop.decide(&inbound, 4_000) {
        GateDecision::Forward(msg) => msg,
        GateDecision::Refuse(reason) => {
            return Err(format!("expected forward from gate_loop, got {reason:?}").into());
        }
    };
    assert_eq!(first_out.hops.len(), 1);

    // A fresh gate with the same relay identity sees itself in the hop chain
    // before dedupe can mask the loop refusal.
    let mut gate_loop_fresh = RelayGate::with_max_hops(&key(11), frontier.clone(), 4);
    let looped = gate_loop_fresh.decide(&first_out, 4_001);
    assert_eq!(looped, GateDecision::Refuse(GateRefusal::AlreadyInChain));
    assert_eq!(GateRefusal::AlreadyInChain.code(), "already_in_chain");

    // A distinct relay with max_hops = 1 refuses a message that already has 1 hop.
    let mut gate_capped = RelayGate::with_max_hops(&key(12), frontier, 1);
    assert_eq!(gate_capped.max_hops(), 1);
    let capped = gate_capped.decide(&first_out, 4_002);
    assert_eq!(capped, GateDecision::Refuse(GateRefusal::CapReached));
    assert_eq!(GateRefusal::CapReached.code(), "cap_reached");
    assert_eq!(gate_capped.forwarded(), 0);
    Ok(())
}

struct PrefixFrontier {
    allowed_group_prefix: String,
}

impl MembershipFrontier for PrefixFrontier {
    fn is_authorized(&self, _origin: &str, group: &str) -> bool {
        group.starts_with(&self.allowed_group_prefix)
    }
}

#[test]
fn custom_membership_frontier_and_refusal_conversions() -> TestResult {
    let mut gate = RelayGate::new(
        &key(21),
        PrefixFrontier {
            allowed_group_prefix: "tenant-".to_owned(),
        },
    );

    let ok_msg = RelayedMessage::new(signed_envelope(2, "tenant-prod", 0)?);
    assert!(gate.decide(&ok_msg, 5_000).is_forward());

    let denied_msg = RelayedMessage::new(signed_envelope(2, "public-lobby", 1)?);
    assert!(matches!(
        gate.decide(&denied_msg, 5_001),
        GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
    ));

    let from_loop = GateRefusal::from(RelayRefusal::AlreadyInChain);
    assert_eq!(from_loop, GateRefusal::AlreadyInChain);
    assert!(!from_loop.to_string().is_empty());

    let from_cap = GateRefusal::from(RelayRefusal::CapReached);
    assert_eq!(from_cap, GateRefusal::CapReached);
    assert!(!from_cap.to_string().is_empty());

    let inv_env = GateRefusal::InvalidEnvelope("bad sig".to_owned());
    assert_eq!(inv_env.code(), "invalid_envelope");
    let inv_chain = GateRefusal::InvalidChain("broken link".to_owned());
    assert_eq!(inv_chain.code(), "invalid_chain");
    Ok(())
}
