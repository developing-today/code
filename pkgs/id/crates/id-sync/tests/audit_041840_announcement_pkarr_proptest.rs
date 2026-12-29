//! Property-based audit tests for [`id_sync::announcement_pkarr`].
//!
//! Covers z-base-32 encoding invariants, `dns_packet` / `txt_packet` /
//! `txt_packet_multi` round-trips and label/size boundaries, `PkarrItem` relay
//! payload and `resolve` verification error paths, and `Publisher` monotonic
//! timestamp advancement and heartbeat scheduling.
//!
//! Refs #10706.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, announcement_records,
    dns_packet, dns_packet_len, max_signed_announcement_bytes, resolve, txt_packet,
    txt_packet_multi, txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_ALPHABET: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn make_announcement(
    world_sk: &SigningKey,
    node_id: [u8; 32],
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> Announcement {
    Announcement {
        world_id: world_sk.verifying_key().to_bytes(),
        name: String::from("harbor"),
        description: String::from("pkarr audit world"),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec![String::from("sync")],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_z32_encode_and_dns_packet_boundaries(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=300),
    ) {
        let encoded = z32_encode(&world_key);
        prop_assert_eq!(encoded.len(), 52);
        prop_assert!(encoded.chars().all(|c| Z32_ALPHABET.contains(c)));
        prop_assert_eq!(encoded, z32_encode(&world_key));

        prop_assert!(dns_packet(&world_key, &[]).is_err());

        let pkt = dns_packet(&world_key, &payload);
        prop_assert!(pkt.is_ok());
        if let Ok(bytes) = pkt {
            prop_assert_eq!(bytes.len(), dns_packet_len(payload.len()));
            prop_assert!(bytes.len() <= MAX_DNS_PACKET_BYTES);
            let recs = announcement_records(&bytes, &world_key);
            prop_assert!(recs.is_ok());
            if let Ok(recs) = recs {
                prop_assert_eq!(recs, vec![payload]);
            }
        }

        let max_bytes = max_signed_announcement_bytes();
        let exact_max = vec![0x5Au8; max_bytes];
        prop_assert!(dns_packet(&world_key, &exact_max).is_ok());
        let over_max = vec![0x5Au8; max_bytes.saturating_add(1)];
        prop_assert!(dns_packet(&world_key, &over_max).is_err());
    }

    #[test]
    fn prop_txt_packet_multi_round_trip_and_label_validation(
        key in any::<[u8; 32]>(),
        body_a in prop::collection::vec(any::<u8>(), 1..=64),
        body_b in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let single = txt_packet(&key, "_ida", &[body_a.as_slice(), body_b.as_slice()]);
        prop_assert!(single.is_ok());
        if let Ok(bytes) = single {
            let found = txt_records(&bytes, &key, "_IDA");
            prop_assert!(found.is_ok());
            if let Ok(recs) = found {
                prop_assert_eq!(recs, vec![body_a.clone(), body_b.clone()]);
            }
        }

        let multi = txt_packet_multi(
            &key,
            &[("_ida", body_a.as_slice()), ("_idf", body_b.as_slice())],
        );
        prop_assert!(multi.is_ok());
        if let Ok(bytes) = multi {
            if let Ok(recs_a) = txt_records(&bytes, &key, "_ida") {
                prop_assert_eq!(recs_a, vec![body_a]);
            }
            if let Ok(recs_b) = txt_records(&bytes, &key, "_idf") {
                prop_assert_eq!(recs_b, vec![body_b]);
            }
            if let Ok(recs_none) = txt_records(&bytes, &key, "_other") {
                prop_assert!(recs_none.is_empty());
            }
        }

        prop_assert!(txt_packet(&key, "", &[b"x"]).is_err());
        prop_assert!(txt_packet(&key, "UPPER", &[b"x"]).is_err());
        prop_assert!(txt_packet(&key, "bad.label", &[b"x"]).is_err());
        prop_assert!(txt_packet(&key, "_ida", &[&[]]).is_err());
    }

    #[test]
    fn prop_pkarr_item_relay_payload_and_resolve_round_trip(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_900_000_000u64,
        lifetime in 60u64..=MAX_LIFETIME_SECONDS,
        seq_offset in 0u64..=1_000_000u64,
    ) {
        prop_assume!(world_seed != other_seed);
        let world_sk = SigningKey::from_bytes(&world_seed);
        let other_sk = SigningKey::from_bytes(&other_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let other_vk = other_sk.verifying_key().to_bytes();
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        prop_assume!(node_id != world_vk);

        let seq = issued_at.saturating_mul(1_000_000).saturating_add(seq_offset);
        let expires_at = issued_at.saturating_add(lifetime);
        let ann = make_announcement(&world_sk, node_id, issued_at, expires_at, seq);
        let signed = SignedAnnouncement::sign(&world_sk, ann);
        prop_assert!(signed.is_ok());
        let signed = match signed {
            Ok(s) => s,
            Err(_) => return Ok(()),
        };

        let item = PkarrItem::sign(&world_sk, &signed);
        prop_assert!(item.is_ok());
        let item = match item {
            Ok(i) => i,
            Err(_) => return Ok(()),
        };
        prop_assert!(item.verify(&world_vk).is_ok());
        prop_assert!(item.verify(&other_vk).is_err());

        let payload = item.to_relay_payload();
        let decoded = PkarrItem::from_relay_payload(&payload);
        prop_assert!(decoded.is_ok());
        if let Ok(decoded_item) = decoded {
            prop_assert_eq!(decoded_item, item);
        }

        let resolved = resolve(&world_vk, &payload, issued_at);
        prop_assert!(resolved.is_ok());
        if let Ok(res_ann) = resolved {
            prop_assert_eq!(res_ann.announcement.seq, seq);
            prop_assert_eq!(res_ann.announcement.world_id, world_vk);
        }

        // Expired timestamp is rejected.
        prop_assert!(resolve(&world_vk, &payload, expires_at.saturating_add(1)).is_err());
        // Wrong queried key is rejected.
        prop_assert!(resolve(&other_vk, &payload, issued_at).is_err());
        // Mutated signature byte is rejected.
        let mut tampered = payload;
        if let Some(first) = tampered.first_mut() {
            *first ^= 0x01;
        }
        prop_assert!(resolve(&world_vk, &tampered, issued_at).is_err());
        // Short header is rejected.
        prop_assert!(PkarrItem::from_relay_payload(&[0u8; 72]).is_err());
    }

    #[test]
    fn prop_publisher_lifecycle_monotonic_seq_and_heartbeat_bounds(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        now_s in 1_700_000_000u64..=1_900_000_000u64,
        regress_us in 0u64..=5_000_000u64,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        prop_assume!(node_id != world_vk);

        prop_assert!(Publisher::new(world_sk.clone(), 0).is_err());
        prop_assert!(
            Publisher::new(world_sk.clone(), MAX_LIFETIME_SECONDS.saturating_add(1)).is_err()
        );

        let publisher = Publisher::new(world_sk.clone(), lifetime);
        prop_assert!(publisher.is_ok());
        let mut publisher = match publisher {
            Ok(p) => p,
            Err(_) => return Ok(()),
        };

        let expected_hb = (lifetime.min(DHT_RETENTION_SECONDS) / 2).max(1);
        prop_assert_eq!(publisher.heartbeat_seconds(), expected_hb);
        prop_assert!(publisher.due(now_s));
        prop_assert_eq!(publisher.next_heartbeat_at(), None);

        let now_us = now_s.saturating_mul(1_000_000);
        let fields = make_announcement(&world_sk, node_id, 0, 0, 0);
        let first = publisher.publish(&fields, now_us);
        prop_assert!(first.is_ok());
        let first = match first {
            Ok(i) => i,
            Err(_) => return Ok(()),
        };
        prop_assert_eq!(first.timestamp_us, now_us);
        prop_assert_eq!(publisher.next_heartbeat_at(), Some(now_s.saturating_add(expected_hb)));
        prop_assert!(!publisher.due(now_s));
        prop_assert!(publisher.due(now_s.saturating_add(expected_hb)));

        // Even when clock regresses, timestamp_us strictly advances by at least 1.
        let earlier_us = now_us.saturating_sub(regress_us);
        let second = publisher.publish(&fields, earlier_us);
        prop_assert!(second.is_ok());
        if let Ok(second_item) = second {
            prop_assert!(second_item.timestamp_us > first.timestamp_us);
        }

        // Endpoint using world key itself is rejected.
        let bad_fields = make_announcement(&world_sk, world_vk, 0, 0, 0);
        prop_assert!(publisher.publish(&bad_fields, now_us.saturating_add(10)).is_err());
    }
}
