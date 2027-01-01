#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::announcement_pkarr` (#10706, #6287).
//!
//! Covers:
//! - `z32_encode` alphabet membership and exact bit-length accounting
//! - `dns_packet_len`, `max_signed_announcement_bytes`, `dns_packet` framing, and `announcement_records`
//! - `txt_packet`, `txt_packet_multi`, and `txt_records` round-trips and label validation
//! - `bep44_signable` bencoding format and `PkarrItem` relay payload round-trip + signature tamper resistance
//! - `Publisher` lifetime bounds, heartbeat cadence, monotonic `seq`, `resolve` round-trip, and refusal rules

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, MAX_LIFETIME_SECONDS, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, RECORD_LABEL,
    announcement_records, bep44_signable, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, resolve, txt_packet, txt_packet_multi, txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn sample_announcement(world_key: [u8; 32], node_id: [u8; 32], name: String) -> Announcement {
    Announcement {
        world_id: world_key,
        name,
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 0,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn z32_encode_alphabet_and_length_invariants(bytes in prop::collection::vec(any::<u8>(), 0..=128)) {
        let encoded = z32_encode(&bytes);
        let expected_len = if bytes.is_empty() {
            0
        } else {
            (bytes.len() * 8).div_ceil(5)
        };
        prop_assert_eq!(encoded.len(), expected_len);
        prop_assert!(encoded.chars().all(|c| Z32_CHARS.contains(c)));
    }

    #[test]
    fn z32_encode_32_byte_key_is_always_52_chars(key in any::<[u8; 32]>()) {
        let encoded = z32_encode(&key);
        prop_assert_eq!(encoded.len(), 52);
        prop_assert!(encoded.chars().all(|c| Z32_CHARS.contains(c)));
    }

    #[test]
    fn dns_packet_roundtrip_and_length_budget(
        key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=915),
    ) {
        let max_bytes = max_signed_announcement_bytes();
        prop_assert_eq!(max_bytes, 915);
        prop_assert!(dns_packet_len(max_bytes) <= MAX_DNS_PACKET_BYTES);
        prop_assert!(dns_packet_len(max_bytes + 1) > MAX_DNS_PACKET_BYTES);

        let pkt = dns_packet(&key, &payload).unwrap();
        prop_assert_eq!(pkt.len(), dns_packet_len(payload.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let extracted = announcement_records(&pkt, &key).unwrap();
        prop_assert_eq!(extracted, vec![payload]);
    }

    #[test]
    fn dns_packet_rejects_empty_and_oversized_payloads(
        key in any::<[u8; 32]>(),
        extra in 1_usize..=128,
    ) {
        prop_assert!(dns_packet(&key, &[]).is_err());
        let oversized = vec![0x42_u8; max_signed_announcement_bytes() + extra];
        prop_assert!(dns_packet(&key, &oversized).is_err());
    }

    #[test]
    fn txt_packet_and_multi_roundtrip_and_label_validation(
        key in any::<[u8; 32]>(),
        label_a in "[a-z0-9_-]{1,16}",
        label_b in "[a-z0-9_-]{1,16}",
        rec_a in prop::collection::vec(any::<u8>(), 1..=120),
        rec_b in prop::collection::vec(any::<u8>(), 1..=120),
    ) {
        let pkt = txt_packet(&key, &label_a, &[rec_a.as_slice()]).unwrap();
        let found = txt_records(&pkt, &key, &label_a.to_ascii_uppercase()).unwrap();
        prop_assert_eq!(found, vec![rec_a.clone()]);

        prop_assert!(txt_packet(&key, "", &[rec_a.as_slice()]).is_err());
        prop_assert!(txt_packet(&key, "UPPER", &[rec_a.as_slice()]).is_err());
        prop_assert!(txt_packet(&key, "bad.label", &[rec_a.as_slice()]).is_err());

        if label_a != label_b {
            let multi = txt_packet_multi(
                &key,
                &[
                    (label_a.as_str(), rec_a.as_slice()),
                    (label_b.as_str(), rec_b.as_slice()),
                ],
            )
            .unwrap();
            prop_assert_eq!(txt_records(&multi, &key, &label_a).unwrap(), vec![rec_a]);
            prop_assert_eq!(txt_records(&multi, &key, &label_b).unwrap(), vec![rec_b]);
        }
    }

    #[test]
    fn bep44_signable_and_pkarr_item_relay_roundtrip_and_tamper_rejection(
        secret in any::<[u8; 32]>(),
        other_secret in any::<[u8; 32]>(),
        ts_us in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..=300),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let pub_bytes = key.verifying_key().to_bytes();
        let pkt = dns_packet(&pub_bytes, &payload).unwrap();

        let signable = bep44_signable(ts_us, &pkt);
        let expected_prefix = format!("3:seqi{ts_us}e1:v{}:", pkt.len());
        prop_assert!(signable.starts_with(expected_prefix.as_bytes()));
        prop_assert!(signable.ends_with(&pkt));

        let item = PkarrItem::sign_packet(&key, ts_us, pkt).unwrap();
        item.verify(&pub_bytes).unwrap();

        let relay = item.to_relay_payload();
        let parsed = PkarrItem::from_relay_payload(&relay).unwrap();
        prop_assert_eq!(&parsed, &item);
        parsed.verify(&pub_bytes).unwrap();

        // Flip a signature byte -> verification must fail.
        let mut tampered_sig = relay.clone();
        tampered_sig[0] ^= 0x01;
        let parsed_tampered = PkarrItem::from_relay_payload(&tampered_sig).unwrap();
        prop_assert!(parsed_tampered.verify(&pub_bytes).is_err());

        // Different key -> verification must fail.
        let other_pub = SigningKey::from_bytes(&other_secret).verifying_key().to_bytes();
        if other_pub != pub_bytes {
            prop_assert!(parsed.verify(&other_pub).is_err());
        }

        // Truncated header payload must fail.
        prop_assert!(PkarrItem::from_relay_payload(&relay[..72]).is_err());
    }

    #[test]
    fn publisher_monotonic_seq_heartbeat_and_resolve_roundtrip(
        secret in any::<[u8; 32]>(),
        endpoint_node in any::<[u8; 32]>(),
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        ts_list in prop::collection::vec(1_000_000_000_000_000_u64..2_000_000_000_000_000_u64, 1..=5),
        name in "[a-zA-Z0-9_-]{1,24}",
    ) {
        let key = SigningKey::from_bytes(&secret);
        let world_key = key.verifying_key().to_bytes();
        prop_assume!(endpoint_node != world_key);

        // Lifetime boundary checks.
        prop_assert!(Publisher::new(SigningKey::from_bytes(&secret), 0).is_err());
        prop_assert!(
            Publisher::new(SigningKey::from_bytes(&secret), MAX_LIFETIME_SECONDS + 1).is_err()
        );

        let mut publisher = Publisher::new(SigningKey::from_bytes(&secret), lifetime).unwrap();
        let expected_hb = (lifetime.min(DHT_RETENTION_SECONDS) / 2).max(1);
        prop_assert_eq!(publisher.heartbeat_seconds(), expected_hb);
        prop_assert!(publisher.next_heartbeat_at().is_none());
        prop_assert!(publisher.due(0));

        // Reject endpoint == world_key.
        let bad_endpoint = sample_announcement(world_key, world_key, name.clone());
        prop_assert!(publisher.publish(&bad_endpoint, ts_list[0]).is_err());

        let fields = sample_announcement(world_key, endpoint_node, name);
        let mut prev_seq: Option<u64> = None;

        for now_us in ts_list {
            let item = publisher.publish(&fields, now_us).unwrap();
            if let Some(prev) = prev_seq {
                prop_assert!(item.timestamp_us > prev);
            }
            prev_seq = Some(item.timestamp_us);

            let now_s = now_us / 1_000_000;
            let expected_next = now_s + expected_hb;
            prop_assert_eq!(publisher.next_heartbeat_at(), Some(expected_next));
            prop_assert!(!publisher.due(expected_next - 1));
            prop_assert!(publisher.due(expected_next));

            let relay = item.to_relay_payload();
            let resolved = resolve(&world_key, &relay, now_s).unwrap();
            prop_assert_eq!(resolved.announcement.world_id, world_key);
            prop_assert_eq!(resolved.announcement.seq, item.timestamp_us);
            prop_assert_eq!(resolved.announcement.issued_at, now_s);
            prop_assert_eq!(resolved.announcement.expires_at, now_s + lifetime);

            // Expired at expires_at + 1 must fail.
            prop_assert!(resolve(&world_key, &relay, now_s + lifetime + 1).is_err());

            // Announcement record label presence check.
            let recs = txt_records(&item.dns_packet, &world_key, RECORD_LABEL).unwrap();
            prop_assert_eq!(recs.len(), 1);
        }
    }
}
