//! Property-based tests for `id_sync::announcement`.
//!
//! Covers CBOR packet round-trips within `MAX_PACKET_BYTES`, expiry boundary
//! verification, foreign-key and tamper refusal, per-world `seq` monotonicity
//! via `accepts_after`, and field-length / lifetime validation limits.
//!
//! Refs #10705, #10706, #18843, #18855.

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

fn arb_relay() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        "[a-z][a-z0-9]{1,10}".prop_map(|label| Some(format!("https://{label}.relay.example/"))),
    ]
}

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), arb_relay())
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn build_announcement(
    key: &SigningKey,
    name: String,
    description: String,
    subject: Subject,
    occupancy: Occupancy,
    tags: Vec<String>,
    visibility: Visibility,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name,
        description,
        subject,
        occupancy,
        tags,
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Valid announcements sign, verify across exact lifetime boundaries,
    /// encode within `MAX_PACKET_BYTES`, and round-trip losslessly via CBOR.
    #[test]
    fn prop_signed_announcement_cbor_roundtrip_and_expiry_bounds(
        key_bytes in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{0,28}",
        description in "[a-zA-Z0-9 .,_-]{0,64}",
        subject in arb_subject(),
        occupancy in arb_occupancy(),
        tags in prop::collection::vec("[a-z0-9_-]{1,10}", 0..=MAX_TAGS),
        visibility in arb_visibility(),
        issued_at in 1_000_000_u64..2_000_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in proptest::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let ann = build_announcement(
            &key,
            name,
            description,
            subject,
            occupancy,
            tags,
            visibility,
            issued_at,
            lifetime,
            seq,
            facts_hash,
        );
        ann.validate()
            .map_err(|err| TestCaseError::fail(format!("validate failed: {err}")))?;

        let signed = SignedAnnouncement::sign(&key, ann)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;
        signed
            .verify_at(issued_at)
            .map_err(|err| TestCaseError::fail(format!("verify_at(issued_at) failed: {err}")))?;
        signed
            .verify_at(signed.announcement.expires_at - 1)
            .map_err(|err| TestCaseError::fail(format!("verify_at(expires-1) failed: {err}")))?;
        prop_assert!(signed.verify_at(signed.announcement.expires_at).is_err());

        let wire = signed
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        prop_assert!(wire.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&wire)
            .map_err(|err| TestCaseError::fail(format!("from_bytes failed: {err}")))?;
        prop_assert_eq!(decoded, signed);
    }

    /// Foreign-key signing, body mutation, and arbitrary wire bytes are rejected.
    #[test]
    fn prop_announcement_foreign_key_tamper_and_random_bytes_refused(
        key_a_bytes in any::<[u8; 32]>(),
        key_b_bytes in any::<[u8; 32]>(),
        issued_at in 1_000_u64..1_000_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in 0_u64..u64::MAX,
        extra_hash in any::<[u8; 32]>(),
        garbage in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);
        let ann = build_announcement(
            &key_a,
            "harbor".to_owned(),
            "desc".to_owned(),
            Subject::Program { content_hash: [1_u8; 32] },
            Occupancy::HasRoom,
            vec!["tag".to_owned()],
            Visibility::Listed,
            issued_at,
            lifetime,
            seq,
            None,
        );
        if key_a.verifying_key() != key_b.verifying_key() {
            prop_assert!(SignedAnnouncement::sign(&key_b, ann.clone()).is_err());
        }

        let signed = SignedAnnouncement::sign(&key_a, ann)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let mut tampered_seq = signed.clone();
        tampered_seq.announcement.seq = seq.wrapping_add(1);
        prop_assert!(tampered_seq.verify().is_err());

        let mut tampered_facts = signed;
        tampered_facts.announcement.facts_hash = Some(extra_hash);
        prop_assert!(tampered_facts.verify().is_err());

        prop_assert!(SignedAnnouncement::from_bytes(&garbage).is_err());
    }

    /// `accepts_after` enforces strict per-world `seq` monotonicity, and
    /// `validate` refuses name, description, tag, and lifetime boundary overflows.
    #[test]
    fn prop_accepts_after_monotonicity_and_validation_boundaries(
        key_a_bytes in any::<[u8; 32]>(),
        key_b_bytes in any::<[u8; 32]>(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
        excess in 1_usize..16_usize,
    ) {
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);
        let prev = build_announcement(
            &key_a,
            "prev".to_owned(),
            String::new(),
            Subject::Program { content_hash: [2_u8; 32] },
            Occupancy::HasRoom,
            Vec::new(),
            Visibility::Unlisted,
            10_000,
            60,
            seq_prev,
            None,
        );
        let mut same_world = prev.clone();
        same_world.seq = seq_next;
        prop_assert!(same_world.accepts_after(None).is_ok());
        prop_assert_eq!(same_world.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);

        if key_a.verifying_key() != key_b.verifying_key() {
            let mut other_world = prev.clone();
            other_world.world_id = key_b.verifying_key().to_bytes();
            other_world.seq = seq_prev.saturating_add(1);
            prop_assert!(other_world.accepts_after(Some(&prev)).is_err());
        }

        let mut bad_name = prev.clone();
        bad_name.name = "n".repeat(MAX_NAME_CHARS + excess);
        prop_assert!(bad_name.validate().is_err());

        let mut bad_desc = prev.clone();
        bad_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + excess);
        prop_assert!(bad_desc.validate().is_err());

        let mut bad_tags = prev.clone();
        bad_tags.tags = vec!["t".to_owned(); MAX_TAGS + excess];
        prop_assert!(bad_tags.validate().is_err());

        let mut bad_tag_len = prev.clone();
        bad_tag_len.tags = vec!["t".repeat(MAX_TAG_CHARS + excess)];
        prop_assert!(bad_tag_len.validate().is_err());

        let mut bad_lifetime = prev;
        bad_lifetime.expires_at = bad_lifetime
            .issued_at
            .saturating_add(MAX_LIFETIME_SECONDS)
            .saturating_add(u64::try_from(excess).unwrap_or(1));
        prop_assert!(bad_lifetime.validate().is_err());
    }
}
