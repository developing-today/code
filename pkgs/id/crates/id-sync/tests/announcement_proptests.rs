//! Property-based tests for `id_sync::announcement`.
//!
//! Covers signing, strict verification, CBOR `to_bytes`/`from_bytes`
//! round-trips, tamper detection, world-key mismatch refusal, field-cap and
//! lifetime bounds, `validate_at`/`verify_at` expiry boundaries,
//! `accepts_after` monotonicity, and packet-budget enforcement.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use proptest::prelude::*;

fn distinct_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    seed[0] = seed[0].wrapping_add(bump);
    seed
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

fn base_announcement(
    world_sk: &SigningKey,
    subject: Subject,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> Announcement {
    Announcement {
        world_id: world_sk.verifying_key().to_bytes(),
        name: String::from("harbor"),
        description: String::from("a quiet world"),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec![String::from("calm")],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn prop_sign_verify_cbor_round_trip_and_tamper_detection(
        seed in any::<[u8; 32]>(),
        node_or_hash in any::<[u8; 32]>(),
        is_program in any::<bool>(),
        name in "[a-zA-Z0-9 _-]{0,32}",
        description in "[a-zA-Z0-9 _-]{0,80}",
        tags in prop::collection::vec("[a-z0-9-]{1,16}", 0..=4),
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
        flip_idx in 0usize..64usize,
        flip_bit in 0u8..8u8,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let subject = if is_program {
            Subject::Program {
                content_hash: node_or_hash,
            }
        } else {
            Subject::Endpoint {
                node_id: node_or_hash,
                relay: None,
            }
        };
        let ann = Announcement {
            world_id: sk.verifying_key().to_bytes(),
            name,
            description,
            subject,
            occupancy,
            tags,
            visibility,
            issued_at,
            expires_at: issued_at + lifetime,
            seq,
            facts_hash,
        };
        let signed = SignedAnnouncement::sign(&sk, ann);
        prop_assert!(signed.is_ok());
        if let Ok(s) = signed {
            prop_assert!(s.verify().is_ok());
            prop_assert!(s.verify_at(issued_at).is_ok());

            let encoded = s.to_bytes();
            prop_assert!(encoded.is_ok());
            if let Ok(bytes) = encoded {
                prop_assert!(bytes.len() <= MAX_PACKET_BYTES);
                let decoded = SignedAnnouncement::from_bytes(&bytes);
                prop_assert!(decoded.is_ok());
                if let Ok(d) = decoded {
                    prop_assert_eq!(&d, &s);
                    prop_assert!(d.verify().is_ok());
                }
            }

            let mut tampered = s;
            tampered.signature[flip_idx] ^= 1u8 << flip_bit;
            prop_assert!(tampered.verify().is_err());
        }
    }

    #[test]
    fn prop_sign_rejects_mismatched_world_key(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let world_sk = SigningKey::from_bytes(&seed);
        let other_sk = SigningKey::from_bytes(&distinct_seed(seed, 1));
        prop_assume!(world_sk.verifying_key() != other_sk.verifying_key());

        let ann = base_announcement(
            &world_sk,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            issued_at + 60,
            1,
        );
        prop_assert!(SignedAnnouncement::sign(&other_sk, ann).is_err());
    }

    #[test]
    fn prop_validate_rejects_field_caps_and_invalid_lifetimes(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        over_life in 1u64..=10_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let valid = base_announcement(
            &sk,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            issued_at + 60,
            1,
        );
        prop_assert!(valid.validate().is_ok());

        let mut long_name = valid.clone();
        long_name.name = "a".repeat(MAX_NAME_CHARS + 1);
        prop_assert!(long_name.validate().is_err());

        let mut long_desc = valid.clone();
        long_desc.description = "b".repeat(MAX_DESCRIPTION_CHARS + 1);
        prop_assert!(long_desc.validate().is_err());

        let mut many_tags = valid.clone();
        many_tags.tags = vec![String::from("t"); MAX_TAGS + 1];
        prop_assert!(many_tags.validate().is_err());

        let mut long_tag = valid.clone();
        long_tag.tags = vec!["x".repeat(MAX_TAG_CHARS + 1)];
        prop_assert!(long_tag.validate().is_err());

        let mut zero_life = valid.clone();
        zero_life.expires_at = issued_at;
        prop_assert!(zero_life.validate().is_err());

        let mut inverted = valid.clone();
        inverted.expires_at = issued_at - 1;
        prop_assert!(inverted.validate().is_err());

        let mut too_long = valid;
        too_long.expires_at = issued_at + MAX_LIFETIME_SECONDS + over_life;
        prop_assert!(too_long.validate().is_err());
    }

    #[test]
    fn prop_validate_at_and_verify_at_enforce_expiry_boundary(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        past in 0u64..=10_000u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let expires_at = issued_at + lifetime;
        let ann = base_announcement(
            &sk,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            expires_at,
            1,
        );
        prop_assert!(ann.validate_at(expires_at - 1).is_ok());
        prop_assert!(ann.validate_at(expires_at + past).is_err());

        let signed = SignedAnnouncement::sign(&sk, ann);
        prop_assert!(signed.is_ok());
        if let Ok(s) = signed {
            prop_assert!(s.verify_at(expires_at - 1).is_ok());
            prop_assert!(s.verify_at(expires_at + past).is_err());
        }
    }

    #[test]
    fn prop_accepts_after_enforces_same_world_and_strictly_increasing_seq(
        seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq1 in 0u64..=1_000_000u64,
        seq2 in 0u64..=1_000_000u64,
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let sk1 = SigningKey::from_bytes(&seed);
        let sk2 = SigningKey::from_bytes(&distinct_seed(seed, 1));
        prop_assume!(sk1.verifying_key() != sk2.verifying_key());

        let a1 = base_announcement(
            &sk1,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            issued_at + 60,
            seq1,
        );
        let a2 = base_announcement(
            &sk1,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            issued_at + 60,
            seq2,
        );
        let other = base_announcement(
            &sk2,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            issued_at + 60,
            seq1.saturating_add(1),
        );

        prop_assert!(a1.accepts_after(None).is_ok());
        prop_assert_eq!(a2.accepts_after(Some(&a1)).is_ok(), seq2 > seq1);
        prop_assert!(other.accepts_after(Some(&a1)).is_err());
    }

    #[test]
    fn prop_from_bytes_rejects_over_budget_payloads(
        extra in 1usize..=64usize,
        fill in any::<u8>(),
    ) {
        let buf = vec![fill; MAX_PACKET_BYTES + extra];
        prop_assert!(SignedAnnouncement::from_bytes(&buf).is_err());
    }
}
