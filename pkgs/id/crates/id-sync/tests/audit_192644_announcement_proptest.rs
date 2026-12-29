//! Property-based tests for `id_sync::announcement` (Crate Audit 1A).
//!
//! Verifies field caps (`MAX_NAME_CHARS`, `MAX_DESCRIPTION_CHARS`, `MAX_TAGS`,
//! `MAX_TAG_CHARS`, `MAX_LIFETIME_SECONDS`), expiry and `accepts_after`
//! monotonicity rules, and `SignedAnnouncement` CBOR round-trips and tamper
//! rejection for both `Subject::Endpoint` and `Subject::Program`.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use proptest::prelude::*;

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

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        prop::array::uniform32(any::<u8>()).prop_map(|node_id| Subject::Endpoint {
            node_id,
            relay: None,
        }),
        prop::array::uniform32(any::<u8>())
            .prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn base_announcement(world_id: [u8; 32], issued_at: u64, lifetime: u64, seq: u64) -> Announcement {
    Announcement {
        world_id,
        name: "Harbor".to_owned(),
        description: "quiet harbor".to_owned(),
        subject: Subject::Endpoint {
            node_id: [7_u8; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn validation_field_caps_and_lifetime_bounds(
        world_id in prop::array::uniform32(any::<u8>()),
        issued_at in 1_700_000_000_u64..=1_900_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
    ) {
        let valid = base_announcement(world_id, issued_at, lifetime, seq);
        prop_assert!(valid.validate().is_ok());
        prop_assert!(valid.validate_at(issued_at).is_ok());
        prop_assert!(valid.validate_at(valid.expires_at).is_err());

        let mut over_name = valid.clone();
        over_name.name = "a".repeat(MAX_NAME_CHARS.saturating_add(1));
        prop_assert!(over_name.validate().is_err());

        let mut over_desc = valid.clone();
        over_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS.saturating_add(1));
        prop_assert!(over_desc.validate().is_err());

        let mut over_tags = valid.clone();
        over_tags.tags = vec!["t".to_owned(); MAX_TAGS.saturating_add(1)];
        prop_assert!(over_tags.validate().is_err());

        let mut over_tag_len = valid.clone();
        over_tag_len.tags = vec!["x".repeat(MAX_TAG_CHARS.saturating_add(1))];
        prop_assert!(over_tag_len.validate().is_err());

        let mut zero_life = valid.clone();
        zero_life.expires_at = issued_at;
        prop_assert!(zero_life.validate().is_err());

        let mut inverted_life = valid.clone();
        inverted_life.expires_at = issued_at.saturating_sub(1);
        prop_assert!(inverted_life.validate().is_err());

        let mut too_long = valid;
        too_long.expires_at = issued_at
            .saturating_add(MAX_LIFETIME_SECONDS)
            .saturating_add(1);
        prop_assert!(too_long.validate().is_err());
    }

    #[test]
    fn accepts_after_requires_same_world_and_strictly_higher_seq(
        world_a in prop::array::uniform32(any::<u8>()),
        world_b in prop::array::uniform32(any::<u8>()),
        seq_prev in 0_u64..=1_000_000_u64,
        seq_next in 0_u64..=1_000_000_u64,
    ) {
        prop_assume!(world_a != world_b);
        let prev = base_announcement(world_a, 1_763_500_000, 3_600, seq_prev);
        let same_world = base_announcement(world_a, 1_763_500_000, 3_600, seq_next);
        let other_world = base_announcement(world_b, 1_763_500_000, 3_600, seq_next);

        prop_assert!(same_world.accepts_after(None).is_ok());
        prop_assert_eq!(same_world.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);
        prop_assert!(other_world.accepts_after(Some(&prev)).is_err());
    }

    #[test]
    fn signed_announcement_cbor_roundtrip_and_tamper_rejection(
        seed in prop::array::uniform32(any::<u8>()),
        name in "[A-Za-z0-9 _-]{1,24}",
        description in "[A-Za-z0-9 _-]{0,48}",
        subject in arb_subject(),
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        tags in prop::collection::vec("[a-z0-9-]{1,12}", 0..=4),
        issued_at in 1_700_000_000_u64..=1_900_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        sig_flip in 0_usize..64_usize,
        byte_flip in 0_usize..256_usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_id = key.verifying_key().to_bytes();
        let announcement = Announcement {
            world_id,
            name,
            description,
            subject,
            occupancy,
            tags,
            visibility,
            issued_at,
            expires_at: issued_at.saturating_add(lifetime),
            seq,
            facts_hash: None,
        };

        let signed = SignedAnnouncement::sign(&key, announcement)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(signed.announcement.expires_at).is_err());

        let bytes = signed
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);

        let decoded = SignedAnnouncement::from_bytes(&bytes)
            .map_err(|err| TestCaseError::fail(format!("from_bytes failed: {err}")))?;
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        let mut bad_sig = signed;
        bad_sig.signature[sig_flip] ^= 0x01;
        prop_assert!(bad_sig.verify().is_err());

        let mut tampered = bytes;
        let idx = byte_flip % tampered.len();
        tampered[idx] ^= 0x01;
        let tampered_ok = SignedAnnouncement::from_bytes(&tampered)
            .and_then(|item| item.verify().map(|()| item))
            .is_ok();
        prop_assert!(!tampered_ok);
    }
}
