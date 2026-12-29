//! Property-based tests for `id_sync::announcement` validation, signing,
//! CBOR wire round-trips, sequence monotonicity, and packet-budget bounds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
            prop::option::of(r"[a-z]{1,12}\.example\.org".prop_map(|h| format!("https://{h}"))),
        )
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn build_valid_announcement(
    seed: [u8; 32],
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
) -> (SigningKey, Announcement) {
    let key = SigningKey::from_bytes(&seed);
    let world_id = key.verifying_key().to_bytes();
    let expires_at = issued_at.saturating_add(lifetime);
    let announcement = Announcement {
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
    (key, announcement)
}

proptest! {
    /// Any valid signed announcement within the packet budget round-trips
    /// losslessly through CBOR bytes, verifies before expiry, and fails at
    /// or after expiry.
    #[test]
    fn signed_announcement_round_trip_and_expiry_boundary(
        seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{0,32}",
        description in "[a-zA-Z0-9 _.-]{0,80}",
        subject in arb_subject(),
        occupancy in arb_occupancy(),
        tags in prop::collection::vec("[a-z0-9_-]{1,16}", 0..=4),
        visibility in arb_visibility(),
        issued_at in 0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS),
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let (key, ann) = build_valid_announcement(
            seed,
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
        ann.validate().unwrap();
        ann.validate_at(issued_at).unwrap();
        ann.validate_at(ann.expires_at - 1).unwrap();
        prop_assert!(ann.validate_at(ann.expires_at).is_err());

        let signed = SignedAnnouncement::sign(&key, ann.clone()).unwrap();
        signed.verify().unwrap();
        signed.verify_at(issued_at).unwrap();
        signed.verify_at(ann.expires_at - 1).unwrap();
        prop_assert!(signed.verify_at(ann.expires_at).is_err());

        let wire = signed.to_bytes().unwrap();
        prop_assert!(wire.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);
        decoded.verify().unwrap();
    }

    /// Flipping any single bit in the signature or mutating the sequence number
    /// after signing must always fail signature verification.
    #[test]
    fn signature_and_body_tampering_always_fail_verify(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9]{1,24}",
        issued_at in 0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS),
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        flip_idx in 0_usize..64,
        flip_bit in 0_u8..8,
    ) {
        let (key, ann) = build_valid_announcement(
            seed,
            name,
            String::from("desc"),
            Subject::Program { content_hash: seed },
            Occupancy::HasRoom,
            vec![String::from("tag")],
            Visibility::Listed,
            issued_at,
            lifetime,
            seq,
            None,
        );

        let wrong_key = SigningKey::from_bytes(&other_seed);
        if wrong_key.verifying_key().to_bytes() != ann.world_id {
            prop_assert!(SignedAnnouncement::sign(&wrong_key, ann.clone()).is_err());
        }

        let signed = SignedAnnouncement::sign(&key, ann).unwrap();

        let mut bad_sig = signed.clone();
        bad_sig.signature[flip_idx] ^= 1_u8 << flip_bit;
        prop_assert!(bad_sig.verify().is_err());

        let mut bad_body = signed;
        bad_body.announcement.seq = bad_body.announcement.seq.wrapping_add(1);
        prop_assert!(bad_body.verify().is_err());
    }

    /// Sequence acceptance enforces strict monotonicity per world_id and
    /// rejects cross-world replacement regardless of sequence ordering.
    #[test]
    fn sequence_rule_enforces_strict_monotonicity_per_world(
        world_a in any::<[u8; 32]>(),
        world_b in any::<[u8; 32]>(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
    ) {
        let mk = |world_id: [u8; 32], seq: u64| Announcement {
            world_id,
            name: String::from("world"),
            description: String::new(),
            subject: Subject::Program { content_hash: [0; 32] },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Unlisted,
            issued_at: 100,
            expires_at: 200,
            seq,
            facts_hash: None,
        };

        let prev = mk(world_a, seq_prev);
        let next_same = mk(world_a, seq_next);
        prop_assert!(next_same.accepts_after(None).is_ok());
        prop_assert_eq!(next_same.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);

        if world_a != world_b {
            let next_other = mk(world_b, seq_next);
            prop_assert!(next_other.accepts_after(Some(&prev)).is_err());
        }
    }

    /// Oversized field lengths, excessive lifetime, zero/inverted lifetime,
    /// raw-IP relay hints, and over-budget CBOR packets are all rejected.
    #[test]
    fn field_caps_lifetime_and_packet_budget_rejected(
        extra_name in 1_usize..=16,
        extra_desc in 1_usize..=16,
        extra_tags in 1_usize..=4,
        extra_tag_chars in 1_usize..=16,
        extra_relay_chars in 1_usize..=16,
        ip_a in any::<u8>(),
        ip_b in any::<u8>(),
        ip_c in any::<u8>(),
        ip_d in any::<u8>(),
        extra_packet_bytes in 1_usize..=64,
    ) {
        let base = Announcement {
            world_id: [1; 32],
            name: String::from("ok"),
            description: String::from("ok"),
            subject: Subject::Program { content_hash: [2; 32] },
            occupancy: Occupancy::NearFull,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: 1_000,
            expires_at: 1_000 + MAX_LIFETIME_SECONDS,
            seq: 1,
            facts_hash: None,
        };
        base.validate().unwrap();

        let mut bad_name = base.clone();
        bad_name.name = "a".repeat(MAX_NAME_CHARS + extra_name);
        prop_assert!(bad_name.validate().is_err());

        let mut bad_desc = base.clone();
        bad_desc.description = "b".repeat(MAX_DESCRIPTION_CHARS + extra_desc);
        prop_assert!(bad_desc.validate().is_err());

        let mut too_many_tags = base.clone();
        too_many_tags.tags = vec![String::from("t"); MAX_TAGS + extra_tags];
        prop_assert!(too_many_tags.validate().is_err());

        let mut long_tag = base.clone();
        long_tag.tags = vec!["x".repeat(MAX_TAG_CHARS + extra_tag_chars)];
        prop_assert!(long_tag.validate().is_err());

        let mut long_relay = base.clone();
        long_relay.subject = Subject::Endpoint {
            node_id: [3; 32],
            relay: Some(format!("https://{}", "r".repeat(MAX_RELAY_CHARS + extra_relay_chars))),
        };
        prop_assert!(long_relay.validate().is_err());

        let mut ip_relay = base.clone();
        ip_relay.subject = Subject::Endpoint {
            node_id: [3; 32],
            relay: Some(format!("https://{ip_a}.{ip_b}.{ip_c}.{ip_d}:443")),
        };
        prop_assert!(ip_relay.validate().is_err());

        let mut zero_life = base.clone();
        zero_life.expires_at = zero_life.issued_at;
        prop_assert!(zero_life.validate().is_err());

        let mut inverted_life = base.clone();
        inverted_life.expires_at = inverted_life.issued_at - 1;
        prop_assert!(inverted_life.validate().is_err());

        let mut over_life = base;
        over_life.expires_at = over_life.issued_at + MAX_LIFETIME_SECONDS + 1;
        prop_assert!(over_life.validate().is_err());

        let oversized_wire = vec![0_u8; MAX_PACKET_BYTES + extra_packet_bytes];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized_wire).is_err());
    }
}
