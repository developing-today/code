//! Property-based tests for `id_sync::announcement` (signed world and program
//! discovery announcements: field caps, lifetime/expiry, sequence monotonicity,
//! canonical CBOR signing, and packet-budget round-trips).
//!
//! Refs #10705

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_RELAY_CHARS, MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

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

fn arb_relay_url() -> impl Strategy<Value = Option<String>> {
    prop::option::of("[a-z]{1,12}\\.[a-z]{2,8}".prop_map(|host| format!("https://{host}/")))
}

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (arb_bytes32(), arb_relay_url())
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        arb_bytes32().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn make_base_announcement(world_id: [u8; 32]) -> Announcement {
    Announcement {
        world_id,
        name: "harbor".to_owned(),
        description: "quiet discovery test".to_owned(),
        subject: Subject::Program {
            content_hash: [0x42; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_763_500_000,
        expires_at: 1_763_503_600,
        seq: 1,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn valid_announcement_signs_verifies_and_roundtrips_cbor(
        seed in arb_bytes32(),
        name in "[a-zA-Z0-9 _-]{0,32}",
        description in "[a-zA-Z0-9 _.,-]{0,80}",
        subject in arb_subject(),
        occupancy in arb_occupancy(),
        tags in prop::collection::vec("[a-z0-9_-]{0,16}", 0..=4),
        visibility in arb_visibility(),
        issued_at in 0u64..=2_000_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(arb_bytes32()),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let expires_at = issued_at.saturating_add(lifetime);
        let ann = Announcement {
            world_id: key.verifying_key().to_bytes(),
            name,
            description,
            subject,
            occupancy,
            tags,
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash,
        };

        prop_assert!(ann.validate().is_ok());
        prop_assert!(ann.validate_at(issued_at).is_ok());
        prop_assert!(ann.validate_at(expires_at - 1).is_ok());
        prop_assert!(ann.validate_at(expires_at).is_err());

        let Ok(signed) = SignedAnnouncement::sign(&key, ann) else {
            return Err(TestCaseError::fail("sign failed for valid announcement"));
        };
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(expires_at - 1).is_ok());
        prop_assert!(signed.verify_at(expires_at).is_err());

        let Ok(wire) = signed.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed within budget"));
        };
        prop_assert!(wire.len() <= MAX_PACKET_BYTES);

        let Ok(decoded) = SignedAnnouncement::from_bytes(&wire) else {
            return Err(TestCaseError::fail("from_bytes failed on valid wire packet"));
        };
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn field_caps_and_lifetime_boundaries_are_enforced(
        seed in arb_bytes32(),
        issued_at in 1u64..=2_000_000_000,
        over_lifetime in 1u64..=86_400,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let base = make_base_announcement(key.verifying_key().to_bytes());

        let mut bad_name = base.clone();
        bad_name.name = "a".repeat(MAX_NAME_CHARS + 1);
        prop_assert!(bad_name.validate().is_err());

        let mut bad_desc = base.clone();
        bad_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + 1);
        prop_assert!(bad_desc.validate().is_err());

        let mut too_many_tags = base.clone();
        too_many_tags.tags = vec!["t".to_owned(); MAX_TAGS + 1];
        prop_assert!(too_many_tags.validate().is_err());

        let mut long_tag = base.clone();
        long_tag.tags = vec!["x".repeat(MAX_TAG_CHARS + 1)];
        prop_assert!(long_tag.validate().is_err());

        let mut long_relay = base.clone();
        long_relay.subject = Subject::Endpoint {
            node_id: [1; 32],
            relay: Some(format!("https://{}.net", "r".repeat(MAX_RELAY_CHARS))),
        };
        prop_assert!(long_relay.validate().is_err());

        let mut zero_life = base.clone();
        zero_life.issued_at = issued_at;
        zero_life.expires_at = issued_at;
        prop_assert!(zero_life.validate().is_err());

        let mut negative_life = base.clone();
        negative_life.issued_at = issued_at;
        negative_life.expires_at = issued_at - 1;
        prop_assert!(negative_life.validate().is_err());

        let mut excessive_life = base;
        excessive_life.issued_at = issued_at;
        excessive_life.expires_at = issued_at + MAX_LIFETIME_SECONDS + over_lifetime;
        prop_assert!(excessive_life.validate().is_err());
    }

    #[test]
    fn raw_ipv4_and_schemeless_relay_hints_are_rejected(
        seed in arb_bytes32(),
        a in any::<u8>(),
        b in any::<u8>(),
        c in any::<u8>(),
        d in any::<u8>(),
        port in 1u16..=65535,
        bare_host in "[a-z]{3,12}\\.[a-z]{2,6}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut ann = make_base_announcement(key.verifying_key().to_bytes());

        ann.subject = Subject::Endpoint {
            node_id: [2; 32],
            relay: Some(format!("https://{a}.{b}.{c}.{d}:{port}/")),
        };
        prop_assert!(ann.validate().is_err());

        ann.subject = Subject::Endpoint {
            node_id: [2; 32],
            relay: Some(bare_host),
        };
        prop_assert!(ann.validate().is_err());
    }

    #[test]
    fn accepts_after_requires_same_world_and_strictly_higher_seq(
        seed_a in arb_bytes32(),
        seed_b in arb_bytes32(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let mut prev = make_base_announcement(key_a.verifying_key().to_bytes());
        prev.seq = seq_prev;

        let mut next = make_base_announcement(key_a.verifying_key().to_bytes());
        next.seq = seq_next;

        prop_assert!(next.accepts_after(None).is_ok());
        prop_assert_eq!(next.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);

        let mut other_world = make_base_announcement(key_b.verifying_key().to_bytes());
        other_world.seq = seq_prev.saturating_add(1);
        if other_world.world_id != prev.world_id {
            prop_assert!(other_world.accepts_after(Some(&prev)).is_err());
        }
    }

    #[test]
    fn wrong_key_and_corrupted_signature_or_body_are_refused(
        seed_a in arb_bytes32(),
        seed_b in arb_bytes32(),
        sig_byte_idx in 0usize..64,
        bit_shift in 0u8..8,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let ann = make_base_announcement(key_a.verifying_key().to_bytes());

        if key_b.verifying_key().to_bytes() != ann.world_id {
            prop_assert!(SignedAnnouncement::sign(&key_b, ann.clone()).is_err());
        }

        let Ok(signed) = SignedAnnouncement::sign(&key_a, ann) else {
            return Err(TestCaseError::fail("sign failed"));
        };

        let mut bad_sig = signed.clone();
        bad_sig.signature[sig_byte_idx] ^= 1u8 << bit_shift;
        prop_assert!(bad_sig.verify().is_err());

        let mut bad_body = signed;
        bad_body.announcement.seq = bad_body.announcement.seq.wrapping_add(1);
        prop_assert!(bad_body.verify().is_err());
    }

    #[test]
    fn from_bytes_enforces_budget_and_rejects_random_bytes(
        noise in prop::collection::vec(any::<u8>(), 0..=64),
        extra in 1usize..=64,
    ) {
        prop_assert!(SignedAnnouncement::from_bytes(&noise).is_err());

        let oversized = vec![0xa0u8; MAX_PACKET_BYTES + extra];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
    }

    #[test]
    fn facts_hash_presence_changes_canonical_body_deterministically(
        seed in arb_bytes32(),
        facts_hash in arb_bytes32(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let without_facts = make_base_announcement(key.verifying_key().to_bytes());
        let mut with_facts = without_facts.clone();
        with_facts.facts_hash = Some(facts_hash);

        let Ok(b1) = without_facts.encode_body() else {
            return Err(TestCaseError::fail("encode_body failed without facts"));
        };
        let Ok(b2) = without_facts.encode_body() else {
            return Err(TestCaseError::fail("second encode_body failed"));
        };
        let Ok(b3) = with_facts.encode_body() else {
            return Err(TestCaseError::fail("encode_body failed with facts"));
        };

        prop_assert_eq!(&b1, &b2);
        prop_assert_ne!(&b1, &b3);
        prop_assert!(b3.len() > b1.len());
    }
}
