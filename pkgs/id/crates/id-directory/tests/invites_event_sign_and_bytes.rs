#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_directory::invites::InviteEvent;
use id_events::groups::Role;
use iroh_base::{EndpointAddr, SecretKey, TransportAddr};
use iroh_tickets::endpoint::EndpointTicket;

fn make_ticket(seed: u8) -> EndpointTicket {
    let id = SecretKey::from_bytes(&[seed; 32]).public();
    let ip = format!("203.0.113.{seed}:4433").parse().unwrap();
    EndpointTicket::new(EndpointAddr::from_parts(id, [TransportAddr::Ip(ip)]))
}

#[test]
fn invite_event_sign_serialize_and_verify() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let group = [0x99u8; 32];
    let ticket = make_ticket(21);

    let ev = InviteEvent::sign(&key, &group, Role::Write, 9_999_999, &ticket);
    ev.verify_signature().unwrap();
    assert_eq!(ev.body.group(), group);
    assert_eq!(ev.body.inviter, key.verifying_key().to_bytes());
    assert_eq!(ev.body.role, Role::Write);

    let raw = ev.to_bytes();
    let decoded = InviteEvent::from_bytes(&raw).unwrap();
    assert_eq!(decoded, ev);
    assert_eq!(decoded.body.digest(), ev.body.digest());
}

#[test]
fn invite_event_detects_tampered_signature_and_bad_bytes() {
    let key = SigningKey::from_bytes(&[8u8; 32]);
    let mut ev = InviteEvent::sign(&key, &[1u8; 32], Role::Read, 5_000, &make_ticket(22));
    ev.signature[0] ^= 0x01;
    assert!(ev.verify_signature().is_err());

    assert!(InviteEvent::from_bytes(b"corrupt").is_err());
}
