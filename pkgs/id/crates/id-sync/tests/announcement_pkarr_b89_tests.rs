#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, RECORD_LABEL,
    announcement_records, bep44_signable, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, resolve, txt_packet, txt_records, z32_encode,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_announcement(sk: &SigningKey, seq: u64, issued_at: u64, expires_at: u64) -> Announcement {
    Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: "Pkarr World".to_owned(),
        description: "Published over pkarr".to_owned(),
        subject: Subject::Endpoint {
            node_id: [0x22; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["pkarr".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    }
}

#[test]
fn z32_and_packet_size_bounds_are_consistent() {
    let encoded = z32_encode(&[0u8; 32]);
    assert_eq!(encoded.len(), 52);
    let max_signed = max_signed_announcement_bytes();
    assert!(max_signed > 0);
    assert!(dns_packet_len(max_signed) <= MAX_DNS_PACKET_BYTES);
    assert!(!bep44_signable(1_000_000, b"dns").is_empty());
}

#[test]
fn txt_packet_and_records_roundtrip() {
    let sk = key(10);
    let world_key = sk.verifying_key().to_bytes();
    let payload = b"hello-txt-record";
    let pkt = txt_packet(&world_key, RECORD_LABEL, &[payload]).unwrap();
    let extracted = txt_records(&pkt, &world_key, RECORD_LABEL).unwrap();
    assert_eq!(extracted, vec![payload.to_vec()]);
}

#[test]
fn pkarr_item_relay_payload_verify_and_resolve_roundtrip() {
    let sk = key(11);
    let world_key = sk.verifying_key().to_bytes();
    let ann = sample_announcement(&sk, 1, 1_000, 1_000 + DEFAULT_LIFETIME_SECONDS);
    let signed = SignedAnnouncement::sign(&sk, ann).unwrap();
    let raw = signed.to_bytes().unwrap();

    let dns = dns_packet(&world_key, &raw).unwrap();
    let recs = announcement_records(&dns, &world_key).unwrap();
    assert_eq!(recs, vec![raw]);

    let item = PkarrItem::sign(&sk, &signed).unwrap();
    item.verify(&world_key).unwrap();
    let wire = item.to_relay_payload();
    let decoded = PkarrItem::from_relay_payload(&wire).unwrap();
    assert_eq!(decoded, item);

    let resolved = resolve(&world_key, &wire, 1_500).unwrap();
    assert_eq!(resolved, signed);
}

#[test]
fn publisher_schedules_heartbeats_and_emits_verifiable_items() {
    let sk = key(12);
    let world_key = sk.verifying_key().to_bytes();
    let mut publisher = Publisher::new(sk.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
    assert!(publisher.heartbeat_seconds() > 0);
    assert!(publisher.due(1_000));
    assert_eq!(publisher.next_heartbeat_at(), None);

    let fields = sample_announcement(&sk, 1, 1_000, 1_000 + DEFAULT_LIFETIME_SECONDS);
    let item = publisher.publish(&fields, 1_000 * 1_000_000).unwrap();
    item.verify(&world_key).unwrap();
    assert!(publisher.next_heartbeat_at().is_some());
    assert!(!publisher.due(1_001));
}
