//! Property-based tests for `id_sync::announcement`.
//!
//! Covers Ed25519 signing/verification and CBOR packet round-trips within the
//! pkarr budget, field cap / lifetime / IPv4 relay validation errors, foreign
//! signing-key rejection and single-field tamper detection, per-world monotone
//! `accepts_after` sequence rules, over-budget/truncated CBOR rejection, and
//! strict JSON `deny_unknown_fields` deserialization.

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

fn valid_relay_strategy() -> impl Strategy<Value = Option<String>> {
    prop::option::of("[a-z][a-z0-9]{0,12}".prop_map(|h| format!("https://{h}.example.net/")))
}

fn valid_subject_strategy() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), valid_relay_strategy())
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

const fn next_occupancy(occ: Occupancy) -> Occupancy {
    match occ {
        Occupancy::HasRoom => Occupancy::NearFull,
        Occupancy::NearFull => Occupancy::Full,
        Occupancy::Full => Occupancy::HasRoom,
    }
}

const fn flip_visibility(vis: Visibility) -> Visibility {
    match vis {
        Visibility::Unlisted => Visibility::Listed,
        Visibility::Listed => Visibility::Unlisted,
    }
}

fn valid_announcement(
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
        expires_at: issued_at + lifetime,
        seq,
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_signed_announcement_roundtrips_cbor_and_verifies_within_lifetime(
        seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{0,48}",
        description in "[a-zA-Z0-9 _-]{0,96}",
        subject in valid_subject_strategy(),
        occupancy in occupancy_strategy(),
        tags in prop::collection::vec("[a-z0-9_-]{1,12}", 0..=4),
        visibility in visibility_strategy(),
        issued_at in 1u64..=(u64::MAX - MAX_LIFETIME_SECONDS - 10),
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let ann = valid_announcement(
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
        let expires_at = ann.expires_at;

        prop_assert!(ann.validate().is_ok());
        prop_assert!(ann.validate_at(issued_at).is_ok());
        prop_assert!(ann.validate_at(expires_at - 1).is_ok());
        prop_assert!(ann.validate_at(expires_at).is_err());

        let signed = SignedAnnouncement::sign(&key, ann);
        prop_assert!(signed.is_ok());
        if let Ok(s) = signed {
            prop_assert!(s.verify().is_ok());
            prop_assert!(s.verify_at(issued_at).is_ok());
            prop_assert!(s.verify_at(expires_at - 1).is_ok());
            prop_assert!(s.verify_at(expires_at).is_err());

            let encoded = s.to_bytes();
            prop_assert!(encoded.is_ok());
            if let Ok(bytes) = encoded {
                prop_assert!(bytes.len() <= MAX_PACKET_BYTES);
                let decoded = SignedAnnouncement::from_bytes(&bytes);
                prop_assert_eq!(decoded.ok(), Some(s));
            }
        }
    }

    #[test]
    fn prop_validation_rejects_caps_lifetime_and_ipv4_relay_violations(
        seed in any::<[u8; 32]>(),
        extra_chars in 1usize..=16,
        issued_at in 10u64..=(u64::MAX - MAX_LIFETIME_SECONDS - 100),
        octets in any::<[u8; 4]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let base = valid_announcement(
            &key,
            "ok".to_owned(),
            "ok".to_owned(),
            Subject::Program { content_hash: [1; 32] },
            Occupancy::HasRoom,
            vec!["tag".to_owned()],
            Visibility::Listed,
            issued_at,
            60,
            1,
            None,
        );
        prop_assert!(base.validate().is_ok());

        // Oversized name.
        let mut bad_name = base.clone();
        bad_name.name = "a".repeat(MAX_NAME_CHARS + extra_chars);
        prop_assert!(bad_name.validate().is_err());

        // Oversized description.
        let mut bad_desc = base.clone();
        bad_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + extra_chars);
        prop_assert!(bad_desc.validate().is_err());

        // Too many tags.
        let mut too_many_tags = base.clone();
        too_many_tags.tags = (0..(MAX_TAGS + extra_chars)).map(|i| format!("t{i}")).collect();
        prop_assert!(too_many_tags.validate().is_err());

        // Oversized individual tag.
        let mut bad_tag = base.clone();
        bad_tag.tags = vec!["t".repeat(MAX_TAG_CHARS + extra_chars)];
        prop_assert!(bad_tag.validate().is_err());

        // Zero lifetime, negative lifetime, and > MAX_LIFETIME_SECONDS.
        let mut zero_life = base.clone();
        zero_life.expires_at = issued_at;
        prop_assert!(zero_life.validate().is_err());

        let mut neg_life = base.clone();
        neg_life.expires_at = issued_at - 1;
        prop_assert!(neg_life.validate().is_err());

        let mut over_life = base.clone();
        over_life.expires_at = issued_at + MAX_LIFETIME_SECONDS + 1;
        prop_assert!(over_life.validate().is_err());

        // Raw IPv4 relay, schemeless relay, and oversized relay.
        let mut ip_relay = base.clone();
        ip_relay.subject = Subject::Endpoint {
            node_id: [2; 32],
            relay: Some(format!("https://{}.{}.{}.{}:8443/", octets[0], octets[1], octets[2], octets[3])),
        };
        prop_assert!(ip_relay.validate().is_err());

        let mut no_scheme = base.clone();
        no_scheme.subject = Subject::Endpoint {
            node_id: [2; 32],
            relay: Some("relay.example.net".to_owned()),
        };
        prop_assert!(no_scheme.validate().is_err());

        let mut long_relay = base;
        long_relay.subject = Subject::Endpoint {
            node_id: [2; 32],
            relay: Some(format!("https://{}.example/", "r".repeat(MAX_RELAY_CHARS))),
        };
        prop_assert!(long_relay.validate().is_err());
    }

    #[test]
    fn prop_foreign_key_rejected_and_single_field_tampering_breaks_verify(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        occupancy in occupancy_strategy(),
        visibility in visibility_strategy(),
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());

        let ann = valid_announcement(
            &key_a,
            "world".to_owned(),
            "desc".to_owned(),
            Subject::Program { content_hash: [4; 32] },
            occupancy,
            vec!["alpha".to_owned()],
            visibility,
            1_700_000_000,
            3_600,
            seq,
            facts_hash,
        );

        // Foreign signing key is rejected at sign time.
        prop_assert!(SignedAnnouncement::sign(&key_b, ann.clone()).is_err());

        let signed = SignedAnnouncement::sign(&key_a, ann);
        prop_assert!(signed.is_ok());
        if let Ok(s) = signed {
            let mut m_name = s.clone();
            m_name.announcement.name.push('!');
            prop_assert!(m_name.verify().is_err());

            let mut m_desc = s.clone();
            m_desc.announcement.description.push('!');
            prop_assert!(m_desc.verify().is_err());

            let mut m_occ = s.clone();
            m_occ.announcement.occupancy = next_occupancy(s.announcement.occupancy);
            prop_assert!(m_occ.verify().is_err());

            let mut m_vis = s.clone();
            m_vis.announcement.visibility = flip_visibility(s.announcement.visibility);
            prop_assert!(m_vis.verify().is_err());

            let mut m_seq = s.clone();
            m_seq.announcement.seq = s.announcement.seq.wrapping_add(1);
            prop_assert!(m_seq.verify().is_err());

            let mut m_facts = s.clone();
            m_facts.announcement.facts_hash = match s.announcement.facts_hash {
                Some(_) => None,
                None => Some([9; 32]),
            };
            prop_assert!(m_facts.verify().is_err());

            let mut m_sig = s;
            m_sig.signature[0] ^= 0x01;
            prop_assert!(m_sig.verify().is_err());
        }
    }

    #[test]
    fn prop_accepts_after_enforces_strictly_increasing_seq_per_world(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        prop_assume!(key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes());

        let prev = valid_announcement(
            &key_a,
            "a".to_owned(),
            String::new(),
            Subject::Program { content_hash: [0; 32] },
            Occupancy::HasRoom,
            Vec::new(),
            Visibility::Unlisted,
            1_000,
            60,
            seq_prev,
            None,
        );
        let same_world = valid_announcement(
            &key_a,
            "a".to_owned(),
            String::new(),
            Subject::Program { content_hash: [0; 32] },
            Occupancy::HasRoom,
            Vec::new(),
            Visibility::Unlisted,
            1_000,
            60,
            seq_next,
            None,
        );
        let other_world = valid_announcement(
            &key_b,
            "b".to_owned(),
            String::new(),
            Subject::Program { content_hash: [0; 32] },
            Occupancy::HasRoom,
            Vec::new(),
            Visibility::Unlisted,
            1_000,
            60,
            seq_next,
            None,
        );

        prop_assert!(same_world.accepts_after(None).is_ok());
        prop_assert_eq!(same_world.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);
        prop_assert!(other_world.accepts_after(Some(&prev)).is_err());
    }

    #[test]
    fn prop_from_bytes_rejects_over_budget_and_truncated_cbor(
        seed in any::<[u8; 32]>(),
        over_by in 1usize..=64,
        cut_ratio in 0usize..=99,
    ) {
        let oversized = vec![0_u8; MAX_PACKET_BYTES + over_by];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());

        let key = SigningKey::from_bytes(&seed);
        let ann = valid_announcement(
            &key,
            "trunc".to_owned(),
            "test".to_owned(),
            Subject::Program { content_hash: [7; 32] },
            Occupancy::NearFull,
            vec!["x".to_owned()],
            Visibility::Listed,
            1_700_000_000,
            120,
            5,
            None,
        );
        if let Ok(signed) = SignedAnnouncement::sign(&key, ann)
            && let Ok(bytes) = signed.to_bytes()
        {
            let cut = (bytes.len() * cut_ratio) / 100;
            if cut < bytes.len() {
                prop_assert!(SignedAnnouncement::from_bytes(&bytes[..cut]).is_err());
            }
        }
    }

    #[test]
    fn prop_json_roundtrip_and_deny_unknown_fields(
        seed in any::<[u8; 32]>(),
        extra_key in "[a-z]{3,10}",
        bad_variant in "[a-z]{3,10}",
    ) {
        let key = SigningKey::from_bytes(&seed);
        let ann = valid_announcement(
            &key,
            "json".to_owned(),
            "roundtrip".to_owned(),
            Subject::Program { content_hash: [5; 32] },
            Occupancy::Full,
            vec!["t1".to_owned()],
            Visibility::Unlisted,
            1_700_000_000,
            300,
            2,
            Some([8; 32]),
        );
        if let Ok(signed) = SignedAnnouncement::sign(&key, ann)
            && let Ok(val) = serde_json::to_value(&signed)
        {
            let rt = serde_json::from_value::<SignedAnnouncement>(val.clone());
            prop_assert_eq!(rt.ok(), Some(signed));

            let mut outer = val.clone();
            if let Some(map) = outer.as_object_mut() {
                map.insert(format!("extra_{extra_key}"), serde_json::json!(true));
                prop_assert!(serde_json::from_value::<SignedAnnouncement>(outer).is_err());
            }

            let mut inner = val;
            if let Some(ann_map) = inner.get_mut("announcement").and_then(serde_json::Value::as_object_mut) {
                ann_map.insert(format!("extra_{extra_key}"), serde_json::json!(1));
                prop_assert!(serde_json::from_value::<SignedAnnouncement>(inner).is_err());
            }
        }

        let bad_json = format!(""unknown_{bad_variant}"");
        prop_assert!(serde_json::from_str::<Occupancy>(&bad_json).is_err());
        prop_assert!(serde_json::from_str::<Visibility>(&bad_json).is_err());
    }
}
