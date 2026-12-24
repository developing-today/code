#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};

fn make_message(origin: &SigningKey, group: &str, seq: u64) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        origin,
        group,
        seq,
        vec![],
        "msg",
        ChainedContent::Inline {
            bytes: b"hello".to_vec(),
        },
        1_000 + seq,
    )
    .unwrap();
    RelayedMessage::new(env)
}

#[test]
fn relay_gate_forwards_authorized_and_refuses_duplicate() {
    let origin = SigningKey::from_bytes(&[101; 32]);
    let relay = SigningKey::from_bytes(&[102; 32]);
    let msg = make_message(&origin, "grp-1", 1);

    let mut frontier = AllowlistFrontier::new();
    frontier.allow("grp-1", &msg.envelope.origin);
    let mut gate = RelayGate::new(&relay, frontier);

    match gate.decide(&msg, 2_000) {
        GateDecision::Forward(forwarded) => {
            assert_eq!(forwarded.hops.len(), 1);
            assert_eq!(forwarded.hops[0].relay, gate.relay_id());
        }
        GateDecision::Refuse(r) => assert!(false, "expected Forward, got {r:?}"),
    }
    assert_eq!(gate.forwarded(), 1);

    assert_eq!(
        gate.decide(&msg, 2_001),
        GateDecision::Refuse(GateRefusal::Duplicate)
    );
}

#[test]
fn relay_gate_refuses_unauthorized_origin() {
    let origin = SigningKey::from_bytes(&[103; 32]);
    let relay = SigningKey::from_bytes(&[104; 32]);
    let msg = make_message(&origin, "grp-secret", 1);

    let mut gate = RelayGate::new(&relay, AllowlistFrontier::new());
    assert_eq!(
        gate.decide(&msg, 2_000),
        GateDecision::Refuse(GateRefusal::NotAuthorized {
            origin: msg.envelope.origin.clone(),
            group: "grp-secret".to_owned(),
        })
    );
    assert_eq!(gate.forwarded(), 0);
}

#[test]
fn relay_gate_enforces_already_in_chain_and_cap_reached() {
    let origin = SigningKey::from_bytes(&[105; 32]);
    let relay1 = SigningKey::from_bytes(&[106; 32]);
    let relay2 = SigningKey::from_bytes(&[107; 32]);

    let mut msg = make_message(&origin, "grp-cap", 1);
    msg.append_hop(&relay1, 1_500).unwrap();

    let mut frontier1 = AllowlistFrontier::new();
    frontier1.allow("grp-cap", &msg.envelope.origin);
    let mut gate1 = RelayGate::new(&relay1, frontier1);
    assert_eq!(
        gate1.decide(&msg, 2_000),
        GateDecision::Refuse(GateRefusal::AlreadyInChain)
    );

    let mut frontier2 = AllowlistFrontier::new();
    frontier2.allow("grp-cap", &msg.envelope.origin);
    let mut gate2 = RelayGate::with_max_hops(&relay2, frontier2, 1);
    assert_eq!(
        gate2.decide(&msg, 2_000),
        GateDecision::Refuse(GateRefusal::CapReached)
    );
}
