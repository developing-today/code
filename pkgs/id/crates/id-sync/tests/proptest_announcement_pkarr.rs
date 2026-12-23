#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, announcement_records,
    bep44_signable, dns_packet, dns_packet_len, max_signed_announcement_bytes, resolve,
    txt_packet, txt_packet_multi, txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn sample_announcement(world_id: [u8; 32], content_hash: [u8; 32]) -> Announcement {
    Announcement {
        world_id,
        name: "Prop World".to_owned(),
        description: "Deterministic proptest announcement".to_owned(),
        subject: Subject::Program { content_hash },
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
    #[test]
    fn z32_encode_alphabet_and_length_invariants(
        bytes in prop::collection::vec(any::<u8>(), 0..=128),
        key in any::<[u8; 32]>(),
    ) {
        let encoded = z32_encode(&bytes);
        prop_assert_eq!(encoded.len(), (bytes.len() * 8).div_ceil(5));
        prop_assert!(encoded.chars().all(|c| Z32_CHARS.contains(c)));

        let key_encoded = z32_encode(&key);
        prop_assert_eq!(key_encoded.len(), 52);
        prop_assert!(key_encoded.chars().all(|c| Z32_CHARS.contains(c)));
    }

    #[test]
    fn dns_packet_len_exact_and_roundtrip_within_budget(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=max_signed_announcement_bytes()),
    ) {
        let expected_len = dns_packet_len(payload.len());
        prop_assert!(expected_len <= MAX_DNS_PACKET_BYTES);

        let pkt = dns_packet(&world_key, &payload).unwrap();
        prop_assert_eq!(pkt.len(), expected_len);
        let decoded = announcement_records(&pkt, &world_key).unwrap();
        prop_assert_eq!(decoded, vec![payload]);

        // Empty and over-budget payloads are rejected.
        prop_assert!(dns_packet(&world_key, &[]).is_err());
        let too_big = vec![0xABu8; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&world_key, &too_big).is_err());
    }

    #[test]
    fn txt_packet_and_multi_roundtrip_and_label_validation(
        key in any::<[u8; 32]>(),
        label_a in "[a-z0-9_-]{1,12}",
        label_b in "[a-z0-9_-]{1,12}",
        r1 in prop::collection::vec(any::<u8>(), 1..=120),
        r2 in prop::collection::vec(any::<u8>(), 1..=120),
    ) {
        let pkt = txt_packet(&key, &label_a, &[r1.as_slice(), r2.as_slice()]).unwrap();
        let fetched = txt_records(&pkt, &key, &label_a.to_ascii_uppercase()).unwrap();
        prop_assert_eq!(fetched, vec![r1.clone(), r2.clone()]);

        let multi = txt_packet_multi(
            &key,
            &[(label_a.as_str(), r1.as_slice()), (label_b.as_str(), r2.as_slice())],
        )
        .unwrap();
        let got_a = txt_records(&multi, &key, &label_a).unwrap();
        if label_a == label_b {
            prop_assert_eq!(got_a, vec![r1, r2]);
        } else {
            prop_assert_eq!(got_a, vec![r1]);
            prop_assert_eq!(txt_records(&multi, &key, &label_b).unwrap(), vec![r2]);
        }

        // Invalid labels must be rejected.
        prop_assert!(txt_packet(&key, "", &[b"x".as_slice()]).is_err());
        prop_assert!(txt_packet(&key, "UPPER", &[b"x".as_slice()]).is_err());
        prop_assert!(txt_packet(&key, "has.dot", &[b"x".as_slice()]).is_err());
    }

    #[test]
    fn bep44_signable_exact_bencode_format(
        timestamp_us in any::<u64>(),
        dns in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let mut expected = format!("3:seqi{timestamp_us}e1:v{}:", dns.len()).into_bytes();
        expected.extend_from_slice(&dns);
        prop_assert_eq!(bep44_signable(timestamp_us, &dns), expected);
    }

    #[test]
    fn pkarr_item_relay_payload_roundtrip_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        timestamp_us in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..=200),
        flip_idx in 0usize..512,
    ) {
        prop_assume!(seed != other_seed);
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        let other_key = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();

        let pkt = dns_packet(&world_key, &payload).unwrap();
        let item = PkarrItem::sign_packet(&key, timestamp_us, pkt).unwrap();
        prop_assert!(item.verify(&world_key).is_ok());
        prop_assert!(item.verify(&other_key).is_err());

        let wire = item.to_relay_payload();
        let parsed = PkarrItem::from_relay_payload(&wire).unwrap();
        prop_assert_eq!(parsed, item);

        let mut tampered = wire.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        if let Ok(tampered_item) = PkarrItem::from_relay_payload(&tampered) {
            prop_assert!(tampered_item.verify(&world_key).is_err());
        }
    }

    #[test]
    fn publisher_monotonic_seq_heartbeat_and_resolve_roundtrip(
        seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        t1_sec in 1_000_000u64..10_000_000_000,
        delta_us in -5_000_000i64..=5_000_000i64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, lifetime).unwrap();

        let expected_hb = (lifetime.min(DHT_RETENTION_SECONDS) / 2).max(1);
        prop_assert_eq!(publisher.heartbeat_seconds(), expected_hb);
        prop_assert!(publisher.due(t1_sec));
        prop_assert_eq!(publisher.next_heartbeat_at(), None);

        let fields = sample_announcement(world_key, content_hash);
        let t1_us = t1_sec * 1_000_000;
        let item1 = publisher.publish(&fields, t1_us).unwrap();
        prop_assert_eq!(item1.timestamp_us, t1_us);
        prop_assert_eq!(publisher.next_heartbeat_at(), Some(t1_sec + expected_hb));
        prop_assert!(!publisher.due(t1_sec + expected_hb - 1));
        prop_assert!(publisher.due(t1_sec + expected_hb));

        let wire1 = item1.to_relay_payload();
        let resolved1 = resolve(&world_key, &wire1, t1_sec).unwrap();
        prop_assert_eq!(resolved1.announcement.seq, t1_us);
        prop_assert_eq!(resolved1.announcement.issued_at, t1_sec);
        prop_assert_eq!(resolved1.announcement.expires_at, t1_sec + lifetime);
        prop_assert!(resolve(&world_key, &wire1, t1_sec + lifetime + 1).is_err());

        // Second publish with possibly regressed or equal clock still strictly advances timestamp_us.
        let t2_us = if delta_us >= 0 {
            t1_us.saturating_add(delta_us.unsigned_abs())
        } else {
            t1_us.saturating_sub(delta_us.unsigned_abs())
        };
        let item2 = publisher.publish(&fields, t2_us).unwrap();
        prop_assert!(item2.timestamp_us > item1.timestamp_us);
        prop_assert_eq!(item2.timestamp_us, t2_us.max(t1_us + 1));
    }

    #[test]
    fn publisher_rejects_invalid_lifetime_mismatched_world_or_self_endpoint(
        seed in any::<[u8; 32]>(),
        other_world in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        prop_assume!(other_world != world_key);

        prop_assert!(Publisher::new(key.clone(), 0).is_err());
        prop_assert!(Publisher::new(key.clone(), MAX_LIFETIME_SECONDS + 1).is_err());

        let mut publisher = Publisher::new(key, 600).unwrap();
        let wrong_world = sample_announcement(other_world, [1u8; 32]);
        prop_assert!(publisher.publish(&wrong_world, 10_000_000).is_err());

        let mut self_endpoint = sample_announcement(world_key, [2u8; 32]);
        self_endpoint.subject = Subject::Endpoint {
            node_id: world_key,
            relay: None,
        };
        prop_assert!(publisher.publish(&self_endpoint, 10_000_000).is_err());
    }
}
