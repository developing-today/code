#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_sync::announcement` (Run 177).
//!
//! Covers field-cap validation (`MAX_NAME_CHARS`, `MAX_DESCRIPTION_CHARS`,
//! `MAX_TAGS`, `MAX_TAG_CHARS`, `MAX_RELAY_CHARS`), lifetime bounds
//! (`1..=MAX_LIFETIME_SECONDS`), expiry at `now >= expires_at`, per-world
//! monotonic sequence checks (`accepts_after`), ed25519 sign/verify/tamper
//! detection, CBOR packet budget (`MAX_PACKET_BYTES`) round-trip, raw IPv4
//! relay-hint refusal, and optional `facts_hash` omission stability.
//!
//! Refs #10705, #1069, #4406.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_RELAY_CHARS, MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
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
        (
            any::<[u8; 32]>(),
            prop::option::of(r"[a-z]{3,10}\.[a-z]{2,6}".prop_map(|h| format!("https://{h}/relay"))),
        )
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn make_valid_announcement(
    world_id: [u8; 32],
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
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_announcement_roundtrips_and_rejects_tamper_or_wrong_key(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{0,32}",
        description in "[a-zA-Z0-9 _.-]{0,80}",
        subject in arb_subject(),
        occupancy in arb_occupancy(),
        tags in prop::collection::vec("[a-z0-9-]{1,12}", 0..=4),
        visibility in arb_visibility(),
        issued_at in 1_000_000u64..=2_000_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
        sig_flip_idx in 0usize..64,
        sig_flip_mask in 1u8..=u8::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let world_id = key.verifying_key().to_bytes();
        let ann = make_valid_announcement(
            world_id,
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

        prop_assert!(ann.validate().is_ok());
        prop_assert!(ann.validate_at(ann.expires_at.saturating_sub(1)).is_ok());
        prop_assert!(ann.validate_at(ann.expires_at).is_err());

        let signed = SignedAnnouncement::sign(&key, ann.clone()).unwrap();
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(ann.expires_at.saturating_sub(1)).is_ok());
        prop_assert!(signed.verify_at(ann.expires_at).is_err());

        let wire = signed.to_bytes().unwrap();
        prop_assert!(wire.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        // Flipping any bit in the signature must fail strict verification.
        let mut tampered = signed;
        tampered.signature[sig_flip_idx] ^= sig_flip_mask;
        prop_assert!(tampered.verify().is_err());

        // Signing with a mismatched key must fail at sign time.
        let other_key = SigningKey::from_bytes(&other_seed);
        if other_key.verifying_key().to_bytes() != world_id {
            prop_assert!(SignedAnnouncement::sign(&other_key, ann).is_err());
        }
    }

    #[test]
    fn field_caps_lifetime_and_raw_ipv4_relay_are_enforced(
        key_seed in any::<[u8; 32]>(),
        issued_at in 1_000_000u64..=2_000_000_000u64,
        extra_lifetime in 1u64..=86_400u64,
        octets in any::<[u8; 4]>(),
        port in 1u16..=u16::MAX,
    ) {
        let world_id = SigningKey::from_bytes(&key_seed).verifying_key().to_bytes();
        let base = make_valid_announcement(
            world_id,
            "ok".to_owned(),
            "desc".to_owned(),
            Subject::Program {
                content_hash: [1u8; 32],
            },
            Occupancy::HasRoom,
            vec![],
            Visibility::Listed,
            issued_at,
            3600,
            1,
            None,
        );

        // Name cap
        let mut bad_name = base.clone();
        bad_name.name = "a".repeat(MAX_NAME_CHARS + 1);
        prop_assert!(bad_name.validate().is_err());

        // Description cap
        let mut bad_desc = base.clone();
        bad_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + 1);
        prop_assert!(bad_desc.validate().is_err());

        // Tag count cap
        let mut too_many_tags = base.clone();
        too_many_tags.tags = vec!["t".to_owned(); MAX_TAGS + 1];
        prop_assert!(too_many_tags.validate().is_err());

        // Tag char cap
        let mut long_tag = base.clone();
        long_tag.tags = vec!["x".repeat(MAX_TAG_CHARS + 1)];
        prop_assert!(long_tag.validate().is_err());

        // Lifetime == 0 and lifetime > MAX_LIFETIME_SECONDS
        let mut zero_life = base.clone();
        zero_life.expires_at = zero_life.issued_at;
        prop_assert!(zero_life.validate().is_err());

        let mut over_life = base.clone();
        over_life.expires_at = over_life
            .issued_at
            .saturating_add(MAX_LIFETIME_SECONDS)
            .saturating_add(extra_lifetime);
        prop_assert!(over_life.validate().is_err());

        // Raw IPv4 relay hint and overlong relay hint must be rejected.
        let mut raw_ip_relay = base.clone();
        raw_ip_relay.subject = Subject::Endpoint {
            node_id: [2u8; 32],
            relay: Some(format!(
                "https://{}.{}.{}.{}:{port}",
                octets[0], octets[1], octets[2], octets[3]
            )),
        };
        prop_assert!(raw_ip_relay.validate().is_err());

        let mut overlong_relay = base;
        overlong_relay.subject = Subject::Endpoint {
            node_id: [2u8; 32],
            relay: Some(format!("https://{}.example.net", "r".repeat(MAX_RELAY_CHARS))),
        };
        prop_assert!(overlong_relay.validate().is_err());
    }

    #[test]
    fn accepts_after_enforces_same_world_and_strict_seq_advance(
        world_a in any::<[u8; 32]>(),
        world_b in any::<[u8; 32]>(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
    ) {
        let prev = make_valid_announcement(
            world_a,
            "w".to_owned(),
            String::new(),
            Subject::Program {
                content_hash: [0u8; 32],
            },
            Occupancy::HasRoom,
            vec![],
            Visibility::Unlisted,
            1_700_000_000,
            600,
            seq_prev,
            None,
        );
        let next_same = Announcement {
            seq: seq_next,
            ..prev.clone()
        };

        prop_assert!(next_same.accepts_after(None).is_ok());
        prop_assert_eq!(next_same.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);

        if world_b != world_a {
            let next_other = Announcement {
                world_id: world_b,
                seq: seq_prev.saturating_add(1),
                ..prev.clone()
            };
            prop_assert!(next_other.accepts_after(Some(&prev)).is_err());
        }
    }

    #[test]
    fn from_bytes_rejects_oversized_buffers(extra in 1usize..=64) {
        let buf = vec![0u8; MAX_PACKET_BYTES.saturating_add(extra)];
        prop_assert!(SignedAnnouncement::from_bytes(&buf).is_err());
    }
}
