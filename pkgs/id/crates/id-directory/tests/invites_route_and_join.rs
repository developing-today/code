#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_directory::invites::{
    AcceptSender, Invitation, InviteEvent, RouteStatus, check_route, join,
};
use id_events::groups::Role;
use iroh_base::{EndpointAddr, SecretKey, TransportAddr};
use iroh_tickets::endpoint::EndpointTicket;

#[derive(Default)]
struct RecordingSender {
    sent: Vec<Vec<u8>>,
}

impl AcceptSender for RecordingSender {
    fn send(&mut self, _to: &EndpointTicket, accept: &[u8]) -> Result<()> {
        self.sent.push(accept.to_vec());
        Ok(())
    }
}

fn make_ticket(seed: u8) -> EndpointTicket {
    let id = SecretKey::from_bytes(&[seed; 32]).public();
    let ip = format!("203.0.113.{seed}:4433").parse().unwrap();
    EndpointTicket::new(EndpointAddr::from_parts(id, [TransportAddr::Ip(ip)]))
}

#[test]
fn check_route_and_join_verified_and_unverified() {
    let key = SigningKey::from_bytes(&[15u8; 32]);
    let group = [0x55u8; 32];
    let ticket = make_ticket(51);
    let event = InviteEvent::sign(&key, &group, Role::Write, 5_000, &ticket);

    let link = Invitation::link(group, key.verifying_key().to_bytes(), ticket.clone()).unwrap();
    assert_eq!(
        check_route(&link, Some(&event), 4_999).unwrap(),
        RouteStatus::Verified
    );
    assert_eq!(
        check_route(&link, None, 4_999).unwrap(),
        RouteStatus::Unverified
    );

    let bare = Invitation::bare(ticket).unwrap();
    assert_eq!(
        check_route(&bare, Some(&event), 4_999).unwrap(),
        RouteStatus::Unverified
    );

    let mut sender = RecordingSender::default();
    let status = join(&link, Some(&event), 1_000, &mut sender, b"accept-bytes").unwrap();
    assert_eq!(status, RouteStatus::Verified);
    assert_eq!(sender.sent, vec![b"accept-bytes".to_vec()]);
}

#[test]
fn join_refuses_expired_or_mismatched_event_without_sending() {
    let key = SigningKey::from_bytes(&[16u8; 32]);
    let other_key = SigningKey::from_bytes(&[17u8; 32]);
    let group = [0x66u8; 32];
    let ticket = make_ticket(52);
    let event = InviteEvent::sign(&key, &group, Role::Read, 5_000, &ticket);

    let link = Invitation::link(group, key.verifying_key().to_bytes(), ticket.clone()).unwrap();
    let mut sender = RecordingSender::default();
    assert!(join(&link, Some(&event), 5_000, &mut sender, b"payload").is_err());
    assert!(sender.sent.is_empty());

    let wrong_inviter =
        Invitation::link(group, other_key.verifying_key().to_bytes(), ticket).unwrap();
    assert!(join(&wrong_inviter, Some(&event), 1_000, &mut sender, b"payload").is_err());
    assert!(sender.sent.is_empty());
}
