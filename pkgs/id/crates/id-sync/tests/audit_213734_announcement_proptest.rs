#![allow(clippy::unwrap_used, clippy::expect_used)]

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
        "[a-z]{1,8}".prop_map(|label| Some(format!("https://{label}.relay.example.net/"))),
    ]
}

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), arb_valid_relay())
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn arb_valid_key_and_announcement() -> impl Strategy<Value = (SigningKey, Announcement)> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9 _-]{0,32}",
        "[a-zA-Z0-9 _.-]{0,80}",
        arb_subject(),
        arb_occupancy(),
        prop::collection::vec("[a-z0-9_-]{0,16}", 0..=4),
        arb_visibility(),
        0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS - 10),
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
                let ann = Announcement {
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
                (key, ann)
            },
        )
}

proptest! {
    #[test]
    fn valid_announcement_sign_verify_and_cbor_round_trip(
        (key, ann) in arb_valid_key_and_announcement(),
    ) {
        prop_assert!(ann.validate().is_ok());
        let signed = SignedAnnouncement::sign(&key, ann.clone()).unwrap();
        prop_assert!(signed.verify().is_ok());

        let bytes = signed.to_bytes().unwrap();
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);

        let decoded = SignedAnnouncement::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn validate_enforces_field_and_lifetime_caps(
        (key, base) in arb_valid_key_and_announcement(),
        extra_name in 1_usize..=16,
        extra_desc in 1_usize..=16,
        extra_tag_len in 1_usize..=16,
        extra_lifetime in 1_u64..=10_000,
    ) {
        let mut long_name = base.clone();
        long_name.name = "a".repeat(MAX_NAME_CHARS + extra_name);
        prop_assert!(long_name.validate().is_err());
        prop_assert!(SignedAnnouncement::sign(&key, long_name).is_err());

        let mut long_desc = base.clone();
        long_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + extra_desc);
        prop_assert!(long_desc.validate().is_err());

        let mut too_many_tags = base.clone();
        too_many_tags.tags = (0..=MAX_TAGS).map(|i| format!("t{i}")).collect();
        prop_assert!(too_many_tags.validate().is_err());

        let mut long_tag = base.clone();
        long_tag.tags = vec!["x".repeat(MAX_TAG_CHARS + extra_tag_len)];
        prop_assert!(long_tag.validate().is_err());

        let mut zero_lifetime = base.clone();
        zero_lifetime.expires_at = zero_lifetime.issued_at;
        prop_assert!(zero_lifetime.validate().is_err());

        if base.issued_at > 0 {
            let mut negative_lifetime = base.clone();
            negative_lifetime.expires_at = base.issued_at - 1;
            prop_assert!(negative_lifetime.validate().is_err());
        }

        if let Some(over_max) = base.issued_at.checked_add(MAX_LIFETIME_SECONDS.saturating_add(extra_lifetime)) {
            let mut long_lifetime = base;
            long_lifetime.expires_at = over_max;
            prop_assert!(long_lifetime.validate().is_err());
        }
    }

    #[test]
    fn validate_at_and_verify_at_enforce_strict_expiry_boundary(
        (key, ann) in arb_valid_key_and_announcement(),
        offset in -1000_i64..=1000_i64,
    ) {
        let signed = SignedAnnouncement::sign(&key, ann.clone()).unwrap();
        let now = if offset >= 0 {
            ann.expires_at.saturating_add(offset.unsigned_abs())
        } else {
            ann.expires_at.saturating_sub(offset.unsigned_abs())
        };
        let expected_ok = now < ann.expires_at;
        prop_assert_eq!(ann.validate_at(now).is_ok(), expected_ok);
        prop_assert_eq!(signed.verify_at(now).is_ok(), expected_ok);
    }

    #[test]
    fn accepts_after_enforces_same_world_and_strictly_increasing_seq(
        (_, mut prev) in arb_valid_key_and_announcement(),
        other_world in any::<[u8; 32]>(),
        same_world in any::<bool>(),
        prev_seq in any::<u64>(),
        next_seq in any::<u64>(),
    ) {
        prev.seq = prev_seq;
        prop_assert!(prev.accepts_after(None).is_ok());

        let mut next = prev.clone();
        next.seq = next_seq;
        if !same_world {
            next.world_id = other_world;
        }
        let expected_ok = next.world_id == prev.world_id && next.seq > prev.seq;
        prop_assert_eq!(next.accepts_after(Some(&prev)).is_ok(), expected_ok);
    }

    #[test]
    fn foreign_key_or_tampered_signature_or_body_is_rejected(
        (key, ann) in arb_valid_key_and_announcement(),
        foreign_seed in any::<[u8; 32]>(),
        sig_idx in 0_usize..64,
        bit_mask in 1_u8..=u8::MAX,
    ) {
        let foreign = SigningKey::from_bytes(&foreign_seed);
        if foreign.verifying_key().to_bytes() != ann.world_id {
            prop_assert!(SignedAnnouncement::sign(&foreign, ann.clone()).is_err());
        }

        let signed = SignedAnnouncement::sign(&key, ann).unwrap();

        let mut bad_sig = signed.clone();
        bad_sig.signature[sig_idx] ^= bit_mask;
        prop_assert!(bad_sig.verify().is_err());

        let mut bad_seq = signed.clone();
        bad_seq.announcement.seq = bad_seq.announcement.seq.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());

        let mut bad_facts = signed;
        bad_facts.announcement.facts_hash = match bad_facts.announcement.facts_hash {
            None => Some([0x5a; 32]),
            Some(mut h) => {
                h[0] ^= 0x01;
                Some(h)
            }
        };
        prop_assert!(bad_facts.verify().is_err());
    }

    #[test]
    fn relay_hint_rejects_raw_ipv4_missing_scheme_and_oversized_url(
        (_, base) in arb_valid_key_and_announcement(),
        octets in any::<[u8; 4]>(),
        port in 1_u16..=u16::MAX,
        bare_host in "[a-z0-9.-]{1,32}",
        extra_chars in 1_usize..=24,
    ) {
        let mut raw_ip = base.clone();
        raw_ip.subject = Subject::Endpoint {
            node_id: [1; 32],
            relay: Some(format!(
                "https://{}.{}.{}.{}:{port}/",
                octets[0], octets[1], octets[2], octets[3]
            )),
        };
        prop_assert!(raw_ip.validate().is_err());

        let mut no_scheme = base.clone();
        no_scheme.subject = Subject::Endpoint {
            node_id: [2; 32],
            relay: Some(bare_host),
        };
        prop_assert!(no_scheme.validate().is_err());

        let mut too_long = base;
        let prefix = "https://";
        let suffix = ".example.net/";
        let fill_len = (MAX_RELAY_CHARS + extra_chars).saturating_sub(prefix.len() + suffix.len());
        too_long.subject = Subject::Endpoint {
            node_id: [3; 32],
            relay: Some(format!("{prefix}{}{suffix}", "r".repeat(fill_len.max(1)))),
        };
        prop_assert!(too_long.validate().is_err());
    }

    #[test]
    fn from_bytes_enforces_packet_budget_and_never_panics(
        extra in 1_usize..=64,
        arbitrary in prop::collection::vec(any::<u8>(), 0..=MAX_PACKET_BYTES),
    ) {
        let oversized = vec![0_u8; MAX_PACKET_BYTES + extra];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
        let _ = SignedAnnouncement::from_bytes(&arbitrary);
    }
}
