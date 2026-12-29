#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::announcement_pkarr` (#10706, #6287, #18843, #4406).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, MAX_LIFETIME_SECONDS, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, announcement_records, bep44_signable, dns_packet,
    dns_packet_len, max_signed_announcement_bytes, resolve, txt_packet, txt_packet_multi,
    txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn base_announcement(world_key: [u8; 32], node_key: [u8; 32], name: &str) -> Announcement {
    Announcement {
        world_id: world_key,
        name: name.to_owned(),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 0,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_z32_encode_length_and_alphabet_invariants(
        key_bytes in prop::array::uniform32(any::<u8>()),
        raw in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let encoded_key = z32_encode(&key_bytes);
        prop_assert_eq!(encoded_key.len(), 52);
        prop_assert!(encoded_key.chars().all(|c| Z32_CHARS.contains(c)));
        prop_assert_eq!(encoded_key, z32_encode(&key_bytes));

        let encoded_raw = z32_encode(&raw);
        prop_assert_eq!(encoded_raw.len(), (raw.len() * 8).div_ceil(5));
        prop_assert!(encoded_raw.chars().all(|c| Z32_CHARS.contains(c)));
    }

    #[test]
    fn prop_dns_packet_and_txt_records_roundtrip_and_bounds(
        world_key in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..=max_signed_announcement_bytes()),
    ) {
        let pkt = dns_packet(&world_key, &payload).unwrap();
        prop_assert_eq!(pkt.len(), dns_packet_len(payload.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let extracted = announcement_records(&pkt, &world_key).unwrap();
        prop_assert_eq!(extracted.len(), 1);
        prop_assert_eq!(&extracted[0], &payload);

        // Empty payload and over-limit payload must fail closed.
        prop_assert!(dns_packet(&world_key, &[]).is_err());
        let too_big = vec![0xAAu8; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&world_key, &too_big).is_err());
    }

    #[test]
    fn prop_txt_packet_multi_label_validation_and_extraction(
        key in prop::array::uniform32(any::<u8>()),
        label_a in "[a-z0-9_-]{1,12}",
        label_b in "[a-z0-9_-]{1,12}",
        body_a in prop::collection::vec(any::<u8>(), 1..120),
        body_b in prop::collection::vec(any::<u8>(), 1..120),
    ) {
        prop_assume!(label_a != label_b);

        let pkt = txt_packet_multi(&key, &[(&label_a, &body_a), (&label_b, &body_b)]).unwrap();
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let got_a = txt_records(&pkt, &key, &label_a.to_ascii_uppercase()).unwrap();
        let got_b = txt_records(&pkt, &key, &label_b).unwrap();
        prop_assert_eq!(got_a, vec![body_a]);
        prop_assert_eq!(got_b, vec![body_b]);

        // Invalid labels (empty, uppercase, over 63 bytes) must be rejected.
        prop_assert!(txt_packet(&key, "", &[b"x"]).is_err());
        prop_assert!(txt_packet(&key, "UPPER", &[b"x"]).is_err());
        let long_label = "a".repeat(64);
        prop_assert!(txt_packet(&key, &long_label, &[b"x"]).is_err());
    }

    #[test]
    fn prop_pkarr_item_relay_payload_roundtrip_and_tamper_rejection(
        key_seed in 1u8..50u8,
        other_seed in 51u8..100u8,
        timestamp_us in 1u64..10_000_000_000u64,
        body in prop::collection::vec(any::<u8>(), 1..200),
        flip in 1u8..=255u8,
    ) {
        let key = signing_key(key_seed);
        let world_key = key.verifying_key().to_bytes();
        let other_key = signing_key(other_seed).verifying_key().to_bytes();

        let dns = dns_packet(&world_key, &body).unwrap();
        let signable = bep44_signable(timestamp_us, &dns);
        prop_assert!(signable.starts_with(format!("3:seqi{timestamp_us}e1:v{}:", dns.len()).as_bytes()), "expected the asserted condition to hold");

        let item = PkarrItem::sign_packet(&key, timestamp_us, dns).unwrap();
        item.verify(&world_key).unwrap();
        prop_assert!(item.verify(&other_key).is_err());

        let wire = item.to_relay_payload();
        let decoded = PkarrItem::from_relay_payload(&wire).unwrap();
        prop_assert_eq!(&decoded, &item);
        decoded.verify(&world_key).unwrap();

        // Tampering any byte of the relay payload invalidates signature verification.
        let mut tampered = wire.clone();
        tampered[0] ^= flip;
        let bad = PkarrItem::from_relay_payload(&tampered).unwrap();
        prop_assert!(bad.verify(&world_key).is_err());

        // Header-only or shorter payload must fail from_relay_payload.
        prop_assert!(PkarrItem::from_relay_payload(&wire[..72]).is_err());
    }

    #[test]
    fn prop_publisher_monotonic_seq_heartbeat_and_resolve_roundtrip(
        world_seed in 1u8..40u8,
        node_seed in 41u8..80u8,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        now_secs in 1_700_000_000u64..1_800_000_000u64,
        name in "[A-Za-z0-9 ]{1,20}",
    ) {
        // Out-of-range lifetimes fail closed.
        prop_assert!(Publisher::new(signing_key(world_seed), 0).is_err());
        prop_assert!(Publisher::new(signing_key(world_seed), MAX_LIFETIME_SECONDS + 1).is_err());

        let key = signing_key(world_seed);
        let world_key = key.verifying_key().to_bytes();
        let node_key = signing_key(node_seed).verifying_key().to_bytes();

        let mut publisher = Publisher::new(key, lifetime).unwrap();
        prop_assert!(publisher.due(now_secs));
        prop_assert_eq!(publisher.next_heartbeat_at(), None);

        // Endpoint sharing the world key must be rejected.
        let same_key_ann = base_announcement(world_key, world_key, &name);
        prop_assert!(publisher.publish(&same_key_ann, now_secs * 1_000_000).is_err());

        // Valid publish round-trips through resolve() before expiry and fails at/after expiry.
        let ann = base_announcement(world_key, node_key, &name);
        let item1 = publisher.publish(&ann, now_secs * 1_000_000).unwrap();
        let hb = publisher.heartbeat_seconds();
        prop_assert!(hb >= 1);
        prop_assert_eq!(publisher.next_heartbeat_at(), Some(now_secs + hb));
        prop_assert!(!publisher.due(now_secs));
        prop_assert!(publisher.due(now_secs + hb));

        let payload1 = item1.to_relay_payload();
        let resolved = resolve(&world_key, &payload1, now_secs).unwrap();
        prop_assert_eq!(resolved.announcement.world_id, world_key);
        prop_assert_eq!(resolved.announcement.seq, item1.timestamp_us);
        prop_assert_eq!(resolved.announcement.expires_at, now_secs + lifetime);
        prop_assert!(resolve(&world_key, &payload1, now_secs + lifetime).is_err());

        // Second publish at the same timestamp must strictly advance timestamp_us.
        let item2 = publisher.publish(&ann, now_secs * 1_000_000).unwrap();
        prop_assert!(item2.timestamp_us > item1.timestamp_us);
    }
}
