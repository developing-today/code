//! Run 51 cross-module property tests for `announcement` and `receive_budget` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_TAG_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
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
            prop_oneof![
                Just(None),
                Just(Some("https://relay.example.org".to_owned())),
                Just(Some("https://relay-eu.example.net/v1".to_owned())),
            ],
        )
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn make_announcement(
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
    fn signed_announcement_roundtrip_and_budget_accounting(
        key_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,32}",
        description in "[a-zA-Z0-9 _.,-]{0,64}",
        subject in arb_subject(),
        occupancy in arb_occupancy(),
        tags in prop::collection::vec("[a-z0-9_-]{1,12}", 0..=4),
        visibility in arb_visibility(),
        issued_at in 1_000_000u64..1_000_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let ann = make_announcement(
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
        prop_assert!(ann.name.chars().count() <= MAX_NAME_CHARS);
        prop_assert!(ann.description.chars().count() <= MAX_DESCRIPTION_CHARS);
        prop_assert!(ann.tags.len() <= MAX_TAGS);
        prop_assert!(ann.tags.iter().all(|t| t.chars().count() <= MAX_TAG_CHARS));

        let signed = SignedAnnouncement::sign(&key, ann).expect("valid announcement signs");
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(issued_at + lifetime - 1).is_ok());
        prop_assert!(signed.verify_at(issued_at + lifetime).is_err());

        let bytes = signed.to_bytes().expect("packet fits budget");
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&bytes).expect("packet decodes");
        prop_assert_eq!(decoded, signed);

        let pkt_bytes = u64::try_from(bytes.len()).expect("usize fits u64");
        let mut budget = ReceiveBudget::new(1, pkt_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        // Exact fit succeeds and exhausts both dimensions.
        prop_assert!(budget.accept_recorded(1, pkt_bytes, &mut metrics).is_ok());
        prop_assert_eq!(budget.remaining_objects(), 0);
        prop_assert_eq!(budget.remaining_bytes(), 0);
        prop_assert!(budget.is_exhausted());
        prop_assert_eq!(metrics.total_pauses(), 0);

        // Next unit fails closed with ObjectLimit before ByteLimit.
        let err = budget.accept_recorded(1, pkt_bytes, &mut metrics);
        prop_assert_eq!(err, Err(ReceivePause::ObjectLimit));
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 0);
        prop_assert_eq!(metrics.total_pauses(), 1);
    }

    #[test]
    fn announcement_sequence_monotonicity_and_world_isolation(
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
        seq_a in any::<u64>(),
        seq_b in any::<u64>(),
        issued_at in 1_000u64..100_000u64,
    ) {
        let key_a = SigningKey::from_bytes(&key_seed_a);
        let key_b = SigningKey::from_bytes(&key_seed_b);
        let prev = make_announcement(
            &key_a,
            "world-a".to_owned(),
            "desc".to_owned(),
            Subject::Program { content_hash: [1u8; 32] },
            Occupancy::HasRoom,
            vec![],
            Visibility::Listed,
            issued_at,
            60,
            seq_a,
            None,
        );
        let next_same_world = make_announcement(
            &key_a,
            "world-a".to_owned(),
            "desc".to_owned(),
            Subject::Program { content_hash: [2u8; 32] },
            Occupancy::NearFull,
            vec![],
            Visibility::Listed,
            issued_at,
            60,
            seq_b,
            None,
        );

        prop_assert!(next_same_world.accepts_after(None).is_ok());
        if seq_b > seq_a {
            prop_assert!(next_same_world.accepts_after(Some(&prev)).is_ok());
        } else {
            prop_assert!(next_same_world.accepts_after(Some(&prev)).is_err());
        }

        if key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes() {
            let other_world = make_announcement(
                &key_b,
                "world-b".to_owned(),
                "desc".to_owned(),
                Subject::Program { content_hash: [3u8; 32] },
                Occupancy::Full,
                vec![],
                Visibility::Unlisted,
                issued_at,
                60,
                seq_a.saturating_add(1),
                None,
            );
            prop_assert!(other_world.accepts_after(Some(&prev)).is_err());
        }
    }

    #[test]
    fn announcement_wrong_key_or_tampered_sig_rejected(
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
        flip_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        let key_a = SigningKey::from_bytes(&key_seed_a);
        let key_b = SigningKey::from_bytes(&key_seed_b);
        let ann = make_announcement(
            &key_a,
            "alpha".to_owned(),
            "desc".to_owned(),
            Subject::Program { content_hash: [7u8; 32] },
            Occupancy::HasRoom,
            vec!["tag1".to_owned()],
            Visibility::Listed,
            10_000,
            300,
            1,
            None,
        );
        if key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes() {
            prop_assert!(SignedAnnouncement::sign(&key_b, ann.clone()).is_err());
        }
        let mut signed = SignedAnnouncement::sign(&key_a, ann).expect("valid sign");
        signed.signature[flip_idx] ^= flip_mask;
        prop_assert!(signed.verify().is_err());
    }

    #[test]
    fn receive_budget_fail_closed_and_precedence(
        max_objects in 0u64..100u64,
        max_bytes in 0u64..10_000u64,
        req_objects in 0u64..150u64,
        req_bytes in 0u64..15_000u64,
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let res = budget.accept_recorded(req_objects, req_bytes, &mut metrics);

        if req_objects > max_objects {
            prop_assert_eq!(res, Err(ReceivePause::ObjectLimit));
            prop_assert_eq!(budget.remaining_objects(), max_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes);
            prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);
            prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 0);
        } else if req_bytes > max_bytes {
            prop_assert_eq!(res, Err(ReceivePause::ByteLimit));
            prop_assert_eq!(budget.remaining_objects(), max_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes);
            prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 0);
            prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), 1);
        } else {
            prop_assert_eq!(res, Ok(()));
            prop_assert_eq!(budget.remaining_objects(), max_objects - req_objects);
            prop_assert_eq!(budget.remaining_bytes(), max_bytes - req_bytes);
            prop_assert_eq!(metrics.total_pauses(), 0);
        }
        prop_assert_eq!(
            metrics.total_pauses(),
            metrics.object_limit.saturating_add(metrics.byte_limit)
        );
    }
}
