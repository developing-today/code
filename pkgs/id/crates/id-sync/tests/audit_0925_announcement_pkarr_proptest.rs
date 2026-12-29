//! Property-based tests for `id_sync::announcement_pkarr` encoding, signing, and resolution invariants (#4406, #25105).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    MAX_DNS_PACKET_BYTES, PkarrItem, announcement_records, bep44_signable, dns_packet,
    dns_packet_len, max_signed_announcement_bytes, resolve, txt_packet_multi, txt_records,
    z32_encode,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn sign_world(
    world_seed: [u8; 32],
    node_id: [u8; 32],
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&world_seed);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "pkarr proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["pkarr".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement)
        .map_err(|err| TestCaseError::fail(format!("failed to sign announcement: {err:#}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn z32_encode_32_byte_key_is_52_valid_chars_and_injective(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
    ) {
        let enc_a = z32_encode(&a);
        prop_assert_eq!(enc_a.len(), 52);
        prop_assert!(enc_a.chars().all(|c| Z32_CHARS.contains(c)));

        let enc_b = z32_encode(&b);
        if a == b {
            prop_assert_eq!(enc_a, enc_b);
        } else {
            prop_assert_ne!(enc_a, enc_b);
        }
    }

    #[test]
    fn dns_packet_roundtrips_and_enforces_size_bounds(
        world_key in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=max_signed_announcement_bytes()),
    ) {
        let Ok(pkt) = dns_packet(&world_key, &payload) else {
            return Err(TestCaseError::fail("expected valid dns_packet"));
        };
        prop_assert_eq!(pkt.len(), dns_packet_len(payload.len()));
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let Ok(records) = announcement_records(&pkt, &world_key) else {
            return Err(TestCaseError::fail("expected announcement_records to decode"));
        };
        prop_assert_eq!(records, vec![payload]);

        prop_assert!(dns_packet(&world_key, &[]).is_err());
        let oversized = vec![0xABu8; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&world_key, &oversized).is_err());
    }

    #[test]
    fn txt_packet_multi_roundtrips_labels_and_rejects_invalid_labels(
        key in any::<[u8; 32]>(),
        body_a in prop::collection::vec(any::<u8>(), 1..=200),
        body_b in prop::collection::vec(any::<u8>(), 1..=200),
    ) {
        let Ok(pkt) = txt_packet_multi(&key, &[("_ida", &body_a), ("_gal", &body_b)]) else {
            return Err(TestCaseError::fail("expected txt_packet_multi to succeed"));
        };
        prop_assert!(pkt.len() <= MAX_DNS_PACKET_BYTES);

        let Ok(recs_a) = txt_records(&pkt, &key, "_ida") else {
            return Err(TestCaseError::fail("expected _ida records"));
        };
        let Ok(recs_b) = txt_records(&pkt, &key, "_gal") else {
            return Err(TestCaseError::fail("expected _gal records"));
        };
        prop_assert_eq!(recs_a, vec![body_a]);
        prop_assert_eq!(recs_b, vec![body_b]);

        prop_assert!(txt_packet_multi(&key, &[("", b"x")]).is_err());
        prop_assert!(txt_packet_multi(&key, &[("UPPER", b"x")]).is_err());
        let too_long = "a".repeat(64);
        prop_assert!(txt_packet_multi(&key, &[(too_long.as_str(), b"x")]).is_err());
    }

    #[test]
    fn pkarr_item_sign_relay_payload_and_resolve_roundtrip(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 2u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..=1_000_000,
        flip_idx in 0usize..64,
        flip_mask in 1u8..=255,
    ) {
        prop_assume!(world_seed != other_seed);
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let other_id = SigningKey::from_bytes(&other_seed)
            .verifying_key()
            .to_bytes();
        let expires_at = issued_at.saturating_add(lifetime);
        let now = issued_at.saturating_add(lifetime / 2);

        let signed = sign_world(world_seed, node_id, issued_at, expires_at, seq)?;
        let Ok(item) = PkarrItem::sign(&key, &signed) else {
            return Err(TestCaseError::fail("expected PkarrItem::sign to succeed"));
        };
        prop_assert_eq!(item.timestamp_us, seq);
        prop_assert!(item.verify(&world_id).is_ok());
        prop_assert!(item.verify(&other_id).is_err());

        let payload = item.to_relay_payload();
        let Ok(parsed) = PkarrItem::from_relay_payload(&payload) else {
            return Err(TestCaseError::fail("expected from_relay_payload roundtrip"));
        };
        prop_assert_eq!(parsed, item);

        let Ok(resolved) = resolve(&world_id, &payload, now) else {
            return Err(TestCaseError::fail("expected resolve to succeed"));
        };
        prop_assert_eq!(resolved, signed);

        // Expired at expires_at must fail.
        prop_assert!(resolve(&world_id, &payload, expires_at).is_err());
        // Wrong world_key must fail.
        prop_assert!(resolve(&other_id, &payload, now).is_err());
        // Tampered signature byte must fail.
        let mut tampered = payload;
        tampered[flip_idx] ^= flip_mask;
        prop_assert!(resolve(&world_id, &tampered, now).is_err());
    }

    #[test]
    fn bep44_signable_and_relay_payload_length_bounds(
        timestamp_us in any::<u64>(),
        dns in prop::collection::vec(any::<u8>(), 0..=128),
        short_len in 0usize..=72,
    ) {
        let signable = bep44_signable(timestamp_us, &dns);
        let prefix = format!("3:seqi{timestamp_us}e1:v{}:", dns.len());
        prop_assert!(signable.starts_with(prefix.as_bytes()));
        prop_assert!(signable.ends_with(&dns));
        prop_assert_eq!(signable.len(), prefix.len() + dns.len());

        let too_short = vec![0u8; short_len];
        prop_assert!(PkarrItem::from_relay_payload(&too_short).is_err());

        let too_long = vec![0u8; 72 + MAX_DNS_PACKET_BYTES + 1];
        prop_assert!(PkarrItem::from_relay_payload(&too_long).is_err());
    }
}
