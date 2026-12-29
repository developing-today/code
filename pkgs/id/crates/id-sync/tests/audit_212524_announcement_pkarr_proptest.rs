#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, MAX_LIFETIME_SECONDS, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher,
    RECORD_LABEL, announcement_records, bep44_signable, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, resolve, txt_packet, txt_packet_multi, txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &[u8] = b"ybndrfg8ejkmcpqxot1uwisza345h769";

fn make_announcement(world_key: [u8; 32], node_key: [u8; 32]) -> Announcement {
    Announcement {
        world_id: world_key,
        name: "harbor".to_owned(),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn z32_encode_length_and_alphabet_invariants(
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
        key in any::<[u8; 32]>(),
    ) {
        let encoded = z32_encode(&bytes);
        prop_assert_eq!(encoded.len(), (bytes.len() * 8).div_ceil(5));
        prop_assert!(encoded.bytes().all(|b| Z32_CHARS.contains(&b)));
        prop_assert_eq!(z32_encode(&key).len(), 52);
    }

    #[test]
    fn dns_packet_and_txt_records_roundtrip_and_length_exact(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=max_signed_announcement_bytes()),
    ) {
        let pkt = dns_packet(&world_key, &payload).unwrap();
        prop_assert_eq!(pkt.len(), dns_packet_len(payload.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let recovered = announcement_records(&pkt, &world_key).unwrap();
        prop_assert_eq!(recovered, vec![payload.clone()]);

        let via_txt = txt_packet(&world_key, RECORD_LABEL, &[payload.as_slice()]).unwrap();
        prop_assert_eq!(via_txt, pkt);
    }

    #[test]
    fn dns_packet_rejects_empty_and_oversized(
        world_key in any::<[u8; 32]>(),
        extra in 1usize..=64,
    ) {
        prop_assert!(dns_packet(&world_key, &[]).is_err());
        let oversized = vec![0x5a_u8; max_signed_announcement_bytes() + extra];
        prop_assert!(dns_packet(&world_key, &oversized).is_err());
    }

    #[test]
    fn txt_packet_multi_roundtrips_distinct_labels_and_isolates_queries(
        key in any::<[u8; 32]>(),
        other_key in any::<[u8; 32]>(),
        label_a in "[a-z][a-z0-9_-]{0,12}",
        label_b in "[a-z][a-z0-9_-]{0,12}",
        body_a in prop::collection::vec(any::<u8>(), 1..=200),
        body_b in prop::collection::vec(any::<u8>(), 1..=200),
    ) {
        prop_assume!(label_a != label_b);
        let pkt = txt_packet_multi(
            &key,
            &[
                (label_a.as_str(), body_a.as_slice()),
                (label_b.as_str(), body_b.as_slice()),
            ],
        )
        .unwrap();
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        prop_assert_eq!(txt_records(&pkt, &key, &label_a).unwrap(), vec![body_a.clone()]);
        prop_assert_eq!(txt_records(&pkt, &key, &label_b).unwrap(), vec![body_b]);
        prop_assert_eq!(
            txt_records(&pkt, &key, &label_a.to_ascii_uppercase()).unwrap(),
            vec![body_a]
        );
        if other_key != key {
            prop_assert!(txt_records(&pkt, &other_key, &label_a).unwrap().is_empty());
        }
    }

    #[test]
    fn txt_packet_rejects_invalid_labels(
        key in any::<[u8; 32]>(),
        bad_label in prop_oneof![
            Just(String::new()),
            Just("_IDA".to_owned()),
            Just("a.b".to_owned()),
            Just("bad label".to_owned()),
            Just("x".repeat(64)),
        ],
    ) {
        prop_assert!(txt_packet(&key, &bad_label, &[b"x".as_slice()]).is_err());
        prop_assert!(txt_packet_multi(&key, &[(bad_label.as_str(), b"x".as_slice())]).is_err());
    }

    #[test]
    fn pkarr_item_relay_payload_roundtrip_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        ts_us in 1_000_000u64..=10_000_000_000_000_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..=256),
        flip_idx in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        let pkt = dns_packet(&world_key, &payload).unwrap();
        let item = PkarrItem::sign_packet(&key, ts_us, pkt).unwrap();

        let signable = bep44_signable(ts_us, &item.dns_packet);
        prop_assert!(signable.ends_with(&item.dns_packet));

        let wire = item.to_relay_payload();
        let parsed = PkarrItem::from_relay_payload(&wire).unwrap();
        prop_assert_eq!(&parsed, &item);
        prop_assert!(parsed.verify(&world_key).is_ok());

        let mut tampered = wire;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= flip_mask;
        let verified_tampered = PkarrItem::from_relay_payload(&tampered)
            .and_then(|t| t.verify(&world_key));
        prop_assert!(verified_tampered.is_err());
    }

    #[test]
    fn publisher_monotonic_seq_heartbeat_and_resolve_roundtrip(
        seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        t1_sec in 1_000_000_000u64..=2_000_000_000u64,
        step_back_us in 0u64..=5_000_000u64,
        offset_sec in 0u64..10_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        prop_assume!(world_key != node_key);

        prop_assert!(DEFAULT_LIFETIME_SECONDS <= MAX_LIFETIME_SECONDS);
        prop_assert!(Publisher::new(key.clone(), 0).is_err());
        prop_assert!(Publisher::new(key.clone(), MAX_LIFETIME_SECONDS + 1).is_err());

        let mut publisher = Publisher::new(key, lifetime).unwrap();
        let expected_hb = (lifetime.min(DHT_RETENTION_SECONDS) / 2).max(1);
        prop_assert_eq!(publisher.heartbeat_seconds(), expected_hb);
        prop_assert!(publisher.due(t1_sec));
        prop_assert_eq!(publisher.next_heartbeat_at(), None);

        let fields = make_announcement(world_key, node_key);
        let t1_us = t1_sec * 1_000_000;
        let item1 = publisher.publish(&fields, t1_us).unwrap();
        prop_assert_eq!(item1.timestamp_us, t1_us);
        prop_assert_eq!(publisher.next_heartbeat_at(), Some(t1_sec + expected_hb));
        prop_assert!(!publisher.due(t1_sec + expected_hb - 1));
        prop_assert!(publisher.due(t1_sec + expected_hb));

        let payload1 = item1.to_relay_payload();
        let valid_now = t1_sec + (offset_sec % lifetime);
        let resolved = resolve(&world_key, &payload1, valid_now).unwrap();
        prop_assert_eq!(resolved.announcement.world_id, world_key);
        prop_assert_eq!(resolved.announcement.seq, item1.timestamp_us);
        prop_assert!(resolve(&world_key, &payload1, t1_sec + lifetime).is_err());

        let t2_us = t1_us.saturating_sub(step_back_us);
        let item2 = publisher.publish(&fields, t2_us).unwrap();
        prop_assert!(item2.timestamp_us > item1.timestamp_us);
    }
}
