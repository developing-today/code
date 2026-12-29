//! Property-based tests for `id_sync::announcement` (Run 146 audit,
//! Refs #10705, #1069, #8843, #18843, #18855, #4406).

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

fn arb_valid_relay() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        "[a-z]{1,10}\\.[a-z]{2,6}".prop_map(|host| Some(format!("https://{host}/"))),
    ]
}

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), arb_valid_relay())
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn arb_valid_announcement() -> impl Strategy<Value = (SigningKey, Announcement)> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9 _-]{0,32}",
        "[a-zA-Z0-9 _.-]{0,64}",
        arb_subject(),
        arb_occupancy(),
        prop::collection::vec("[a-z0-9_-]{0,12}", 0..=MAX_TAGS),
        arb_visibility(),
        0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS - 1),
        1_u64..=MAX_LIFETIME_SECONDS,
        any::<u64>(),
        prop::option::of(any::<[u8; 32]>()),
    )
        .prop_map(
            |(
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
            )| {
                let key = SigningKey::from_bytes(&seed);
                let announcement = Announcement {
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
                };
                (key, announcement)
            },
        )
}

proptest! {
    #[test]
    fn signed_announcement_cbor_and_json_round_trip_and_verify(
        (key, announcement) in arb_valid_announcement()
    ) {
        let issued_at = announcement.issued_at;
        let expires_at = announcement.expires_at;
        let signed = SignedAnnouncement::sign(&key, announcement).unwrap();

        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(expires_at - 1).is_ok());
        prop_assert!(signed.verify_at(expires_at).is_err());

        let bytes = signed.to_bytes().unwrap();
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        let json = serde_json::to_string(&signed).unwrap();
        let parsed: SignedAnnouncement = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(parsed, signed);
    }

    #[test]
    fn sign_refuses_foreign_key_and_tamper_breaks_verify(
        (key, announcement) in arb_valid_announcement(),
        foreign_seed in any::<[u8; 32]>(),
        sig_byte_idx in 0_usize..64,
        xor_mask in 1_u8..=u8::MAX,
    ) {
        let foreign = SigningKey::from_bytes(&foreign_seed);
        if foreign.verifying_key().to_bytes() != announcement.world_id {
            prop_assert!(SignedAnnouncement::sign(&foreign, announcement.clone()).is_err());
        }

        let signed = SignedAnnouncement::sign(&key, announcement).unwrap();

        let mut bad_sig = signed.clone();
        bad_sig.signature[sig_byte_idx] ^= xor_mask;
        prop_assert!(bad_sig.verify().is_err());

        let mut bad_seq = signed.clone();
        bad_seq.announcement.seq = bad_seq.announcement.seq.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());

        let mut bad_facts = signed.clone();
        bad_facts.announcement.facts_hash = match bad_facts.announcement.facts_hash {
            Some(mut h) => {
                h[0] ^= xor_mask;
                Some(h)
            }
            None => Some([xor_mask; 32]),
        };
        prop_assert!(bad_facts.verify().is_err());

        let mut bad_name = signed;
        bad_name.announcement.name = if bad_name.announcement.name == "x" {
            "y".to_owned()
        } else {
            "x".to_owned()
        };
        prop_assert!(bad_name.verify().is_err());
    }

    #[test]
    fn construction_caps_and_lifetime_boundaries_enforced(
        (_, base) in arb_valid_announcement(),
        a in any::<u8>(),
        b in any::<u8>(),
        c in any::<u8>(),
        d in any::<u8>(),
    ) {
        let mut long_name = base.clone();
        long_name.name = "a".repeat(MAX_NAME_CHARS + 1);
        prop_assert!(long_name.validate().is_err());

        let mut long_desc = base.clone();
        long_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + 1);
        prop_assert!(long_desc.validate().is_err());

        let mut too_many_tags = base.clone();
        too_many_tags.tags = (0..=MAX_TAGS).map(|i| format!("t{i}")).collect();
        prop_assert!(too_many_tags.validate().is_err());

        let mut long_tag = base.clone();
        long_tag.tags = vec!["z".repeat(MAX_TAG_CHARS + 1)];
        prop_assert!(long_tag.validate().is_err());

        let mut zero_life = base.clone();
        zero_life.expires_at = zero_life.issued_at;
        prop_assert!(zero_life.validate().is_err());

        if base.issued_at > 0 {
            let mut neg_life = base.clone();
            neg_life.expires_at = neg_life.issued_at - 1;
            prop_assert!(neg_life.validate().is_err());
        }

        let mut over_life = base.clone();
        over_life.expires_at = over_life.issued_at + MAX_LIFETIME_SECONDS + 1;
        prop_assert!(over_life.validate().is_err());

        let mut raw_ip = base.clone();
        raw_ip.subject = Subject::Endpoint {
            node_id: [1_u8; 32],
            relay: Some(format!("https://{a}.{b}.{c}.{d}:8443/")),
        };
        prop_assert!(raw_ip.validate().is_err());

        let mut no_scheme = base.clone();
        no_scheme.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some("relay.example.net".to_owned()),
        };
        prop_assert!(no_scheme.validate().is_err());

        let mut long_relay = base;
        long_relay.subject = Subject::Endpoint {
            node_id: [3_u8; 32],
            relay: Some(format!("https://{}.net/", "r".repeat(MAX_RELAY_CHARS))),
        };
        prop_assert!(long_relay.validate().is_err());
    }

    #[test]
    fn seq_monotonicity_is_strict_and_per_world(
        (_, mut prev) in arb_valid_announcement(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
        other_world in any::<[u8; 32]>(),
    ) {
        prev.seq = seq_prev;
        prop_assert!(prev.accepts_after(None).is_ok());

        let mut same_world = prev.clone();
        same_world.seq = seq_next;
        prop_assert_eq!(same_world.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);

        if other_world != prev.world_id {
            let mut diff_world = prev.clone();
            diff_world.world_id = other_world;
            diff_world.seq = seq_next;
            prop_assert!(diff_world.accepts_after(Some(&prev)).is_err());
        }
    }

    #[test]
    fn packet_budget_and_deny_unknown_fields_enforced(
        (key, announcement) in arb_valid_announcement(),
        extra_len in 1_usize..=128,
        unknown_key in "extra_[a-z]{3,10}",
    ) {
        let oversized = vec![0_u8; MAX_PACKET_BYTES + extra_len];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());

        let signed = SignedAnnouncement::sign(&key, announcement).unwrap();
        let mut val = serde_json::to_value(&signed).unwrap();
        val.as_object_mut()
            .unwrap()
            .insert(unknown_key.clone(), serde_json::json!(true));
        prop_assert!(serde_json::from_value::<SignedAnnouncement>(val).is_err());

        let mut ann_val = serde_json::to_value(&signed.announcement).unwrap();
        ann_val
            .as_object_mut()
            .unwrap()
            .insert(unknown_key, serde_json::json!("smuggled"));
        prop_assert!(serde_json::from_value::<Announcement>(ann_val).is_err());
    }
}
