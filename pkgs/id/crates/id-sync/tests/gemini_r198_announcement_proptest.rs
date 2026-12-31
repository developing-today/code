//! Property-based tests for `id_sync::announcement` construction caps,
//! sequence ordering, Ed25519 signing/verification, and CBOR packet round-trips
//! (Run 198, Refs #10705, Refs #18843).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_RELAY_CHARS, MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use proptest::prelude::*;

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

fn valid_subject_strategy() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), prop::option::of("[a-z0-9]{2,12}")).prop_map(|(node_id, sub)| {
            Subject::Endpoint {
                node_id,
                relay: sub.map(|s| format!("https://{s}.relay.example")),
            }
        }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

#[test]
fn announcement_constants_match_design_pins() {
    assert_eq!(MAX_NAME_CHARS, 64);
    assert_eq!(MAX_DESCRIPTION_CHARS, 200);
    assert_eq!(MAX_TAGS, 8);
    assert_eq!(MAX_TAG_CHARS, 32);
    assert_eq!(MAX_RELAY_CHARS, 200);
    assert_eq!(MAX_LIFETIME_SECONDS, 7 * 24 * 60 * 60);
    assert_eq!(MAX_PACKET_BYTES, 915);
}

proptest! {
    #[test]
    fn signed_announcement_cbor_roundtrip_verify_and_expiry_boundary(
        key_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{0,32}",
        description in "[a-zA-Z0-9 ._-]{0,64}",
        subject in valid_subject_strategy(),
        occupancy in occupancy_strategy(),
        tags in prop::collection::vec("[a-z0-9_-]{1,12}", 0..=4),
        visibility in visibility_strategy(),
        issued_at in 1u64..1_000_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let world_id = key.verifying_key().to_bytes();
        let expires_at = issued_at + lifetime;
        let ann = Announcement {
            world_id,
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

        let signed = SignedAnnouncement::sign(&key, ann)
            .map_err(|e| TestCaseError::fail(format!("sign failed: {e:#}")))?;
        let wire = signed
            .to_bytes()
            .map_err(|e| TestCaseError::fail(format!("to_bytes failed: {e:#}")))?;
        prop_assert!(wire.len() <= MAX_PACKET_BYTES);

        let decoded = SignedAnnouncement::from_bytes(&wire)
            .map_err(|e| TestCaseError::fail(format!("from_bytes failed: {e:#}")))?;
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
        prop_assert!(decoded.verify_at(expires_at - 1).is_ok());
        prop_assert!(decoded.verify_at(expires_at).is_err());

        // Tampering any signature bit must fail verification.
        let mut tampered = decoded;
        tampered.signature[0] ^= 0x01;
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn sign_rejects_mismatched_world_key_and_raw_ip_relays(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        ip_a in any::<u8>(),
        ip_b in any::<u8>(),
        ip_c in any::<u8>(),
        ip_d in any::<u8>(),
        issued_at in 100u64..1_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let world_id = key.verifying_key().to_bytes();

        // Raw IP relay hint must fail validation.
        let raw_ip_ann = Announcement {
            world_id,
            name: "world".to_owned(),
            description: "desc".to_owned(),
            subject: Subject::Endpoint {
                node_id: world_id,
                relay: Some(format!("https://{ip_a}.{ip_b}.{ip_c}.{ip_d}:443")),
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at + 60,
            seq: 1,
            facts_hash: None,
        };
        prop_assert!(raw_ip_ann.validate().is_err());

        // Lifetime of 0 or > MAX_LIFETIME_SECONDS must fail validation.
        let zero_ttl = Announcement {
            subject: Subject::Program { content_hash: world_id },
            expires_at: issued_at,
            ..raw_ip_ann.clone()
        };
        prop_assert!(zero_ttl.validate().is_err());

        let over_ttl = Announcement {
            subject: Subject::Program { content_hash: world_id },
            expires_at: issued_at + MAX_LIFETIME_SECONDS + 1,
            ..raw_ip_ann.clone()
        };
        prop_assert!(over_ttl.validate().is_err());

        // Mismatched signing key must be rejected at sign time.
        if other_seed != key_seed {
            let other_key = SigningKey::from_bytes(&other_seed);
            let valid_ann = Announcement {
                subject: Subject::Program { content_hash: world_id },
                ..raw_ip_ann
            };
            prop_assert!(SignedAnnouncement::sign(&other_key, valid_ann).is_err());
        }
    }

    #[test]
    fn accepts_after_enforces_same_world_and_strictly_increasing_seq(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seq_prev in 0u64..1_000_000u64,
        seq_next in 0u64..1_000_000u64,
    ) {
        let world_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let world_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let make = |world_id, seq| Announcement {
            world_id,
            name: "n".to_owned(),
            description: "d".to_owned(),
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
        let next_same = make(world_a, seq_next);
        prop_assert!(next_same.accepts_after(None).is_ok());
        prop_assert_eq!(next_same.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);

        if world_b != world_a {
            let next_other = make(world_b, seq_prev + 1);
            prop_assert!(next_other.accepts_after(Some(&prev)).is_err());
        }
    }

    #[test]
    fn from_bytes_rejects_oversized_buffers(extra in 1usize..=256usize) {
        let oversized = vec![0u8; MAX_PACKET_BYTES + extra];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
    }
}
