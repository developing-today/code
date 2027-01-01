//! Property-based tests for `id_sync::announcement_pkarr` (Crate Audit 1A).
//!
//! Verifies z-base-32 alphabet and length invariants, DNS packet budget and
//! TXT record round-trips, `Publisher` lifetime/heartbeat/monotonicity rules,
//! and `PkarrItem` relay payload round-trips and tamper/expiry rejection.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, MAX_LIFETIME_SECONDS, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher,
    announcement_records, bep44_signable, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, resolve, z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn make_announcement(world_id: [u8; 32], node_id: [u8; 32]) -> Announcement {
    Announcement {
        world_id,
        name: "Beacon".to_owned(),
        description: "pkarr audit".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["pkarr".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 0,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn z32_encode_alphabet_and_length_invariants(
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
        key in prop::array::uniform32(any::<u8>()),
    ) {
        let encoded = z32_encode(&bytes);
        let expected_len = bytes.len().saturating_mul(8).div_ceil(5);
        prop_assert_eq!(encoded.len(), expected_len);
        for ch in encoded.chars() {
            prop_assert!(Z32_CHARS.contains(ch));
        }

        let key_encoded = z32_encode(&key);
        prop_assert_eq!(key_encoded.len(), 52);
    }

    #[test]
    fn dns_packet_budget_and_roundtrip_invariants(
        world_key in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..=max_signed_announcement_bytes()),
    ) {
        let max_bytes = max_signed_announcement_bytes();
        prop_assert!(dns_packet_len(max_bytes) <= MAX_DNS_PACKET_BYTES);
        prop_assert!(dns_packet_len(max_bytes.saturating_add(1)) > MAX_DNS_PACKET_BYTES);

        prop_assert!(dns_packet(&world_key, &[]).is_err());
        let oversized = vec![0_u8; max_bytes.saturating_add(1)];
        prop_assert!(dns_packet(&world_key, &oversized).is_err());

        let packet = dns_packet(&world_key, &payload)
            .map_err(|err| TestCaseError::fail(format!("dns_packet failed: {err}")))?;
        prop_assert_eq!(packet.len(), dns_packet_len(payload.len()));
        prop_assert!(packet.len() <= MAX_DNS_PACKET_BYTES);

        let extracted = announcement_records(&packet, &world_key)
            .map_err(|err| TestCaseError::fail(format!("announcement_records failed: {err}")))?;
        prop_assert_eq!(extracted, vec![payload]);
    }

    #[test]
    fn publisher_lifecycle_relay_roundtrip_and_tamper_rejection(
        world_seed in prop::array::uniform32(any::<u8>()),
        other_seed in prop::array::uniform32(any::<u8>()),
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        now_secs in 1_700_000_000_u64..=1_900_000_000_u64,
        flip_idx in 0_usize..120_usize,
    ) {
        prop_assume!(world_seed != other_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let other_id = other_key.verifying_key().to_bytes();

        prop_assert!(Publisher::new(world_key.clone(), 0).is_err());
        prop_assert!(
            Publisher::new(world_key.clone(), MAX_LIFETIME_SECONDS.saturating_add(1)).is_err()
        );

        let mut publisher = Publisher::new(world_key, lifetime)
            .map_err(|err| TestCaseError::fail(format!("Publisher::new failed: {err}")))?;
        let expected_hb = (lifetime.min(DHT_RETENTION_SECONDS) / 2).max(1);
        prop_assert_eq!(publisher.heartbeat_seconds(), expected_hb);
        prop_assert_eq!(publisher.next_heartbeat_at(), None);
        prop_assert!(publisher.due(now_secs));

        let fields = make_announcement(world_id, other_id);
        let now_us = now_secs.saturating_mul(1_000_000);
        let item = publisher
            .publish(&fields, now_us)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let expected_next = now_secs.saturating_add(expected_hb);
        prop_assert_eq!(publisher.next_heartbeat_at(), Some(expected_next));
        prop_assert!(!publisher.due(now_secs));
        prop_assert!(publisher.due(expected_next));

        let payload = item.to_relay_payload();
        let decoded = PkarrItem::from_relay_payload(&payload)
            .map_err(|err| TestCaseError::fail(format!("from_relay_payload failed: {err}")))?;
        prop_assert_eq!(decoded.clone(), item.clone());
        prop_assert!(decoded.verify(&world_id).is_ok());
        prop_assert!(decoded.verify(&other_id).is_err());

        let signable = bep44_signable(item.timestamp_us, &item.dns_packet);
        prop_assert!(signable.starts_with(b"3:seqi"));

        let resolved = resolve(&world_id, &payload, now_secs)
            .map_err(|err| TestCaseError::fail(format!("resolve failed: {err}")))?;
        prop_assert_eq!(resolved.announcement.world_id, world_id);
        prop_assert_eq!(resolved.announcement.seq, item.timestamp_us);
        prop_assert_eq!(
            resolved.announcement.expires_at,
            now_secs.saturating_add(lifetime)
        );

        prop_assert!(resolve(&world_id, &payload, resolved.announcement.expires_at).is_err());
        prop_assert!(PkarrItem::from_relay_payload(&payload[..64]).is_err());

        let mut tampered = payload;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert!(resolve(&world_id, &tampered, now_secs).is_err());

        let item2 = publisher
            .publish(&fields, now_us)
            .map_err(|err| TestCaseError::fail(format!("second publish failed: {err}")))?;
        prop_assert!(item2.timestamp_us > item.timestamp_us);
    }

    #[test]
    fn publisher_rejects_endpoint_matching_world_key(
        world_seed in prop::array::uniform32(any::<u8>()),
        now_secs in 1_700_000_000_u64..=1_900_000_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|err| TestCaseError::fail(format!("Publisher::new failed: {err}")))?;

        let bad_fields = make_announcement(world_id, world_id);
        prop_assert!(
            publisher
                .publish(&bad_fields, now_secs.saturating_mul(1_000_000))
                .is_err()
        );
    }
}
