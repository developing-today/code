//! Property-based tests for `id_sync::announcement_pkarr` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers `z32_encode` length and alphabet invariants; `dns_packet`,
//! `dns_packet_len`, `max_signed_announcement_bytes`, and
//! `announcement_records` round-trips and size caps; `PkarrItem::sign`,
//! `to_relay_payload`, `from_relay_payload`, `verify`, and `resolve` end-to-end
//! round-trips, tamper rejection, expiry rejection, and short-header rejection.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, PkarrItem, announcement_records, dns_packet, dns_packet_len,
    max_signed_announcement_bytes, resolve, z32_encode,
};
use proptest::prelude::*;

const Z32_ALPHABET: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

proptest! {
    #[test]
    fn z32_encode_matches_expected_length_and_alphabet(
        bytes in prop::collection::vec(any::<u8>(), 0..=64),
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
    ) {
        let encoded = z32_encode(&bytes);
        let expected_len = (bytes.len() * 8).div_ceil(5);
        prop_assert_eq!(encoded.len(), expected_len);
        prop_assert!(encoded.chars().all(|c| Z32_ALPHABET.contains(c)));

        let enc_a = z32_encode(&key_a);
        let enc_b = z32_encode(&key_b);
        prop_assert_eq!(enc_a.len(), 52);
        if key_a != key_b {
            prop_assert_ne!(enc_a, enc_b);
        }
    }

    #[test]
    fn dns_packet_and_announcement_records_roundtrip_within_cap(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=300),
    ) {
        let max_bytes = max_signed_announcement_bytes();
        prop_assert!(payload.len() <= max_bytes);

        let pkt = match dns_packet(&world_key, &payload) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("dns_packet failed: {err}"))),
        };
        prop_assert_eq!(pkt.len(), dns_packet_len(payload.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let extracted = match announcement_records(&pkt, &world_key) {
            Ok(recs) => recs,
            Err(err) => return Err(TestCaseError::fail(format!("announcement_records failed: {err}"))),
        };
        prop_assert_eq!(extracted, vec![payload]);

        // Oversized payload past max_signed_announcement_bytes is rejected.
        let oversized = vec![0x55_u8; max_bytes + 1];
        prop_assert!(dns_packet(&world_key, &oversized).is_err());
    }

    #[test]
    fn pkarr_item_sign_relay_payload_verify_and_resolve_roundtrip(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        seq in 1_u64..=100_000_u64,
        issued_at in 1_000_u64..=50_000_u64,
        lifetime in 60_u64..=3_600_u64,
        tamper_sig in any::<bool>(),
        short_len in 0_usize..=72_usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let world_key = key.verifying_key().to_bytes();

        let ann = Announcement {
            world_id: world_key,
            name: format!("w-{seq}"),
            description: "pkarr proptest".to_owned(),
            subject: Subject::Program {
                content_hash: [0x11_u8; 32],
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["pkarr".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(lifetime),
            seq,
            facts_hash: None,
        };
        let signed = match SignedAnnouncement::sign(&key, ann) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("SignedAnnouncement::sign failed: {err}"))),
        };

        let item = match PkarrItem::sign(&key, &signed) {
            Ok(it) => it,
            Err(err) => return Err(TestCaseError::fail(format!("PkarrItem::sign failed: {err}"))),
        };
        prop_assert_eq!(item.timestamp_us, seq);
        prop_assert!(item.verify(&world_key).is_ok());

        let payload = item.to_relay_payload();
        let parsed = match PkarrItem::from_relay_payload(&payload) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("from_relay_payload failed: {err}"))),
        };
        prop_assert_eq!(&parsed, &item);

        let resolved = match resolve(&world_key, &payload, issued_at) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("resolve failed: {err}"))),
        };
        prop_assert_eq!(&resolved, &signed);

        // Expired at `expires_at` fails resolve.
        prop_assert!(resolve(&world_key, &payload, issued_at.saturating_add(lifetime)).is_err());

        // Wrong world key fails verify and resolve.
        let other_world_key = other_key.verifying_key().to_bytes();
        if other_world_key != world_key {
            prop_assert!(item.verify(&other_world_key).is_err());
            prop_assert!(resolve(&other_world_key, &payload, issued_at).is_err());
        }

        // Tampering signature or timestamp invalidates payload.
        let mut tampered = payload;
        if tamper_sig {
            tampered[0] ^= 0x01;
        } else {
            tampered[64] ^= 0x01;
        }
        prop_assert!(resolve(&world_key, &tampered, issued_at).is_err());

        // Short payload (<= 72 bytes header) fails from_relay_payload.
        let short_buf = vec![0_u8; short_len];
        prop_assert!(PkarrItem::from_relay_payload(&short_buf).is_err());
    }
}
