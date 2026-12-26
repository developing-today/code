//! Property-based tests for `id_sync::announcement` validation, signing,
//! CBOR packet round-trips, sequence monotonicity, and budget enforcement.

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

fn arb_relay() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        "[a-z][a-z0-9]{1,10}".prop_map(|label| Some(format!("https://{label}.relay.example/"))),
    ]
}

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), arb_relay()).prop_map(|(node_id, relay)| Subject::Endpoint {
            node_id,
            relay,
        }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn build_valid_announcement(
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

    #[test]
    fn signed_announcement_round_trips_and_verifies_within_budget(
        key_bytes in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{0,32}",
        description in "[a-zA-Z0-9 .,_-]{0,80}",
        subject in arb_subject(),
        occupancy in arb_occupancy(),
        tags in prop::collection::vec("[a-z0-9_-]{1,12}", 0..=MAX_TAGS),
        visibility in arb_visibility(),
        issued_at in 1_000_000_u64..2_000_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in proptest::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let ann = build_valid_announcement(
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
        ann.validate().unwrap();
        let signed = SignedAnnouncement::sign(&key, ann).unwrap();
        signed.verify().unwrap();
        signed.verify_at(issued_at).unwrap();
        signed.verify_at(signed.announcement.expires_at - 1).unwrap();
        prop_assert!(signed.verify_at(signed.announcement.expires_at).is_err());

        let wire = signed.to_bytes().unwrap();
        prop_assert!(wire.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&wire).unwrap();
        prop_assert_eq!(decoded, signed);
    }

    #[test]
    fn foreign_key_signing_and_body_tampering_are_refused(
        key_a_bytes in any::<[u8; 32]>(),
        key_b_bytes in any::<[u8; 32]>(),
        issued_at in 1_000_u64..1_000_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in 0_u64..u64::MAX,
        extra_hash in any::<[u8; 32]>(),
    ) {
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);
        let ann = build_valid_announcement(
            &key_a,
            "world".to_owned(),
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

        let signed = SignedAnnouncement::sign(&key_a, ann).unwrap();
        let mut tampered_seq = signed.clone();
        tampered_seq.announcement.seq = seq.wrapping_add(1);
        prop_assert!(tampered_seq.verify().is_err());

        let mut tampered_facts = signed;
        tampered_facts.announcement.facts_hash = Some(extra_hash);
        prop_assert!(tampered_facts.verify().is_err());
    }

    #[test]
    fn accepts_after_enforces_strict_seq_monotonicity_per_world(
        key_a_bytes in any::<[u8; 32]>(),
        key_b_bytes in any::<[u8; 32]>(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
    ) {
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);
        let prev = build_valid_announcement(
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
    }

    #[test]
    fn validation_rejects_boundary_violations_and_raw_ip_relays(
        key_bytes in any::<[u8; 32]>(),
        issued_at in 10_000_u64..1_000_000_000_u64,
        excess in 1_usize..16_usize,
        ipv4 in (1_u8..=254_u8, 0_u8..=255_u8, 0_u8..=255_u8, 1_u8..=254_u8),
        port in 1_u16..=65535_u16,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let base = build_valid_announcement(
            &key,
            "ok".to_owned(),
            "ok".to_owned(),
            Subject::Endpoint {
                node_id: [3_u8; 32],
                relay: Some("https://relay.example.net/".to_owned()),
            },
            Occupancy::NearFull,
            vec!["a".to_owned()],
            Visibility::Listed,
            issued_at,
            3_600,
            1,
            None,
        );

        let mut bad_name = base.clone();
        bad_name.name = "n".repeat(MAX_NAME_CHARS + excess);
        prop_assert!(bad_name.validate().is_err());

        let mut bad_desc = base.clone();
        bad_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + excess);
        prop_assert!(bad_desc.validate().is_err());

        let mut bad_tag_count = base.clone();
        bad_tag_count.tags = (0..(MAX_TAGS + excess)).map(|i| format!("t{i}")).collect();
        prop_assert!(bad_tag_count.validate().is_err());

        let mut bad_tag_len = base.clone();
        bad_tag_len.tags = vec!["x".repeat(MAX_TAG_CHARS + excess)];
        prop_assert!(bad_tag_len.validate().is_err());

        let mut bad_relay_len = base.clone();
        let host = "a".repeat(MAX_RELAY_CHARS);
        bad_relay_len.subject = Subject::Endpoint {
            node_id: [3_u8; 32],
            relay: Some(format!("https://{host}.example/")),
        };
        prop_assert!(bad_relay_len.validate().is_err());

        let mut raw_ip = base.clone();
        raw_ip.subject = Subject::Endpoint {
            node_id: [3_u8; 32],
            relay: Some(format!("https://{}.{}.{}.{}:{port}/", ipv4.0, ipv4.1, ipv4.2, ipv4.3)),
        };
        prop_assert!(raw_ip.validate().is_err());

        let mut zero_life = base.clone();
        zero_life.expires_at = issued_at;
        prop_assert!(zero_life.validate().is_err());

        let mut over_life = base;
        over_life.expires_at = issued_at + MAX_LIFETIME_SECONDS + 1;
        prop_assert!(over_life.validate().is_err());
    }

    #[test]
    fn from_bytes_never_panics_and_rejects_over_budget_payloads(
        payload in prop::collection::vec(any::<u8>(), 0..=(MAX_PACKET_BYTES + 64)),
    ) {
        let res = SignedAnnouncement::from_bytes(&payload);
        if payload.len() > MAX_PACKET_BYTES {
            prop_assert!(res.is_err());
        }
    }
}
