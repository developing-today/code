//! Public-API contract tests for `id_sync::relay_gate` covering
//! validate-before-forward ordering, dedupe isolation, loop refusal, and hop caps.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

fn hex_encode_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(char::from(HEX_LOWER[usize::from(b >> 4)]));
        out.push(char::from(HEX_LOWER[usize::from(b & 0x0f)]));
    }
    out
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn account_id(seed: u8) -> String {
    hex_encode_bytes(&key(seed).verifying_key().to_bytes())
}

fn signed_msg(
    origin_seed: u8,
    group: &str,
    sequence: u64,
    payload: &[u8],
) -> Result<RelayedMessage, String> {
    let env = ChainedEnvelope::signed(
        &key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline {
            bytes: payload.to_vec(),
        },
        1_000 + sequence,
    )
    .map_err(|err| format!("sign envelope: {err}"))?;
    Ok(RelayedMessage::new(env))
}

#[test]
fn unauthorized_and_forged_traffic_never_pollutes_dedupe_or_forwarded_count() -> Result<(), String>
{
    let mut frontier = AllowlistFrontier::new();
    frontier.allow("ops", &account_id(1));
    let mut gate = RelayGate::new(&key(10), frontier);

    // Non-member origin refused before dedupe.
    let unauth = signed_msg(2, "ops", 0, b"unauth")?;
    assert!(matches!(
        gate.decide(&unauth, 2_000),
        GateDecision::Refuse(GateRefusal::NotAuthorized { .. })
    ));
    assert_eq!(gate.forwarded(), 0);

    // Forged signature refused as InvalidEnvelope before authorization.
    let mut forged = signed_msg(1, "ops", 0, b"legit")?;
    forged.envelope.content = ChainedContent::Inline {
        bytes: b"tampered".to_vec(),
    };
    assert!(matches!(
        gate.decide(&forged, 2_001),
        GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
    ));
    assert_eq!(gate.forwarded(), 0);

    // Legitimate message forwards once and dedupes on redelivery.
    let valid = signed_msg(1, "ops", 0, b"legit")?;
    assert!(matches!(
        gate.decide(&valid, 2_002),
        GateDecision::Forward(_)
    ));
    assert_eq!(gate.forwarded(), 1);
    assert_eq!(
        gate.decide(&valid, 2_003),
        GateDecision::Refuse(GateRefusal::Duplicate)
    );
    assert_eq!(gate.forwarded(), 1);
    Ok(())
}

#[test]
fn multi_hop_chain_enforces_loop_detection_and_hop_cap() -> Result<(), String> {
    let mut frontier_a = AllowlistFrontier::new();
    frontier_a.allow("fleet", &account_id(1));
    let mut gate_a = RelayGate::with_max_hops(&key(21), frontier_a, 2);

    let mut frontier_b = AllowlistFrontier::new();
    frontier_b.allow("fleet", &account_id(1));
    let mut gate_b = RelayGate::with_max_hops(&key(22), frontier_b, 2);

    let mut frontier_c = AllowlistFrontier::new();
    frontier_c.allow("fleet", &account_id(1));
    let mut gate_c = RelayGate::with_max_hops(&key(23), frontier_c, 2);

    let inbound = signed_msg(1, "fleet", 1, b"heartbeat")?;
    let GateDecision::Forward(after_a) = gate_a.decide(&inbound, 3_000) else {
        return Err(String::from("gate_a should forward initial message"));
    };
    assert_eq!(after_a.hops.len(), 1);

    // Echoing back to gate_a reports AlreadyInChain rather than Duplicate.
    assert_eq!(
        gate_a.decide(&after_a, 3_001),
        GateDecision::Refuse(GateRefusal::AlreadyInChain)
    );

    let GateDecision::Forward(after_b) = gate_b.decide(&after_a, 3_002) else {
        return Err(String::from("gate_b should forward second hop"));
    };
    assert_eq!(after_b.hops.len(), 2);

    // At max_hops == 2, gate_c must refuse with CapReached.
    assert_eq!(
        gate_c.decide(&after_b, 3_003),
        GateDecision::Refuse(GateRefusal::CapReached)
    );
    assert_eq!(gate_c.forwarded(), 0);
    Ok(())
}
