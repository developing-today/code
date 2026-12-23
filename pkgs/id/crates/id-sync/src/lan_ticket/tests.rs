#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use iroh_tickets::endpoint::EndpointTicket;

use super::*;

fn sample_endpoint_ticket(seed: u8) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), 4433);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    EndpointTicket::new(addr).to_string()
}

fn sample_payload(seed: u8) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: sample_endpoint_ticket(seed),
        world_id: "world-chess-lan".to_owned(),
        app_id: "chess".to_owned(),
        instance_id: format!("inst-{seed}"),
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: vec![
            "https://relay.community.example:3340".to_owned(),
            "http://127.0.0.1:3340".to_owned(),
        ],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)),
            4433,
        )],
        facts_hash: *blake3::hash(b"chess-facts-v1").as_bytes(),
        path_status: ConnectionPathKind::EncryptedRelay,
        issued_at_ms: 10_000,
        ttl_ms: 60_000,
    }
}

#[test]
fn shape2_ticket_sign_uri_round_trip_and_verify() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let ticket = Shape2Ticket::sign(sample_payload(7), &key).unwrap();
    let parsed_ep = ticket.verify(Some(20_000)).unwrap();
    assert_eq!(parsed_ep.to_string(), ticket.endpoint_ticket);

    let uri = ticket.to_uri().unwrap();
    assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));

    let decoded = Shape2Ticket::from_uri(&uri, Some(25_000)).unwrap();
    assert_eq!(decoded, ticket);

    // JSON round-trip preserves exact signature bytes and verification.
    let json = serde_json::to_string(&ticket).unwrap();
    let from_json: Shape2Ticket = serde_json::from_str(&json).unwrap();
    assert_eq!(from_json, ticket);
    assert!(from_json.verify(Some(25_000)).is_ok());
}

#[test]
fn shape2_ticket_refuses_tampering_wrong_key_and_weak_torsion_key() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let ticket = Shape2Ticket::sign(sample_payload(11), &key).unwrap();

    // Tamper with world_id.
    let mut tampered = ticket.clone();
    tampered.world_id = "world-other".to_owned();
    assert_eq!(tampered.verify(None), Err(LanTicketError::InvalidSignature));

    // Tamper with facts_hash.
    let mut tampered_hash = ticket.clone();
    tampered_hash.facts_hash[0] ^= 0xff;
    assert_eq!(
        tampered_hash.verify(None),
        Err(LanTicketError::InvalidSignature)
    );

    // Tamper with relay URL (even if valid URL).
    let mut tampered_relay = ticket.clone();
    tampered_relay.home_relay_urls = vec!["https://attacker.example:3340".to_owned()];
    assert_eq!(
        tampered_relay.verify(None),
        Err(LanTicketError::InvalidSignature)
    );

    // Replace signer_key with another valid key -> signature mismatch.
    let other_key = SigningKey::from_bytes(&[12u8; 32]);
    let mut wrong_signer = ticket.clone();
    wrong_signer.signer_key = other_key.verifying_key().to_bytes();
    assert_eq!(
        wrong_signer.verify(None),
        Err(LanTicketError::InvalidSignature)
    );

    // Replace signer_key with identity small-order weak torsion key (1, 0, ..., 0).
    let mut weak_key = [0u8; 32];
    weak_key[0] = 1;
    let mut weak_ticket = ticket;
    weak_ticket.signer_key = weak_key;
    assert!(matches!(
        weak_ticket.verify(None),
        Err(LanTicketError::InvalidPublicKey(_))
    ));
}

#[test]
fn shape2_ticket_refuses_bad_relay_urls_expired_ttl_and_bad_uri() {
    let key = SigningKey::from_bytes(&[15u8; 32]);

    let mut bad_relay = sample_payload(15);
    bad_relay.home_relay_urls = vec!["http://relay.example.com:3340".to_owned()];
    assert!(matches!(
        Shape2Ticket::sign(bad_relay, &key),
        Err(LanTicketError::InvalidRelayUrl(_))
    ));

    let mut bad_endpoint = sample_payload(15);
    bad_endpoint.endpoint_ticket = "not-an-endpoint-ticket".to_owned();
    assert!(matches!(
        Shape2Ticket::sign(bad_endpoint, &key),
        Err(LanTicketError::InvalidEndpointTicket(_))
    ));

    let mut zero_ttl = sample_payload(15);
    zero_ttl.ttl_ms = 0;
    assert_eq!(
        Shape2Ticket::sign(zero_ttl, &key),
        Err(LanTicketError::InvalidTtl)
    );

    let valid = Shape2Ticket::sign(sample_payload(15), &key).unwrap();
    let uri = valid.to_uri().unwrap();
    assert!(matches!(
        Shape2Ticket::from_uri(&uri, Some(70_000)),
        Err(LanTicketError::Expired {
            now_ms: 70_000,
            expires_at_ms: 70_000
        })
    ));
    assert_eq!(
        Shape2Ticket::from_uri("https://wrong-scheme", None),
        Err(LanTicketError::InvalidUriPrefix)
    );
}

#[test]
fn lan_game_directory_enforces_verification_capacity_ttl_and_path_upgrade() {
    let key = SigningKey::from_bytes(&[21u8; 32]);
    let mut dir = LanGameDirectory::new(2);

    let t1 = Shape2Ticket::sign(sample_payload(1), &key).unwrap();
    let t2 = Shape2Ticket::sign(sample_payload(2), &key).unwrap();
    let t3 = Shape2Ticket::sign(sample_payload(3), &key).unwrap();

    // Forged ticket refused fail-closed.
    let mut forged = t1.clone();
    forged.signature[0] ^= 0x01;
    assert!(dir.upsert_ticket(forged, "Chess", 1, 2, 15_000).is_err());
    assert!(dir.is_empty());

    dir.upsert_ticket(t1.clone(), "Chess #1", 1, 2, 15_000)
        .unwrap();
    dir.upsert_ticket(t2.clone(), "Chess #2", 2, 2, 16_000)
        .unwrap();
    assert_eq!(dir.len(), 2);

    // Record live path upgrade without invalidating the signed ticket.
    assert!(dir.record_path_upgrade(
        &t1.world_id,
        &t1.instance_id,
        ConnectionPathKind::LanDirect,
        Some(2),
        Some("192.168.1.50:4433".to_owned()),
        17_000
    ));
    let entry1 = dir.get(&t1.world_id, &t1.instance_id).unwrap();
    assert_eq!(entry1.observed_path, ConnectionPathKind::LanDirect);
    assert_eq!(entry1.telemetry.direct_upgrade_count, 1);
    assert!(entry1.ticket.verify(Some(17_000)).is_ok());

    // Inserting a 3rd entry evicts the oldest last_seen_ms (t2 at 16_000 vs t1 at 17_000).
    dir.upsert_ticket(t3.clone(), "Chess #3", 1, 2, 18_000)
        .unwrap();
    assert_eq!(dir.len(), 2);
    assert!(dir.get(&t2.world_id, &t2.instance_id).is_none());
    assert!(dir.get(&t1.world_id, &t1.instance_id).is_some());
    assert!(dir.get(&t3.world_id, &t3.instance_id).is_some());
    assert_eq!(dir.find_by_app("chess").len(), 2);

    // TTL eviction removes expired entries.
    assert_eq!(dir.evict_expired(75_000), 2);
    assert!(dir.is_empty());
}

#[test]
fn lan_directory_refuses_signer_hijack_and_stale_replay_and_uri_refuses_trailing_bytes() {
    let host_a = SigningKey::from_bytes(&[31u8; 32]);
    let attacker_b = SigningKey::from_bytes(&[32u8; 32]);
    let mut dir = LanGameDirectory::new(8);

    let mut payload_a = sample_payload(1);
    payload_a.issued_at_ms = 20_000;
    let ticket_a = Shape2Ticket::sign(payload_a.clone(), &host_a).unwrap();
    dir.upsert_ticket(ticket_a.clone(), "Host A Chess", 1, 2, 21_000)
        .unwrap();

    // Different signer attempting to overwrite the unexpired (world_id, instance_id) fails closed.
    let mut hijack_payload = payload_a.clone();
    hijack_payload.issued_at_ms = 22_000;
    hijack_payload.home_relay_urls = vec!["https://evil.attacker.example:3340".to_owned()];
    let hijack_ticket = Shape2Ticket::sign(hijack_payload, &attacker_b).unwrap();
    assert!(matches!(
        dir.upsert_ticket(hijack_ticket, "Hijacked Chess", 1, 2, 22_500),
        Err(LanTicketError::SignerMismatch { .. })
    ));
    assert_eq!(
        dir.get(&ticket_a.world_id, &ticket_a.instance_id)
            .unwrap()
            .ticket
            .signer_key,
        ticket_a.signer_key
    );

    // Same signer replaying an older issued_at_ms fails closed with StaleTicket.
    let mut stale_payload = payload_a.clone();
    stale_payload.issued_at_ms = 19_999;
    let stale_ticket = Shape2Ticket::sign(stale_payload, &host_a).unwrap();
    assert_eq!(
        dir.upsert_ticket(stale_ticket, "Stale Chess", 1, 2, 23_000),
        Err(LanTicketError::StaleTicket {
            issued_at_ms: 19_999,
            existing_issued_at_ms: 20_000,
        })
    );

    // Same signer issuing a newer ticket refreshes the entry cleanly.
    let mut refreshed_payload = payload_a;
    refreshed_payload.issued_at_ms = 24_000;
    let refreshed = Shape2Ticket::sign(refreshed_payload, &host_a).unwrap();
    dir.upsert_ticket(refreshed, "Host A Chess Refreshed", 2, 2, 24_500)
        .unwrap();
    let entry = dir.get(&ticket_a.world_id, &ticket_a.instance_id).unwrap();
    assert_eq!(entry.ticket.issued_at_ms, 24_000);
    assert_eq!(entry.occupancy, 2);

    // Trailing unauthenticated bytes appended to a valid ticket URI fail closed.
    let mut raw = postcard::to_allocvec(&ticket_a).unwrap();
    raw.extend_from_slice(b"trailing-garbage");
    let bad_uri = format!("{SHAPE2_TICKET_URI_PREFIX}{}", URL_SAFE_NO_PAD.encode(raw));
    assert!(matches!(
        Shape2Ticket::from_uri(&bad_uri, Some(25_000)),
        Err(LanTicketError::DecodeError(_))
    ));
}

#[test]
fn lan_directory_record_path_upgrade_evicts_expired_entry_and_fails_closed() {
    let key = SigningKey::from_bytes(&[41u8; 32]);
    let mut dir = LanGameDirectory::new(4);
    let ticket = Shape2Ticket::sign(sample_payload(41), &key).unwrap();
    let expires_at = ticket.expires_at_ms();

    dir.upsert_ticket(ticket.clone(), "Chess", 1, 2, 15_000)
        .unwrap();
    assert_eq!(dir.len(), 1);

    // At expiry, path-upgrade must fail closed and evict the expired ticket
    // instead of refreshing last_seen_ms or mutating observed_path.
    assert!(!dir.record_path_upgrade(
        &ticket.world_id,
        &ticket.instance_id,
        ConnectionPathKind::LanDirect,
        Some(1),
        Some("192.168.1.50:4433".to_owned()),
        expires_at
    ));
    assert!(dir.is_empty());
    assert!(dir.get(&ticket.world_id, &ticket.instance_id).is_none());
}
