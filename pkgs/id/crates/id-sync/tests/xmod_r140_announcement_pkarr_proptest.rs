//! Property-based tests for `announcement_pkarr`.

use ed25519_dalek::SigningKey;
use id_sync::announcement_pkarr::{
    DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, RECORD_LABEL,
    announcement_records, dns_packet, dns_packet_len, max_signed_announcement_bytes,
    txt_packet_multi, txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";
const SEVEN_DAYS_SECS: u64 = 7 * 24 * 60 * 60;

proptest! {
    #[test]
    fn z32_encode_alphabet_length_and_dns_packet_budget(
        world_key in any::<[u8; 32]>(),
        payload_len in 1usize..=max_signed_announcement_bytes(),
        fill_byte in any::<u8>(),
        extra_over in 1usize..64usize,
    ) {
        let encoded = z32_encode(&world_key);
        prop_assert_eq!(encoded.len(), 52);
        prop_assert!(encoded.chars().all(|c| Z32_CHARS.contains(c)));

        let payload = vec![fill_byte; payload_len];
        let packet_res = dns_packet(&world_key, &payload);
        prop_assert!(packet_res.is_ok());
        if let Ok(packet) = packet_res {
            prop_assert_eq!(packet.len(), dns_packet_len(payload_len));
            prop_assert!(packet.len() <= MAX_DNS_PACKET_BYTES);

            let recovered = announcement_records(&packet, &world_key);
            prop_assert!(recovered.is_ok());
            if let Ok(records) = recovered {
                prop_assert_eq!(records.len(), 1);
                prop_assert_eq!(&records[0], &payload);
            }
        }

        prop_assert!(dns_packet(&world_key, &[]).is_err());
        let oversized = vec![fill_byte; max_signed_announcement_bytes() + extra_over];
        prop_assert!(dns_packet(&world_key, &oversized).is_err());
    }

    #[test]
    fn txt_packet_multi_and_relay_payload_roundtrip_with_verification(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        timestamp_us in any::<u64>(),
        body_a in prop::collection::vec(any::<u8>(), 1..300),
        body_b in prop::collection::vec(any::<u8>(), 1..300),
        tamper_xor in 1u8..=255u8,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let pub_a = key_a.verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b);
        let pub_b = key_b.verifying_key().to_bytes();

        let packet_res = txt_packet_multi(
            &pub_a,
            &[(RECORD_LABEL, body_a.as_slice()), ("_idf", body_b.as_slice())],
        );
        prop_assert!(packet_res.is_ok());
        if let Ok(packet) = packet_res {
            prop_assert!(packet.len() <= MAX_DNS_PACKET_BYTES);

            let rec_a = txt_records(&packet, &pub_a, RECORD_LABEL);
            let rec_b = txt_records(&packet, &pub_a, "_idf");
            prop_assert!(rec_a.is_ok());
            prop_assert!(rec_b.is_ok());
            if let (Ok(ra), Ok(rb)) = (rec_a, rec_b) {
                prop_assert_eq!(ra, vec![body_a]);
                prop_assert_eq!(rb, vec![body_b]);
            }

            let signed_res = PkarrItem::sign_packet(&key_a, timestamp_us, packet);
            prop_assert!(signed_res.is_ok());
            if let Ok(item) = signed_res {
                prop_assert!(item.verify(&pub_a).is_ok());

                let relay = item.to_relay_payload();
                let parsed = PkarrItem::from_relay_payload(&relay);
                prop_assert!(parsed.is_ok());
                if let Ok(roundtripped) = parsed {
                    prop_assert_eq!(&roundtripped, &item);
                }

                if pub_a != pub_b {
                    prop_assert!(item.verify(&pub_b).is_err());
                }

                let mut tampered = relay;
                if let Some(last) = tampered.last_mut() {
                    *last ^= tamper_xor;
                }
                if let Ok(bad_item) = PkarrItem::from_relay_payload(&tampered) {
                    prop_assert!(bad_item.verify(&pub_a).is_err());
                }
            }
        }

        // Relay payloads <= 72 bytes or with DNS > MAX_DNS_PACKET_BYTES are rejected.
        prop_assert!(PkarrItem::from_relay_payload(&[0u8; 72]).is_err());
        let too_big_relay = vec![0u8; 72 + MAX_DNS_PACKET_BYTES + 1];
        prop_assert!(PkarrItem::from_relay_payload(&too_big_relay).is_err());
    }

    #[test]
    fn publisher_lifetime_bounds_and_heartbeat_invariants(
        seed in any::<[u8; 32]>(),
        valid_lifetime in 1u64..=SEVEN_DAYS_SECS,
        extra_over in 1u64..100_000u64,
        now in any::<u64>(),
    ) {
        prop_assert!(Publisher::new(SigningKey::from_bytes(&seed), 0).is_err());
        prop_assert!(
            Publisher::new(SigningKey::from_bytes(&seed), SEVEN_DAYS_SECS + extra_over).is_err()
        );

        let pub_res = Publisher::new(SigningKey::from_bytes(&seed), valid_lifetime);
        prop_assert!(pub_res.is_ok());
        if let Ok(publisher) = pub_res {
            let expected_hb = (valid_lifetime.min(DHT_RETENTION_SECONDS) / 2).max(1);
            prop_assert_eq!(publisher.heartbeat_seconds(), expected_hb);
            prop_assert!(publisher.heartbeat_seconds() >= 1);
            prop_assert!(publisher.heartbeat_seconds() <= DHT_RETENTION_SECONDS / 2);
            prop_assert_eq!(publisher.next_heartbeat_at(), None);
            prop_assert!(publisher.due(now));
        }
    }
}
