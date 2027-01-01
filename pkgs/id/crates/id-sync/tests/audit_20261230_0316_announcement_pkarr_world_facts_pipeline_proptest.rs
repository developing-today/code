//! Property-based integration tests for the `announcement`,
//! `announcement_pkarr`, and `world_facts_pkarr` discovery pipeline in `id-sync`.
//!
//! Covers announcement validation/expiry/sequence rules, CBOR sign/verify
//! round-trips, z-base-32 encoding, pkarr DNS TXT packet framing and
//! multi-chunk splitting, BEP44 signable encoding, `Publisher` state machine
//! monotonicity and heartbeat scheduling, and `publish_with_facts` /
//! `resolve_with_facts` / `facts_state` end-to-end binding.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, DHT_RETENTION_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher,
    RECORD_LABEL, announcement_records, bep44_signable, dns_packet, max_signed_announcement_bytes,
    resolve, txt_packet, txt_packet_multi, txt_records, z32_encode,
};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

const Z32_CHARS: &str = "ybndrfg8ejkmcpqxot1uwisza345h769";

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

fn make_world_facts(
    operator: &SigningKey,
    world_name: &str,
    epoch: u64,
    issued_at: u64,
) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "default-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "ab".repeat(32),
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn announcement_sign_verify_cbor_roundtrip_and_sequence_rules(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,32}",
        description in "[a-zA-Z0-9 .,_-]{0,80}",
        tags in prop::collection::vec("[a-z0-9_-]{1,12}", 0..=4),
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        issued_at in 1_000_000_u64..2_000_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in 1_u64..1_000_000_u64,
        use_program in any::<bool>(),
    ) {
        prop_assume!(world_seed != other_seed);
        prop_assume!(world_seed != node_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let node_key = SigningKey::from_bytes(&node_seed);

        let subject = if use_program {
            Subject::Program { content_hash }
        } else {
            Subject::Endpoint {
                node_id: node_key.verifying_key().to_bytes(),
                relay: Some("https://relay.example.net/".to_owned()),
            }
        };

        let ann = Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name,
            description,
            subject,
            occupancy,
            tags,
            visibility,
            issued_at,
            expires_at: issued_at + lifetime,
            seq,
            facts_hash: None,
        };

        prop_assert!(ann.validate().is_ok());
        prop_assert!(ann.validate_at(issued_at).is_ok());
        prop_assert!(ann.validate_at(ann.expires_at).is_err());

        // Sequence rule: equal or lower seq is rejected; strictly higher accepted.
        prop_assert!(ann.accepts_after(None).is_ok());
        prop_assert!(ann.accepts_after(Some(&ann)).is_err());
        let mut next = ann.clone();
        next.seq = seq + 1;
        prop_assert!(next.accepts_after(Some(&ann)).is_ok());

        // Different world_id is refused by accepts_after.
        let mut other_world = next;
        other_world.world_id = other_key.verifying_key().to_bytes();
        prop_assert!(other_world.accepts_after(Some(&ann)).is_err());

        // Wrong signing key is refused at sign time.
        prop_assert!(SignedAnnouncement::sign(&other_key, ann.clone()).is_err());

        let signed = SignedAnnouncement::sign(&world_key, ann).unwrap();
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(issued_at + lifetime).is_err());

        let bytes = signed.to_bytes().unwrap();
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        // Flipping a signature byte fails verification.
        let mut bad_sig = signed;
        bad_sig.signature[0] ^= 0x01;
        prop_assert!(bad_sig.verify().is_err());
    }

    #[test]
    fn announcement_field_and_lifetime_boundaries_rejected(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued_at in 1_000_000_u64..2_000_000_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_key = SigningKey::from_bytes(&node_seed);
        let base = Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name: "valid".to_owned(),
            description: "ok".to_owned(),
            subject: Subject::Endpoint {
                node_id: node_key.verifying_key().to_bytes(),
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at + 60,
            seq: 1,
            facts_hash: None,
        };

        let mut long_name = base.clone();
        long_name.name = "a".repeat(MAX_NAME_CHARS + 1);
        prop_assert!(long_name.validate().is_err());

        let mut long_desc = base.clone();
        long_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + 1);
        prop_assert!(long_desc.validate().is_err());

        let mut too_many_tags = base.clone();
        too_many_tags.tags = vec!["t".to_owned(); MAX_TAGS + 1];
        prop_assert!(too_many_tags.validate().is_err());

        let mut zero_life = base.clone();
        zero_life.expires_at = issued_at;
        prop_assert!(zero_life.validate().is_err());

        let mut over_life = base;
        over_life.expires_at = issued_at + MAX_LIFETIME_SECONDS + 1;
        prop_assert!(over_life.validate().is_err());
    }

    #[test]
    fn z32_and_pkarr_txt_packet_multi_chunk_roundtrip(
        key in any::<[u8; 32]>(),
        payload_a in prop::collection::vec(any::<u8>(), 1..=350),
        payload_b in prop::collection::vec(any::<u8>(), 1..=120),
        ts in any::<u64>(),
    ) {
        let encoded_key = z32_encode(&key);
        prop_assert_eq!(encoded_key.len(), 52);
        prop_assert!(encoded_key.chars().all(|c| Z32_CHARS.contains(c)));

        // Single-record announcement DNS packet round-trip (crosses 255-byte chunk boundary).
        let dns = dns_packet(&key, &payload_a).unwrap();
        prop_assert!(dns.len() <= MAX_DNS_PACKET_BYTES);
        let extracted = announcement_records(&dns, &key).unwrap();
        prop_assert_eq!(extracted, vec![payload_a.clone()]);

        // Empty payload is refused.
        prop_assert!(dns_packet(&key, &[]).is_err());

        // Over-budget payload is refused.
        let oversized = vec![0xAA_u8; max_signed_announcement_bytes() + 1];
        prop_assert!(dns_packet(&key, &oversized).is_err());

        // Multi-family packet round-trips both `_ida` and `_idf` cleanly.
        let multi = txt_packet_multi(
            &key,
            &[(RECORD_LABEL, &payload_a), (FACTS_RECORD_LABEL, &payload_b)],
        )
        .unwrap();
        prop_assert!(multi.len() <= MAX_DNS_PACKET_BYTES);
        prop_assert_eq!(
            txt_records(&multi, &key, RECORD_LABEL).unwrap(),
            vec![payload_a]
        );
        prop_assert_eq!(
            facts_records(&multi, &key).unwrap(),
            vec![payload_b]
        );

        // Invalid uppercase label is refused by txt_packet.
        prop_assert!(txt_packet(&key, "_BAD", &[b"x"]).is_err());

        // BEP44 signable carries exact prefix and DNS suffix.
        let signable = bep44_signable(ts, &dns);
        let expected_prefix = format!("3:seqi{ts}e1:v{}:", dns.len());
        prop_assert!(signable.starts_with(expected_prefix.as_bytes()));
        prop_assert!(signable.ends_with(&dns));
    }

    #[test]
    fn publisher_and_world_facts_pkarr_end_to_end_roundtrip(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        name in "[a-z0-9-]{2,16}",
        epoch in 1_u64..1000_u64,
        issued_sec in 1_700_000_000_u64..1_900_000_000_u64,
        lifetime in 60_u64..=DEFAULT_LIFETIME_SECONDS,
    ) {
        prop_assume!(world_seed != node_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator_key = SigningKey::from_bytes(&operator_seed);

        // Publisher lifetime bounds check.
        prop_assert!(Publisher::new(world_key.clone(), 0).is_err());
        prop_assert!(Publisher::new(world_key.clone(), MAX_LIFETIME_SECONDS + 1).is_err());

        let mut publisher = Publisher::new(world_key, lifetime).unwrap();
        let hb = publisher.heartbeat_seconds();
        prop_assert!((1..=DHT_RETENTION_SECONDS / 2).contains(&hb));
        prop_assert!(publisher.due(issued_sec));

        let fields = Announcement {
            world_id,
            name: name.clone(),
            description: "federation test world".to_owned(),
            subject: Subject::Endpoint {
                node_id: node_key.verifying_key().to_bytes(),
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["audit".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 0,
            expires_at: 1,
            seq: 0,
            facts_hash: None,
        };

        // 1. Plain publish (no facts) resolves with None facts.
        let now_us = issued_sec * 1_000_000;
        let plain_item = publisher.publish(&fields, now_us).unwrap();
        prop_assert!(!publisher.due(issued_sec));
        let plain_payload = plain_item.to_relay_payload();
        let reparsed = PkarrItem::from_relay_payload(&plain_payload).unwrap();
        prop_assert_eq!(&reparsed, &plain_item);
        prop_assert!(reparsed.verify(&world_id).is_ok());

        let (plain_signed, plain_facts) =
            resolve_with_facts(&world_id, &plain_payload, issued_sec + 1).unwrap();
        prop_assert_eq!(plain_facts, None);
        prop_assert_eq!(resolve_facts(&world_id, &plain_payload).unwrap(), None);
        prop_assert!(matches!(
            facts_state(&plain_signed.announcement, None),
            FactsState::Absent
        ));

        // 2. Publish with facts binds facts_hash and resolves Verified.
        let facts = make_world_facts(&operator_key, &name, epoch, issued_sec + 1);
        let facts_item = publisher
            .publish_with_facts(&fields, &facts, now_us + 1_000_000)
            .unwrap();
        prop_assert!(facts_item.timestamp_us > plain_item.timestamp_us);

        let facts_payload = facts_item.to_relay_payload();
        let (signed, resolved_facts) =
            resolve_with_facts(&world_id, &facts_payload, issued_sec + 2).unwrap();
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(facts.facts.digest_bytes())
        );
        let resolved_facts = resolved_facts.unwrap();
        prop_assert_eq!(&resolved_facts, &facts);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));
        prop_assert_eq!(
            &resolve(&world_id, &facts_payload, issued_sec + 2).unwrap(),
            &signed
        );

        // Expired timestamp fails resolution.
        prop_assert!(
            resolve_with_facts(&world_id, &facts_payload, signed.announcement.expires_at).is_err()
        );

        // Mismatched facts_hash is refused at publish time.
        let mut wrong_binding = fields;
        let mut bad_digest = facts.facts.digest_bytes();
        bad_digest[0] ^= 0xFF;
        wrong_binding.facts_hash = Some(bad_digest);
        prop_assert!(
            publisher
                .publish_with_facts(&wrong_binding, &facts, now_us + 2_000_000)
                .is_err()
        );

        // Tampering a byte in the relay payload fails signature verification.
        let mut tampered = facts_payload;
        tampered[0] ^= 0x01;
        prop_assert!(resolve_facts(&world_id, &tampered).is_err());
        prop_assert!(resolve_with_facts(&world_id, &tampered, issued_sec + 2).is_err());
    }
}
