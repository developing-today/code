//! Property-based tests for `id_sync::announcement_pkarr`.
//!
//! Covers z-base-32 encoding invariants, DNS packet sizing and round-trips,
//! generic TXT record framing/isolation, `PkarrItem` relay-payload round-trip
//! and signature verification, `resolve`, and `Publisher` lifetime/heartbeat
//! scheduling.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, announcement_records, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, resolve, txt_packet, txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_ALPHABET: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn distinct_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    seed[0] = seed[0].wrapping_add(bump);
    seed
}

fn make_fields(
    world_sk: &SigningKey,
    node_id: [u8; 32],
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> Announcement {
    Announcement {
        world_id: world_sk.verifying_key().to_bytes(),
        name: String::from("harbor"),
        description: String::from("pkarr test world"),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec![String::from("calm")],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn prop_z32_encode_deterministic_length_and_alphabet(key in any::<[u8; 32]>()) {
        let enc1 = z32_encode(&key);
        let enc2 = z32_encode(&key);
        prop_assert_eq!(&enc1, &enc2);
        prop_assert_eq!(enc1.len(), 52);
        prop_assert!(enc1.chars().all(|c| Z32_ALPHABET.contains(c)));
    }

    #[test]
    fn prop_dns_packet_len_and_announcement_records_round_trip(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=256),
    ) {
        let pkt = dns_packet(&world_key, &payload);
        prop_assert!(pkt.is_ok());
        if let Ok(bytes) = pkt {
            prop_assert_eq!(bytes.len(), dns_packet_len(payload.len()));
            prop_assert!(bytes.len() <= MAX_DNS_PACKET_BYTES);
            let records = announcement_records(&bytes, &world_key);
            prop_assert!(records.is_ok());
            if let Ok(recs) = records {
                prop_assert_eq!(recs, vec![payload]);
            }
        }

        let oversized = vec![0u8; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&world_key, &oversized).is_err());
    }

    #[test]
    fn prop_txt_packet_and_txt_records_round_trip(
        key in any::<[u8; 32]>(),
        r1 in prop::collection::vec(any::<u8>(), 1..=64),
        r2 in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let pkt = txt_packet(&key, "_ida", &[r1.as_slice(), r2.as_slice()]);
        prop_assert!(pkt.is_ok());
        if let Ok(bytes) = pkt {
            let found = txt_records(&bytes, &key, "_ida");
            prop_assert!(found.is_ok());
            if let Ok(recs) = found {
                prop_assert_eq!(recs, vec![r1, r2]);
            }
            let other_label = txt_records(&bytes, &key, "_idf");
            prop_assert!(other_label.is_ok());
            if let Ok(recs) = other_label {
                prop_assert!(recs.is_empty());
            }
        }
    }

    #[test]
    fn prop_pkarr_item_relay_payload_round_trip_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        seq in 1u64..=100_000u64,
        flip_idx in 0usize..64usize,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let other_sk = SigningKey::from_bytes(&distinct_seed(seed, 1));
        prop_assume!(sk.verifying_key() != other_sk.verifying_key());

        let world_key = sk.verifying_key().to_bytes();
        let other_key = other_sk.verifying_key().to_bytes();
        let fields = make_fields(&sk, node_id, issued_at, issued_at + 3_600, seq);
        let signed = SignedAnnouncement::sign(&sk, fields);
        prop_assert!(signed.is_ok());
        if let Ok(s) = signed {
            let item = PkarrItem::sign(&sk, &s);
            prop_assert!(item.is_ok());
            if let Ok(it) = item {
                prop_assert!(it.verify(&world_key).is_ok());
                prop_assert!(it.verify(&other_key).is_err());

                let wire = it.to_relay_payload();
                let decoded = PkarrItem::from_relay_payload(&wire);
                prop_assert!(decoded.is_ok());
                if let Ok(dec) = decoded {
                    prop_assert_eq!(dec, it);
                }

                let resolved = resolve(&world_key, &wire, issued_at + 10);
                prop_assert!(resolved.is_ok());
                if let Ok(res) = resolved {
                    prop_assert_eq!(res, s);
                }

                let mut tampered = wire;
                tampered[flip_idx] ^= 0x01;
                prop_assert!(resolve(&world_key, &tampered, issued_at + 10).is_err());
            }
        }

        // Truncated relay payload (< 72 bytes) is always rejected.
        prop_assert!(PkarrItem::from_relay_payload(&[0u8; 71]).is_err());
    }

    #[test]
    fn prop_publisher_lifecycle_heartbeat_and_resolve(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        lifetime in 60u64..=MAX_LIFETIME_SECONDS,
        now_s in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let sk_zero = SigningKey::from_bytes(&seed);
        prop_assert!(Publisher::new(sk_zero, 0).is_err());
        let sk_over = SigningKey::from_bytes(&seed);
        prop_assert!(Publisher::new(sk_over, MAX_LIFETIME_SECONDS + 1).is_err());

        let sk = SigningKey::from_bytes(&seed);
        let world_key = sk.verifying_key().to_bytes();
        let fields = make_fields(&sk, node_id, 0, 1, 0);
        let publisher = Publisher::new(sk, lifetime);
        prop_assert!(publisher.is_ok());
        if let Ok(mut p) = publisher {
            prop_assert!(p.heartbeat_seconds() > 0);
            prop_assert!(p.due(now_s));
            prop_assert_eq!(p.next_heartbeat_at(), None);

            let item = p.publish(&fields, now_s * 1_000_000);
            prop_assert!(item.is_ok());
            if let Ok(it) = item {
                let next = p.next_heartbeat_at();
                prop_assert!(next.is_some());
                if let Some(next_at) = next {
                    prop_assert!(!p.due(now_s));
                    prop_assert!(p.due(next_at));
                }
                let wire = it.to_relay_payload();
                let resolved = resolve(&world_key, &wire, now_s + 1);
                prop_assert!(resolved.is_ok());
                if let Ok(signed) = resolved {
                    prop_assert_eq!(signed.announcement.seq, it.timestamp_us);
                }
            }
        }
    }
}
