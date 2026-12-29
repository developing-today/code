//! RelayGate oracle: valid authorized message forwards with appended hop.
//!
//! Refs #10192
//!
//! ABI drift audit boundary (Refs #20792, Refs #20785): pure-Rust integration
//! oracle test with zero FFI exports, host shims, or Roc platform bindings;
//! audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` with no ABI drift.

#![expect(clippy::expect_used)]

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_id(seed: u8) -> String {
    hex_encode(key(seed).verifying_key().as_bytes())
}

fn make_envelope(origin_seed: u8, group: &str, sequence: u64) -> ChainedEnvelope {
    ChainedEnvelope::signed(
        &key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: b"hello-relay".to_vec(),
        },
        1_000,
    )
    .expect("signed envelope")
}

#[test]
fn valid_authorized_message_forwards_with_hop_and_same_id() -> Result<(), &'static str> {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-1", &key_id(1));
    let mut gate = RelayGate::new(&key(7), frontier);

    let inbound = RelayedMessage::new(make_envelope(1, "group-1", 0));
    let id = inbound.message_id().expect("message id");

    let GateDecision::Forward(out) = gate.decide(&inbound, 2_000) else {
        return Err("expected Forward");
    };
    assert_eq!(out.message_id().expect("out id"), id);
    assert_eq!(out.envelope, inbound.envelope);
    assert_eq!(out.hops.len(), 1);
    assert_eq!(out.hops[0].relay, gate.relay_id());
    assert_eq!(out.hops[0].previous_hop, None);
    assert_eq!(gate.forwarded(), 1);

    Ok(())
}
