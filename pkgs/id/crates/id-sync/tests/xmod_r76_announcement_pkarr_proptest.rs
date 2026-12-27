#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::announcement_pkarr` (Run 76 audit, Refs #4406).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, MAX_LIFETIME_SECONDS, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, RECORD_LABEL,
    announcement_records, bep44_signable, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, resolve, txt_packet, txt_packet_multi, txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn sample_announcement(
    world_key: [u8; 32],
    node_id: [u8; 32],
    name: String,
    visibility: Visibility,
    occupancy: Occupancy,
) -> Announcement {
    Announcement {
        world_id: world_key,
        name,
        description: "audit world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: Some("https://relay.example".to_owned()),
        },
        occupancy,
        tags: vec!["sync".to_owned()],
        visibility,
        issued_at: 0,
        expires_at: 0,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn z32_encode_uses_valid_alphabet_and_exact_length(
        bytes in prop::collection::vec(any::<u8>(), 0..96),
        key in any::<[u8; 32]>(),
    ) {
        let encoded = z32_encode(&bytes);
        let expected_len = (bytes.len() * 8).div_ceil(5);
        prop_assert_eq!(encoded.len(), expected_len);
        prop_assert!(encoded.chars().all(|c| Z32_CHARS.contains(c)));

        let key_encoded = z32_encode(&key);
        prop_assert_eq!(key_encoded.len(), 52);
        prop_assert!(key_encoded.chars().all(|c| Z32_CHARS.contains(c)));
    }

    #[test]
    fn dns_packet_and_txt_packet_round_trip_across_255_byte_chunks(
        key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=max_signed_announcement_bytes()),
        label in "[a-z0-9_-]{1,16}",
    ) {
        // Single-record announcement packet round-trip + exact length model.
        let pkt = dns_packet(&key, &payload).unwrap();
        prop_assert_eq!(pkt.len(), dns_packet_len(payload.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);
        let decoded = announcement_records(&pkt, &key).unwrap();
        prop_assert_eq!(decoded, vec![payload.clone()]);

        // General txt_packet round-trip under arbitrary valid label (case-insensitive query).
        // The 1000-byte packet budget is shared with the record name, so
        // the payload that fits shrinks as the label grows:
        // `max_signed_announcement_bytes()` is sized for the fixed
        // RECORD_LABEL ("_ida") announcement packet, not for arbitrary
        // labels. Truncate to a budget that fits every generated label
        // (label + 77 bytes of packet overhead + 255-chunk bytes <= 1000).
        let txt_budget = 900_usize.saturating_sub(label.len());
        let txt_payload = &payload[..payload.len().min(txt_budget)];
        let txt_pkt = txt_packet(&key, &label, &[txt_payload]).unwrap();
        let extracted = txt_records(&txt_pkt, &key, &label.to_ascii_uppercase()).unwrap();
        prop_assert_eq!(extracted, vec![txt_payload.to_vec()]);

        // Empty payload is always refused.
        prop_assert!(dns_packet(&key, &[]).is_err());
        prop_assert!(txt_packet(&key, &label, &[&[]]).is_err());
        // Oversize payload beyond max_signed_announcement_bytes() is always refused.
        let oversize = vec![0xAB; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&key, &oversize).is_err());
    }

    #[test]
    fn txt_packet_multi_separates_record_families(
        key in any::<[u8; 32]>(),
        body_a in prop::collection::vec(any::<u8>(), 1..180),
        body_b in prop::collection::vec(any::<u8>(), 1..180),
    ) {
        let pkt = txt_packet_multi(
            &key,
            &[(RECORD_LABEL, body_a.as_slice()), ("_idf", body_b.as_slice())],
        )
        .unwrap();
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);
        prop_assert_eq!(announcement_records(&pkt, &key).unwrap(), vec![body_a]);
        prop_assert_eq!(txt_records(&pkt, &key, "_idf").unwrap(), vec![body_b]);
        prop_assert!(txt_records(&pkt, &key, "_other").unwrap().is_empty());
    }

    #[test]
    fn bep44_signable_and_relay_payload_round_trip(
        key_seed in any::<[u8; 32]>(),
        timestamp_us in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..300),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let world_key = key.verifying_key().to_bytes();
        let dns = dns_packet(&world_key, &payload).unwrap();

        let signable = bep44_signable(timestamp_us, &dns);
        let expected_prefix = format!("3:seqi{timestamp_us}e1:v{}:", dns.len());
        prop_assert!(signable.starts_with(expected_prefix.as_bytes()));
        prop_assert_eq!(&signable[expected_prefix.len()..], dns.as_slice());

        let item = PkarrItem::sign_packet(&key, timestamp_us, dns).unwrap();
        prop_assert!(item.verify(&world_key).is_ok());

        let wire = item.to_relay_payload();
        let parsed = PkarrItem::from_relay_payload(&wire).unwrap();
        prop_assert_eq!(parsed, item);

        // Truncated header is always refused.
        prop_assert!(PkarrItem::from_relay_payload(&wire[..72]).is_err());
    }

    #[test]
    fn publisher_enforces_monotonic_seq_heartbeat_and_resolve_verification(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        endpoint_node_id in any::<[u8; 32]>(),
        lifetime_seconds in 1u64..=MAX_LIFETIME_SECONDS,
        t1_sec in 1_000_000u64..2_000_000_000,
        t2_sec in 1_000_000u64..2_000_000_000,
        name in "[A-Za-z0-9 _-]{1,24}",
        listed in any::<bool>(),
        flip_idx in 0usize..64,
    ) {
        prop_assume!(world_seed != other_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let other_pub = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(endpoint_node_id != world_pub);

        // Invalid lifetimes (0 and > MAX_LIFETIME_SECONDS) are refused.
        prop_assert!(Publisher::new(world_key.clone(), 0).is_err());
        prop_assert!(Publisher::new(world_key.clone(), MAX_LIFETIME_SECONDS + 1).is_err());

        let mut publisher = Publisher::new(world_key, lifetime_seconds).unwrap();
        let expected_hb = (lifetime_seconds.min(DHT_RETENTION_SECONDS) / 2).max(1);
        prop_assert_eq!(publisher.heartbeat_seconds(), expected_hb);
        prop_assert!(publisher.due(t1_sec));
        prop_assert_eq!(publisher.next_heartbeat_at(), None);

        let vis = if listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };
        let ann = sample_announcement(world_pub, endpoint_node_id, name, vis, Occupancy::HasRoom);

        // Endpoint node_id == world_key must be refused.
        let mut self_ep = ann.clone();
        self_ep.subject = Subject::Endpoint {
            node_id: world_pub,
            relay: None,
        };
        prop_assert!(publisher.publish(&self_ep, t1_sec * 1_000_000).is_err());

        // First publish succeeds and resolves cleanly at t1_sec.
        let t1_us = t1_sec * 1_000_000;
        let item1 = publisher.publish(&ann, t1_us).unwrap();
        prop_assert_eq!(item1.timestamp_us, t1_us);
        prop_assert_eq!(publisher.next_heartbeat_at(), Some(t1_sec + expected_hb));
        prop_assert!(!publisher.due(t1_sec));
        prop_assert!(publisher.due(t1_sec + expected_hb));

        let payload1 = item1.to_relay_payload();
        let resolved1 = resolve(&world_pub, &payload1, t1_sec).unwrap();
        prop_assert_eq!(resolved1.announcement.world_id, world_pub);
        prop_assert_eq!(resolved1.announcement.seq, t1_us);
        prop_assert_eq!(resolved1.announcement.expires_at, t1_sec + lifetime_seconds);

        // Wrong queried key, expired clock, or tampered signature all fail resolve.
        prop_assert!(resolve(&other_pub, &payload1, t1_sec).is_err());
        prop_assert!(resolve(&world_pub, &payload1, t1_sec + lifetime_seconds).is_err());
        let mut tampered = payload1;
        tampered[flip_idx] ^= 0x01;
        prop_assert!(resolve(&world_pub, &tampered, t1_sec).is_err());

        // Second publish strictly advances seq even when t2_sec <= t1_sec.
        let t2_us = t2_sec * 1_000_000;
        let item2 = publisher.publish(&ann, t2_us).unwrap();
        prop_assert!(item2.timestamp_us > item1.timestamp_us);
        prop_assert_eq!(item2.timestamp_us, t2_us.max(t1_us + 1));
    }
}
