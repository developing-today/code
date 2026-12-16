#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_directory::invites::{Invitation, MAX_PASTE_CHARS};
use iroh_base::{EndpointAddr, SecretKey, TransportAddr};
use iroh_tickets::endpoint::EndpointTicket;

fn make_ticket(seed: u8) -> EndpointTicket {
    let id = SecretKey::from_bytes(&[seed; 32]).public();
    let ip = format!("203.0.113.{seed}:4433").parse().unwrap();
    EndpointTicket::new(EndpointAddr::from_parts(id, [TransportAddr::Ip(ip)]))
}

#[test]
fn bare_and_link_invitations_roundtrip_via_display_and_parse() {
    let ticket = make_ticket(11);
    let bare = Invitation::bare(ticket.clone()).unwrap();
    assert!(bare.inviter().is_none());
    assert_eq!(bare.ticket(), &ticket);
    let reparsed_bare = Invitation::parse(&bare.to_string()).unwrap();
    assert_eq!(reparsed_bare, bare);

    let group = [0x12u8; 32];
    let by = [0x34u8; 32];
    let link = Invitation::link(group, by, ticket.clone()).unwrap();
    assert_eq!(link.inviter(), Some(by));
    assert_eq!(link.ticket(), &ticket);
    let reparsed_link = Invitation::parse(&link.to_string()).unwrap();
    assert_eq!(reparsed_link, link);
}

#[test]
fn parse_rejects_oversized_or_malformed_paste() {
    let huge = "a".repeat(MAX_PASTE_CHARS + 1);
    assert!(Invitation::parse(&huge).is_err());
    assert!(Invitation::parse("").is_err());
    assert!(Invitation::parse("not-a-ticket-or-link").is_err());
}
