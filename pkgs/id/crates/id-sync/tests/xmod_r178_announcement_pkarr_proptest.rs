//! Property-based tests for `id_sync::announcement_pkarr` (Run 178, Refs #10706).

use ed25519_dalek::SigningKey;
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, PkarrItem, RECORD_LABEL, announcement_records, bep44_signable,
    dns_packet, dns_packet_len, max_signed_announcement_bytes, txt_packet, txt_packet_multi,
    txt_records, z32_encode,
};
use proptest::prelude::*;

const Z32_ALPHABET: &[u8; 32] = b"ybndrfg8ejkmcpqxot1uwisza345h769";

proptest! {
    #[test]
    fn z32_encode_length_and_alphabet_invariant(bytes in prop::collection::vec(any::<u8>(), 0..=128)) {
        let encoded = z32_encode(&bytes);
        let expected_len = if bytes.is_empty() {
            0
        } else {
            (bytes.len() * 8).div_ceil(5)
        };
        prop_assert_eq!(encoded.len(), expected_len);
        prop_assert!(encoded.bytes().all(|b| Z32_ALPHABET.contains(&b)));
    }

    #[test]
    fn z32_encode_world_key_is_always_52_chars(world_key in any::<[u8; 32]>()) {
        let encoded = z32_encode(&world_key);
        prop_assert_eq!(encoded.len(), 52);
        prop_assert!(encoded.bytes().all(|b| Z32_ALPHABET.contains(&b)));
    }

    #[test]
    fn dns_packet_roundtrip_and_length_exact(
        world_key in any::<[u8; 32]>(),
        signed in prop::collection::vec(any::<u8>(), 1..=max_signed_announcement_bytes()),
    ) {
        let Ok(pkt) = dns_packet(&world_key, &signed) else {
            return Err(TestCaseError::fail("dns_packet should succeed within max_signed_announcement_bytes"));
        };
        prop_assert_eq!(pkt.len(), dns_packet_len(signed.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let Ok(records) = announcement_records(&pkt, &world_key) else {
            return Err(TestCaseError::fail("announcement_records should parse generated packet"));
        };
        prop_assert_eq!(records, vec![signed]);
    }

    #[test]
    fn dns_packet_rejects_empty_and_oversized(world_key in any::<[u8; 32]>()) {
        prop_assert!(dns_packet(&world_key, &[]).is_err());
        let oversized = vec![0xAB_u8; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&world_key, &oversized).is_err());
    }

    #[test]
    fn txt_packet_multi_roundtrip_and_label_isolation(
        key in any::<[u8; 32]>(),
        body_a in prop::collection::vec(any::<u8>(), 1..=180),
        body_b in prop::collection::vec(any::<u8>(), 1..=180),
    ) {
        let Ok(pkt) = txt_packet_multi(&key, &[("_alpha", &body_a), ("_beta", &body_b)]) else {
            return Err(TestCaseError::fail("txt_packet_multi should succeed for two bounded records"));
        };
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let Ok(alpha) = txt_records(&pkt, &key, "_alpha") else {
            return Err(TestCaseError::fail("txt_records should parse _alpha"));
        };
        let Ok(beta) = txt_records(&pkt, &key, "_beta") else {
            return Err(TestCaseError::fail("txt_records should parse _beta"));
        };
        let Ok(missing) = txt_records(&pkt, &key, "_gamma") else {
            return Err(TestCaseError::fail("txt_records should parse packet for absent label"));
        };

        prop_assert_eq!(alpha, vec![body_a]);
        prop_assert_eq!(beta, vec![body_b]);
        prop_assert!(missing.is_empty());
    }

    #[test]
    fn txt_packet_matches_dns_packet_for_record_label(
        key in any::<[u8; 32]>(),
        signed in prop::collection::vec(any::<u8>(), 1..=300),
    ) {
        let Ok(pkt_a) = dns_packet(&key, &signed) else {
            return Err(TestCaseError::fail("dns_packet should succeed"));
        };
        let Ok(pkt_b) = txt_packet(&key, RECORD_LABEL, &[&signed]) else {
            return Err(TestCaseError::fail("txt_packet should succeed"));
        };
        prop_assert_eq!(pkt_a, pkt_b);
    }

    #[test]
    fn pkarr_item_sign_relay_roundtrip_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        timestamp_us in any::<u64>(),
        signed in prop::collection::vec(any::<u8>(), 1..=300),
        flip_idx in any::<usize>(),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let world_key = signing_key.verifying_key().to_bytes();

        let Ok(pkt) = dns_packet(&world_key, &signed) else {
            return Err(TestCaseError::fail("dns_packet should succeed"));
        };
        let signable = bep44_signable(timestamp_us, &pkt);
        let expected_prefix = format!("3:seqi{timestamp_us}e1:v{}:", pkt.len());
        prop_assert!(signable.starts_with(expected_prefix.as_bytes()));
        prop_assert!(signable.ends_with(&pkt));

        let Ok(item) = PkarrItem::sign_packet(&signing_key, timestamp_us, pkt) else {
            return Err(TestCaseError::fail("PkarrItem::sign_packet should succeed"));
        };
        prop_assert!(item.verify(&world_key).is_ok());

        let relay_bytes = item.to_relay_payload();
        let Ok(decoded) = PkarrItem::from_relay_payload(&relay_bytes) else {
            return Err(TestCaseError::fail("PkarrItem::from_relay_payload should round-trip"));
        };
        prop_assert_eq!(decoded, item);

        let mut tampered = relay_bytes;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        if let Ok(tampered_item) = PkarrItem::from_relay_payload(&tampered) {
            prop_assert!(tampered_item.verify(&world_key).is_err());
        }
    }
}
