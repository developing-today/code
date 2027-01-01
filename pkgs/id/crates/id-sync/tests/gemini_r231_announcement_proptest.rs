//! Property-based tests for `id_sync::announcement` (Refs #10705).
//!
//! Covers `SignedAnnouncement` Ed25519 sign/verify and CBOR round-trip under `MAX_PACKET_BYTES`,
//! `Announcement::validate` / `validate_at` field caps and lifetime/relay-hint rules, and
//! `Announcement::accepts_after` per-world strict sequence monotonicity.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use proptest::prelude::*;

fn ascii_str(max_len: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 0..=max_len)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn bytes32_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn occupancy_strategy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn visibility_strategy() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

fn subject_strategy() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (bytes32_strategy(), prop::option::of(ascii_str(16))).prop_map(|(node_id, label)| {
            let relay = label.map(|host| format!("https://{host}relay.example.com"));
            Subject::Endpoint { node_id, relay }
        }),
        bytes32_strategy().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

proptest! {
    #[test]
    fn signed_announcement_cbor_roundtrip_and_verify_at_bounds(
        seed in bytes32_strategy(),
        wrong_seed in bytes32_strategy(),
        name in ascii_str(32),
        description in ascii_str(80),
        subject in subject_strategy(),
        occupancy in occupancy_strategy(),
        tags in prop::collection::vec(ascii_str(16), 0..=4),
        visibility in visibility_strategy(),
        issued_at in 1_000u64..1_000_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(bytes32_strategy()),
        flip_idx in 0usize..64usize,
        flip_bit in 0u8..8u8,
    ) {
        prop_assume!(seed != wrong_seed);

        let key = SigningKey::from_bytes(&seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        let expires_at = issued_at + lifetime;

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
        prop_assert!(ann.validate_at(expires_at - 1).is_ok());
        prop_assert!(ann.validate_at(expires_at).is_err());

        prop_assert!(SignedAnnouncement::sign(&wrong_key, ann.clone()).is_err());

        let signed = SignedAnnouncement::sign(&key, ann)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(expires_at - 1).is_ok());
        prop_assert!(signed.verify_at(expires_at).is_err());

        let bytes = signed
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);

        let decoded = SignedAnnouncement::from_bytes(&bytes)
            .map_err(|err| TestCaseError::fail(format!("from_bytes failed: {err}")))?;
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        let mut tampered = decoded;
        tampered.signature[flip_idx] ^= 1u8 << flip_bit;
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn announcement_validation_rejects_caps_lifetime_and_ip_relays(
        seed in bytes32_strategy(),
        issued_at in 1_000u64..1_000_000u64,
        over_lifetime in 1u64..10_000u64,
        octets in prop::array::uniform4(any::<u8>()),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let base = Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "world".to_owned(),
            description: "desc".to_owned(),
            subject: Subject::Program { content_hash: seed },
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
        long_desc.description = "b".repeat(MAX_DESCRIPTION_CHARS + 1);
        prop_assert!(long_desc.validate().is_err());

        let mut too_many_tags = base.clone();
        too_many_tags.tags = vec!["t".to_owned(); MAX_TAGS + 1];
        prop_assert!(too_many_tags.validate().is_err());

        let mut long_tag = base.clone();
        long_tag.tags = vec!["x".repeat(MAX_TAG_CHARS + 1)];
        prop_assert!(long_tag.validate().is_err());

        let mut zero_life = base.clone();
        zero_life.expires_at = issued_at;
        prop_assert!(zero_life.validate().is_err());

        let mut over_life = base.clone();
        over_life.expires_at = issued_at + MAX_LIFETIME_SECONDS + over_lifetime;
        prop_assert!(over_life.validate().is_err());

        let mut ip_relay = base.clone();
        ip_relay.subject = Subject::Endpoint {
            node_id: seed,
            relay: Some(format!(
                "https://{}.{}.{}.{}:443",
                octets[0], octets[1], octets[2], octets[3]
            )),
        };
        prop_assert!(ip_relay.validate().is_err());

        let mut no_scheme_relay = base;
        no_scheme_relay.subject = Subject::Endpoint {
            node_id: seed,
            relay: Some("relay.example.com".to_owned()),
        };
        prop_assert!(no_scheme_relay.validate().is_err());

        let oversized = vec![0u8; MAX_PACKET_BYTES + 1];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
    }

    #[test]
    fn announcement_accepts_after_enforces_same_world_and_strict_seq_monotonicity(
        world_a in bytes32_strategy(),
        world_b in bytes32_strategy(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
    ) {
        prop_assume!(world_a != world_b);

        let make = |world_id: [u8; 32], seq: u64| Announcement {
            world_id,
            name: "w".to_owned(),
            description: String::new(),
            subject: Subject::Program { content_hash: world_id },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Unlisted,
            issued_at: 100,
            expires_at: 200,
            seq,
            facts_hash: None,
        };

        let prev = make(world_a, seq_prev);
        let same_world_next = make(world_a, seq_next);
        let diff_world_next = make(world_b, seq_next);

        prop_assert!(same_world_next.accepts_after(None).is_ok());
        prop_assert_eq!(same_world_next.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);
        prop_assert!(diff_world_next.accepts_after(Some(&prev)).is_err());
    }
}
