//! Property-based tests for `id_sync::announcement` (Run 152, Refs #10705).
//!
//! Covers Ed25519 signing/verification invariants, canonical CBOR and JSON
//! round-tripping, tampering detection, foreign-key rejection, strict per-world
//! sequence monotonicity, field/lifetime/relay-hint boundaries, and oversized
//! packet rejection.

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

fn arb_ascii_string(max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 0..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

fn arb_valid_relay() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        proptest::collection::vec(b'a'..=b'z', 1..=12).prop_map(|label| {
            let host = String::from_utf8(label).unwrap_or_default();
            Some(format!("https://{host}.relay.example.net/"))
        }),
    ]
}

fn arb_valid_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), arb_valid_relay())
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn arb_valid_key_and_announcement() -> impl Strategy<Value = (SigningKey, Announcement)> {
    (
        any::<[u8; 32]>(),
        arb_ascii_string(32),
        arb_ascii_string(64),
        arb_valid_subject(),
        arb_occupancy(),
        proptest::collection::vec(arb_ascii_string(12), 0..=4),
        arb_visibility(),
        0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS),
        1_u64..=MAX_LIFETIME_SECONDS,
        any::<u64>(),
        prop::option::of(any::<[u8; 32]>()),
    )
        .prop_map(
            |(
                secret,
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
                let key = SigningKey::from_bytes(&secret);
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
    fn prop_sign_verify_cbor_and_json_round_trip(
        (key, announcement) in arb_valid_key_and_announcement(),
        offset in 0_u64..=MAX_LIFETIME_SECONDS + 10,
    ) {
        prop_assert!(announcement.validate().is_ok());

        let Ok(signed) = SignedAnnouncement::sign(&key, announcement.clone()) else {
            return Err(TestCaseError::fail("valid announcement must sign"));
        };
        prop_assert!(signed.verify().is_ok());

        let check_now = announcement.issued_at.saturating_add(offset);
        if check_now < announcement.expires_at {
            prop_assert!(signed.verify_at(check_now).is_ok());
        } else {
            prop_assert!(signed.verify_at(check_now).is_err());
        }

        let Ok(packet) = signed.to_bytes() else {
            return Err(TestCaseError::fail("compact valid announcement must fit packet budget"));
        };
        prop_assert!(packet.len() <= MAX_PACKET_BYTES);

        let Ok(decoded) = SignedAnnouncement::from_bytes(&packet) else {
            return Err(TestCaseError::fail("encoded signed packet must decode"));
        };
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        let Ok(json) = serde_json::to_string(&signed) else {
            return Err(TestCaseError::fail("signed announcement must serialize to JSON"));
        };
        let Ok(from_json) = serde_json::from_str::<SignedAnnouncement>(&json) else {
            return Err(TestCaseError::fail("signed announcement must deserialize from JSON"));
        };
        prop_assert_eq!(from_json, signed);
    }

    #[test]
    fn prop_tampering_breaks_verification(
        (key, announcement) in arb_valid_key_and_announcement(),
        sig_byte_idx in 0_usize..64,
        bit_mask in 1_u8..=255,
    ) {
        let Ok(signed) = SignedAnnouncement::sign(&key, announcement) else {
            return Err(TestCaseError::fail("valid announcement must sign"));
        };

        let mut bad_seq = signed.clone();
        bad_seq.announcement.seq = bad_seq.announcement.seq.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());

        let mut bad_vis = signed.clone();
        bad_vis.announcement.visibility = match bad_vis.announcement.visibility {
            Visibility::Listed => Visibility::Unlisted,
            Visibility::Unlisted => Visibility::Listed,
        };
        prop_assert!(bad_vis.verify().is_err());

        let mut bad_sig = signed;
        bad_sig.signature[sig_byte_idx] ^= bit_mask;
        prop_assert!(bad_sig.verify().is_err());
    }

    #[test]
    fn prop_foreign_signing_key_rejected(
        (key, announcement) in arb_valid_key_and_announcement(),
        other_secret in any::<[u8; 32]>(),
    ) {
        let foreign = SigningKey::from_bytes(&other_secret);
        prop_assume!(foreign.verifying_key().to_bytes() != key.verifying_key().to_bytes());
        prop_assert!(SignedAnnouncement::sign(&foreign, announcement).is_err());
    }

    #[test]
    fn prop_accepts_after_strict_monotone_per_world(
        (_, mut first) in arb_valid_key_and_announcement(),
        (_, mut second) in arb_valid_key_and_announcement(),
        same_world in any::<bool>(),
        seq_a in any::<u64>(),
        seq_b in any::<u64>(),
    ) {
        first.seq = seq_a;
        second.seq = seq_b;
        if same_world {
            second.world_id = first.world_id;
        } else {
            prop_assume!(second.world_id != first.world_id);
        }

        prop_assert!(second.accepts_after(None).is_ok());
        let expected_ok = same_world && seq_b > seq_a;
        prop_assert_eq!(second.accepts_after(Some(&first)).is_ok(), expected_ok);
    }

    #[test]
    fn prop_field_caps_and_lifetime_boundaries(
        (_, base) in arb_valid_key_and_announcement(),
        extra in 1_usize..=16,
        ip_octets in (any::<u8>(), any::<u8>(), any::<u8>(), any::<u8>()),
        port in 1_u16..=65535,
    ) {
        let mut long_name = base.clone();
        long_name.name = "a".repeat(MAX_NAME_CHARS + extra);
        prop_assert!(long_name.validate().is_err());

        let mut long_desc = base.clone();
        long_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + extra);
        prop_assert!(long_desc.validate().is_err());

        let mut too_many_tags = base.clone();
        too_many_tags.tags = vec!["t".to_owned(); MAX_TAGS + extra];
        prop_assert!(too_many_tags.validate().is_err());

        let mut long_tag = base.clone();
        long_tag.tags = vec!["x".repeat(MAX_TAG_CHARS + extra)];
        prop_assert!(long_tag.validate().is_err());

        let mut zero_life = base.clone();
        zero_life.expires_at = zero_life.issued_at;
        prop_assert!(zero_life.validate().is_err());

        if base.issued_at > 0 {
            let mut underflow_life = base.clone();
            underflow_life.expires_at = underflow_life.issued_at - 1;
            prop_assert!(underflow_life.validate().is_err());
        }

        if let Some(too_long) = base.issued_at.checked_add(MAX_LIFETIME_SECONDS + 1) {
            let mut long_life = base.clone();
            long_life.expires_at = too_long;
            prop_assert!(long_life.validate().is_err());
        }

        let mut raw_ip = base.clone();
        raw_ip.subject = Subject::Endpoint {
            node_id: [1; 32],
            relay: Some(format!(
                "https://{}.{}.{}.{}:{port}/",
                ip_octets.0, ip_octets.1, ip_octets.2, ip_octets.3
            )),
        };
        prop_assert!(raw_ip.validate().is_err());

        let mut no_scheme = base.clone();
        no_scheme.subject = Subject::Endpoint {
            node_id: [1; 32],
            relay: Some("relay.example.net".to_owned()),
        };
        prop_assert!(no_scheme.validate().is_err());

        let mut long_relay = base;
        long_relay.subject = Subject::Endpoint {
            node_id: [1; 32],
            relay: Some(format!(
                "https://{}.example.net/",
                "r".repeat(MAX_RELAY_CHARS)
            )),
        };
        prop_assert!(long_relay.validate().is_err());
    }

    #[test]
    fn prop_from_bytes_rejects_oversized_and_arbitrary_without_panic(
        extra_len in 1_usize..=256,
        arbitrary in proptest::collection::vec(any::<u8>(), 0..=MAX_PACKET_BYTES),
    ) {
        let oversized = vec![0_u8; MAX_PACKET_BYTES + extra_len];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
        let _ = SignedAnnouncement::from_bytes(&arbitrary);
    }

    #[test]
    fn prop_facts_hash_changes_canonical_body_deterministically(
        (_, mut ann) in arb_valid_key_and_announcement(),
        hash in any::<[u8; 32]>(),
    ) {
        ann.facts_hash = None;
        let Ok(body_none_a) = ann.encode_body() else {
            return Err(TestCaseError::fail("encode_body with None must succeed"));
        };
        let Ok(body_none_b) = ann.encode_body() else {
            return Err(TestCaseError::fail("repeated encode_body must succeed"));
        };
        prop_assert_eq!(&body_none_a, &body_none_b);

        ann.facts_hash = Some(hash);
        let Ok(body_some) = ann.encode_body() else {
            return Err(TestCaseError::fail("encode_body with Some must succeed"));
        };
        prop_assert_ne!(body_none_a, body_some);
    }
}
