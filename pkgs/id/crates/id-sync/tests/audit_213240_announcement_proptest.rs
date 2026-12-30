//! Property-based tests for `id_sync::announcement` (#10705, #10706).
//!
//! Producer audit batch: Run 209 (`id-sync-audit-213240-announcement-v1`).
//! Statically audited; awaits consumer compilation and execution.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree; // for Tree::current() below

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
            prop::option::of("[a-z]{3,8}".prop_map(|h| format!("https://{h}.example.net/"))),
        )
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn arb_valid_announcement(key_seed: [u8; 32]) -> impl Strategy<Value = Announcement> {
    let world_id = SigningKey::from_bytes(&key_seed).verifying_key().to_bytes();
    (
        "[a-zA-Z0-9 _-]{0,32}",
        "[a-zA-Z0-9 _-]{0,64}",
        arb_subject(),
        arb_occupancy(),
        prop::collection::vec("[a-z0-9-]{1,12}", 0..=MAX_TAGS),
        arb_visibility(),
        0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS),
        1_u64..=MAX_LIFETIME_SECONDS,
        any::<u64>(),
        prop::option::of(any::<[u8; 32]>()),
    )
        .prop_map(
            move |(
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
            )| Announcement {
                world_id,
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
            },
        )
}

proptest! {
    #[test]
    fn prop_signed_announcement_roundtrip_verify_and_expiry(
        key_seed in any::<[u8; 32]>(),
        now_offset in 0_u64..=(MAX_LIFETIME_SECONDS + 100),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let ann = Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "harbor".to_owned(),
            description: "quiet world".to_owned(),
            subject: Subject::Program {
                content_hash: key_seed,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["calm".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 1_000,
            expires_at: 1_000 + 3_600,
            seq: 1,
            facts_hash: None,
        };
        let signed = SignedAnnouncement::sign(&key, ann.clone()).expect("valid signs");
        let packet = signed.to_bytes().expect("fits packet budget");
        prop_assert!(packet.len() <= MAX_PACKET_BYTES);

        let decoded = SignedAnnouncement::from_bytes(&packet).expect("packet decodes");
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        let now = ann.issued_at.saturating_add(now_offset);
        if now < ann.expires_at {
            prop_assert!(decoded.verify_at(now).is_ok());
        } else {
            prop_assert!(decoded.verify_at(now).is_err());
        }
    }

    #[test]
    fn prop_arbitrary_valid_announcement_sign_verify_and_tamper(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        flip_idx in any::<usize>(),
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);

        let mut runner = proptest::test_runner::TestRunner::deterministic();
        let ann = arb_valid_announcement(key_seed)
            .new_tree(&mut runner)
            .expect("tree builds")
            .current();

        // Wrong signing key is refused at sign time.
        prop_assert!(SignedAnnouncement::sign(&other, ann.clone()).is_err());

        let signed = SignedAnnouncement::sign(&key, ann).expect("world key signs");
        prop_assert!(signed.verify().is_ok());

        // Signature bit-flip fails strict verification.
        let mut tampered = signed;
        tampered.signature[flip_idx % 64] ^= 0x01;
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn prop_validation_caps_and_lifetime_bounds(
        issued_at in 0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS - 10),
        extra_life in 1_u64..=10_u64,
        ipv4 in any::<[u8; 4]>(),
    ) {
        let base = Announcement {
            world_id: [1_u8; 32],
            name: "a".repeat(MAX_NAME_CHARS),
            description: "b".repeat(MAX_DESCRIPTION_CHARS),
            subject: Subject::Endpoint {
                node_id: [2_u8; 32],
                relay: Some("https://relay.example.net/".to_owned()),
            },
            occupancy: Occupancy::NearFull,
            tags: vec!["t".repeat(MAX_TAG_CHARS); MAX_TAGS],
            visibility: Visibility::Unlisted,
            issued_at,
            expires_at: issued_at + MAX_LIFETIME_SECONDS,
            seq: 0,
            facts_hash: None,
        };
        prop_assert!(base.validate().is_ok());

        // Name too long
        let mut bad_name = base.clone();
        bad_name.name.push('x');
        prop_assert!(bad_name.validate().is_err());

        // Description too long
        let mut bad_desc = base.clone();
        bad_desc.description.push('x');
        prop_assert!(bad_desc.validate().is_err());

        // Too many tags
        let mut too_many_tags = base.clone();
        too_many_tags.tags.push("z".to_owned());
        prop_assert!(too_many_tags.validate().is_err());

        // Tag too long
        let mut long_tag = base.clone();
        long_tag.tags[0].push('z');
        prop_assert!(long_tag.validate().is_err());

        // Zero lifetime rejected
        let mut zero_life = base.clone();
        zero_life.expires_at = issued_at;
        prop_assert!(zero_life.validate().is_err());

        // Over-max lifetime rejected
        let mut over_life = base.clone();
        over_life.expires_at = issued_at + MAX_LIFETIME_SECONDS + extra_life;
        prop_assert!(over_life.validate().is_err());

        // Raw IPv4 relay hint rejected
        let mut ip_relay = base;
        ip_relay.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(format!(
                "https://{}.{}.{}.{}:443/",
                ipv4[0], ipv4[1], ipv4[2], ipv4[3]
            )),
        };
        prop_assert!(ip_relay.validate().is_err());
    }

    #[test]
    fn prop_accepts_after_requires_same_world_and_strictly_higher_seq(
        world_a in any::<[u8; 32]>(),
        world_b in any::<[u8; 32]>(),
        seq_a in any::<u64>(),
        seq_b in any::<u64>(),
    ) {
        let make = |world_id, seq| Announcement {
            world_id,
            name: "w".to_owned(),
            description: String::new(),
            subject: Subject::Program {
                content_hash: [0_u8; 32],
            },
            occupancy: Occupancy::Full,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: 10,
            expires_at: 20,
            seq,
            facts_hash: None,
        };
        let prev = make(world_a, seq_a);
        let next = make(world_b, seq_b);

        prop_assert!(next.accepts_after(None).is_ok());
        let expected_ok = world_a == world_b && seq_b > seq_a;
        prop_assert_eq!(next.accepts_after(Some(&prev)).is_ok(), expected_ok);
    }

    #[test]
    fn prop_from_bytes_rejects_oversized_packets(extra in 1_usize..=128_usize) {
        let oversized = vec![0_u8; MAX_PACKET_BYTES + extra];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
    }
}
