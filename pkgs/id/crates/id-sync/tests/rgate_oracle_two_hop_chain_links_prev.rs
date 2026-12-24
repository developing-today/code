//! RelayGate oracle: multi-hop previous_hop linkage.
//!
//! Refs #10192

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

use id_sync::chained_message::check_hop_chain;

#[test]
fn two_hop_forward_links_previous_hop_and_validates() -> Result<(), &'static str> {
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("group-1", &key_id(1));
    let mut gate_a = RelayGate::new(&key(7), frontier.clone());
    let mut gate_b = RelayGate::new(&key(8), frontier);

    let inbound = RelayedMessage::new(make_envelope(1, "group-1", 0));
    let id = inbound.message_id().expect("id");

    let GateDecision::Forward(after_a) = gate_a.decide(&inbound, 2_000) else {
        return Err("gate_a forward");
    };
    let GateDecision::Forward(after_b) = gate_b.decide(&after_a, 2_010) else {
        return Err("gate_b forward");
    };

    assert_eq!(after_b.hops.len(), 2);
    assert_eq!(after_b.hops[0].previous_hop, None);
    assert_eq!(after_b.hops[1].previous_hop, Some(gate_a.relay_id()));
    assert_eq!(after_b.hops[1].relay, gate_b.relay_id());
    check_hop_chain(&id, &after_b.hops, 4).expect("valid 2-hop chain");

    Ok(())
}
