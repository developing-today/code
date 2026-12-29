//! Property-based tests for `id_sync::announcement`.
//!
//! Run 97 (`id-sync-audit-053646-announcement-v1`) — strictly additive
//! invariants for `Announcement` validation, `validate_at`, `accepts_after`,
//! `encode_body`, and `SignedAnnouncement` Ed25519 sign/verify + CBOR round-trip.
//! Refs #10705, Refs #4406, Refs #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_RELAY_CHARS, MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use proptest::prelude::*;

fn bytes32(seed: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = seed;
    out[31] = seed.wrapping_mul(37).wrapping_add(13);
    out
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

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (
            any::<u8>(),
            prop::option::of(r"[a-z]{3,10}\.relay\.example")
        )
            .prop_map(|(n, host)| {
                Subject::Endpoint {
                    node_id: bytes32(n),
                    relay: host.map(|h| format!("https://{h}/")),
                }
            }),
        any::<u8>().prop_map(|h| Subject::Program {
            content_hash: bytes32(h),
        }),
    ]
}

fn make_valid_announcement(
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
    #[test]
    fn signed_announcement_cbor_roundtrip_and_tamper_rejection(
        key_seed in any::<u8>(),
        name in "[a-zA-Z0-9 _-]{0,32}",
        description in "[a-zA-Z0-9 ._-]{0,64}",
        subject in arb_subject(),
        occupancy in arb_occupancy(),
        tags in prop::collection::vec("[a-z0-9-]{1,12}", 0..=4),
        visibility in arb_visibility(),
        issued_at in 1u64..1_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<u8>().prop_map(bytes32)),
    ) {
        let key = SigningKey::from_bytes(&bytes32(key_seed));
        let ann = make_valid_announcement(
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
        prop_assert!(ann.validate().is_ok());
        prop_assert!(ann.validate_at(issued_at).is_ok());
        prop_assert!(ann.validate_at(ann.expires_at).is_err());

        let body1 = ann.encode_body().unwrap();
        let body2 = ann.encode_body().unwrap();
        prop_assert_eq!(body1, body2);

        let signed = SignedAnnouncement::sign(&key, ann.clone()).unwrap();
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(ann.expires_at).is_err());

        let wire = signed.to_bytes().unwrap();
        prop_assert!(wire.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        // Flipping a signature bit fails verify()
        let mut bad_sig = signed.clone();
        bad_sig.signature[0] ^= 0x01;
        prop_assert!(bad_sig.verify().is_err());

        // Mutating seq after signing fails verify()
        let mut bad_seq = signed;
        bad_seq.announcement.seq = bad_seq.announcement.seq.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());
    }

    #[test]
    fn announcement_validate_rejects_cap_and_relay_violations(
        key_seed in any::<u8>(),
        issued_at in 100u64..100_000u64,
        over_lifetime in (MAX_LIFETIME_SECONDS + 1)..=(MAX_LIFETIME_SECONDS + 100_000),
    ) {
        let key = SigningKey::from_bytes(&bytes32(key_seed));
        let base = make_valid_announcement(
            &key,
            "world".to_string(),
            "desc".to_string(),
            Subject::Program {
                content_hash: bytes32(5),
            },
            Occupancy::HasRoom,
            Vec::new(),
            Visibility::Listed,
            issued_at,
            60,
            1,
            None,
        );
        prop_assert!(base.validate().is_ok());

        // Name too long
        let mut a = base.clone();
        a.name = "a".repeat(MAX_NAME_CHARS + 1);
        prop_assert!(a.validate().is_err());

        // Description too long
        let mut a = base.clone();
        a.description = "d".repeat(MAX_DESCRIPTION_CHARS + 1);
        prop_assert!(a.validate().is_err());

        // Too many tags
        let mut a = base.clone();
        a.tags = vec!["t".to_string(); MAX_TAGS + 1];
        prop_assert!(a.validate().is_err());

        // Tag too long
        let mut a = base.clone();
        a.tags = vec!["t".repeat(MAX_TAG_CHARS + 1)];
        prop_assert!(a.validate().is_err());

        // Zero lifetime
        let mut a = base.clone();
        a.expires_at = a.issued_at;
        prop_assert!(a.validate().is_err());

        // Negative lifetime (expires before issued)
        let mut a = base.clone();
        a.expires_at = a.issued_at - 1;
        prop_assert!(a.validate().is_err());

        // Lifetime above ceiling
        let mut a = base.clone();
        a.expires_at = a.issued_at.saturating_add(over_lifetime);
        prop_assert!(a.validate().is_err());

        // Raw IP relay hint rejected
        let mut a = base.clone();
        a.subject = Subject::Endpoint {
            node_id: bytes32(9),
            relay: Some("https://127.0.0.1:443/".to_string()),
        };
        prop_assert!(a.validate().is_err());

        // Non-URL relay hint rejected
        let mut a = base.clone();
        a.subject = Subject::Endpoint {
            node_id: bytes32(9),
            relay: Some("relay.example.com".to_string()),
        };
        prop_assert!(a.validate().is_err());

        // Overlong relay hint rejected
        let mut a = base;
        a.subject = Subject::Endpoint {
            node_id: bytes32(9),
            relay: Some(format!("https://{}.example/", "r".repeat(MAX_RELAY_CHARS))),
        };
        prop_assert!(a.validate().is_err());
    }

    #[test]
    fn announcement_accepts_after_strictly_monotonic_per_world(
        world_a in any::<u8>(),
        world_b in any::<u8>(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&bytes32(world_a));
        let key_b = SigningKey::from_bytes(&bytes32(world_b));

        let prev = make_valid_announcement(
            &key_a,
            "w".to_string(),
            String::new(),
            Subject::Program {
                content_hash: bytes32(1),
            },
            Occupancy::HasRoom,
            Vec::new(),
            Visibility::Unlisted,
            100,
            60,
            seq_prev,
            None,
        );
        let next_same = make_valid_announcement(
            &key_a,
            "w".to_string(),
            String::new(),
            Subject::Program {
                content_hash: bytes32(2),
            },
            Occupancy::NearFull,
            Vec::new(),
            Visibility::Listed,
            110,
            60,
            seq_next,
            None,
        );
        prop_assert!(next_same.accepts_after(None).is_ok());
        prop_assert_eq!(next_same.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);

        if world_a != world_b {
            let next_diff = make_valid_announcement(
                &key_b,
                "w".to_string(),
                String::new(),
                Subject::Program {
                    content_hash: bytes32(3),
                },
                Occupancy::Full,
                Vec::new(),
                Visibility::Listed,
                110,
                60,
                seq_prev.saturating_add(1),
                None,
            );
            prop_assert!(next_diff.accepts_after(Some(&prev)).is_err());
        }
    }
}
