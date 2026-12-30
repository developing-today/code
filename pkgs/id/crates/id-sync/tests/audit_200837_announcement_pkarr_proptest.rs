//! Property-based tests for `id_sync::announcement_pkarr` invariants.
//!
//! Covers `z32_encode` alphabet and length invariants, `dns_packet` exact
//! sizing and ceiling enforcement, `txt_packet` / `txt_packet_multi` label
//! validation, `bep44_signable` framing, and `PkarrItem` relay payload
//! round-trips and signature verification.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, PkarrItem, bep44_signable, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, txt_packet, txt_packet_multi, z32_encode,
};
use proptest::prelude::*;

const Z32_ALPHABET: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn z32_encode_matches_expected_length_and_alphabet(
        bytes in prop::collection::vec(any::<u8>(), 0..64),
        key in any::<[u8; 32]>(),
    ) {
        let encoded = z32_encode(&bytes);
        prop_assert_eq!(encoded.len(), (bytes.len() * 8).div_ceil(5));
        prop_assert!(encoded.chars().all(|c| Z32_ALPHABET.contains(c)));

        let key_z32 = z32_encode(&key);
        prop_assert_eq!(key_z32.len(), 52);
        prop_assert!(key_z32.chars().all(|c| Z32_ALPHABET.contains(c)));
    }

    #[test]
    fn dns_packet_exact_length_and_boundary_rejection(
        key in any::<[u8; 32]>(),
        payload_len in 1_usize..=max_signed_announcement_bytes(),
        fill in any::<u8>(),
    ) {
        let payload = vec![fill; payload_len];
        let packet = dns_packet(&key, &payload).expect("in-range payload must encode");
        prop_assert_eq!(packet.len(), dns_packet_len(payload_len));
        prop_assert!(packet.len() <= MAX_DNS_PACKET_BYTES);

        prop_assert!(dns_packet(&key, &[]).is_err());
        let oversized = vec![fill; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&key, &oversized).is_err());
    }

    #[test]
    fn pkarr_item_sign_relay_roundtrip_and_tamper_rejection(
        key_seed in any::<u8>(),
        other_seed in any::<u8>(),
        timestamp_us in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let world_key = key.verifying_key().to_bytes();
        let other_key = SigningKey::from_bytes(&[other_seed; 32])
            .verifying_key()
            .to_bytes();

        let packet = dns_packet(&world_key, &payload).unwrap();
        let signable = bep44_signable(timestamp_us, &packet);
        let expected_prefix = format!("3:seqi{timestamp_us}e1:v{}:", packet.len());
        prop_assert!(signable.starts_with(expected_prefix.as_bytes()));
        prop_assert!(signable.ends_with(&packet));

        let item = PkarrItem::sign_packet(&key, timestamp_us, packet).unwrap();
        item.verify(&world_key).unwrap();
        prop_assert!(item.verify(&other_key).is_err());

        let relay_bytes = item.to_relay_payload();
        let parsed = PkarrItem::from_relay_payload(&relay_bytes).unwrap();
        prop_assert_eq!(&parsed, &item);
        parsed.verify(&world_key).unwrap();

        let mut tampered = item;
        tampered.signature[0] ^= 0x01;
        prop_assert!(tampered.verify(&world_key).is_err());

        // Truncated header (<= 72 bytes) must be refused.
        prop_assert!(PkarrItem::from_relay_payload(&relay_bytes[..72]).is_err());
    }

    #[test]
    fn txt_packet_and_multi_enforce_label_and_non_empty_rules(
        key in any::<[u8; 32]>(),
        label in "[a-z0-9_-]{1,16}",
        body in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let single = txt_packet(&key, &label, &[body.as_slice()]).unwrap();
        prop_assert!(single.len() <= MAX_DNS_PACKET_BYTES);

        let multi = txt_packet_multi(&key, &[(&label, body.as_slice())]).unwrap();
        prop_assert_eq!(multi, single);

        // Uppercase or empty labels and empty bodies must be rejected.
        prop_assert!(txt_packet(&key, "", &[body.as_slice()]).is_err());
        prop_assert!(txt_packet(&key, "UPPER", &[body.as_slice()]).is_err());
        prop_assert!(txt_packet(&key, &label, &[&[]]).is_err());
        prop_assert!(txt_packet_multi(&key, &[("Bad.Label", body.as_slice())]).is_err());
    }
}
