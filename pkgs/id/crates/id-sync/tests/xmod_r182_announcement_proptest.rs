//! Property-based tests for `id_sync::announcement` validation, signing, CBOR
//! serialization, sequence monotonicity, and pkarr packet-budget invariants.
//!
//! Producer batch: `gemini-id-sync-audit-r182` (`Refs #10705, #1069`).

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
        "[a-z]{1,12}\\.[a-z]{2,8}/[a-z0-9_-]{1,12}"
            .prop_map(|host_path| Some(format!("https://{host_path}"))),
    ]
}

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), arb_valid_relay())
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn arb_valid_announcement_with_key() -> impl Strategy<Value = (SigningKey, Announcement)> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9 _-]{0,32}",
        "[a-zA-Z0-9 _.,-]{0,64}",
        arb_subject(),
        arb_occupancy(),
        prop::collection::vec("[a-z0-9_-]{1,16}", 0..=4),
        arb_visibility(),
        0u64..1_000_000_000u64,
        1u64..=MAX_LIFETIME_SECONDS,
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
                let world_id = key.verifying_key().to_bytes();
                let ann = Announcement {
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
                };
                (key, ann)
            },
        )
}

proptest! {
    #[test]
    fn announcement_sign_verify_and_cbor_roundtrip(
        (key, ann) in arb_valid_announcement_with_key(),
        elapsed_frac in 0u64..1000u64,
        post_expiry_delta in 0u64..10_000u64,
    ) {
        let Ok(signed) = SignedAnnouncement::sign(&key, ann.clone()) else {
            return Err(TestCaseError::fail("valid announcement failed to sign"));
        };
        prop_assert!(signed.verify().is_ok());

        let lifetime = ann.expires_at - ann.issued_at;
        let in_window = ann.issued_at + (elapsed_frac % lifetime);
        prop_assert!(signed.verify_at(in_window).is_ok());

        let at_or_after_expiry = ann.expires_at.saturating_add(post_expiry_delta);
        prop_assert!(signed.verify_at(at_or_after_expiry).is_err());

        let Ok(bytes) = signed.to_bytes() else {
            return Err(TestCaseError::fail("compact valid announcement failed to_bytes"));
        };
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);

        let Ok(decoded) = SignedAnnouncement::from_bytes(&bytes) else {
            return Err(TestCaseError::fail("encoded signed announcement failed from_bytes"));
        };
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn announcement_sign_rejects_mismatched_world_key(
        (key, mut ann) in arb_valid_announcement_with_key(),
        other_secret in any::<[u8; 32]>(),
    ) {
        let other_key = SigningKey::from_bytes(&other_secret);
        let other_pub = other_key.verifying_key().to_bytes();
        prop_assume!(other_pub != ann.world_id);

        ann.world_id = other_pub;
        prop_assert!(SignedAnnouncement::sign(&key, ann).is_err());
    }

    #[test]
    fn announcement_tampered_signature_or_seq_fails_verify(
        (key, ann) in arb_valid_announcement_with_key(),
        sig_index in 0usize..64usize,
        sig_mask in 1u8..=u8::MAX,
    ) {
        let Ok(signed) = SignedAnnouncement::sign(&key, ann) else {
            return Err(TestCaseError::fail("valid announcement failed to sign"));
        };

        let mut bad_sig = signed.clone();
        bad_sig.signature[sig_index] ^= sig_mask;
        prop_assert!(bad_sig.verify().is_err());

        let mut bad_seq = signed;
        bad_seq.announcement.seq = bad_seq.announcement.seq.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());
    }

    #[test]
    fn announcement_validate_enforces_field_and_lifetime_caps(
        (_key, base) in arb_valid_announcement_with_key(),
        extra_chars in 1usize..=8usize,
        extra_secs in 1u64..=3600u64,
    ) {
        let mut over_name = base.clone();
        over_name.name = "a".repeat(MAX_NAME_CHARS + extra_chars);
        prop_assert!(over_name.validate().is_err());

        let mut over_desc = base.clone();
        over_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + extra_chars);
        prop_assert!(over_desc.validate().is_err());

        let mut too_many_tags = base.clone();
        too_many_tags.tags = (0..=(MAX_TAGS)).map(|i| format!("t{i}")).collect();
        prop_assert!(too_many_tags.validate().is_err());

        let mut over_tag = base.clone();
        over_tag.tags = vec!["t".repeat(MAX_TAG_CHARS + extra_chars)];
        prop_assert!(over_tag.validate().is_err());

        let mut zero_lifetime = base.clone();
        zero_lifetime.expires_at = zero_lifetime.issued_at;
        prop_assert!(zero_lifetime.validate().is_err());

        let mut over_lifetime = base;
        over_lifetime.expires_at = over_lifetime
            .issued_at
            .saturating_add(MAX_LIFETIME_SECONDS)
            .saturating_add(extra_secs);
        prop_assert!(over_lifetime.validate().is_err());
    }

    #[test]
    fn announcement_relay_hint_rejects_raw_ip_missing_scheme_and_overlong(
        (_key, base) in arb_valid_announcement_with_key(),
        a in any::<u8>(),
        b in any::<u8>(),
        c in any::<u8>(),
        d in any::<u8>(),
        port in 1u16..=u16::MAX,
    ) {
        let bad_relays = [
            format!("https://{a}.{b}.{c}.{d}/relay"),
            format!("https://{a}.{b}.{c}.{d}:{port}/relay"),
            "relay.example.com/no-scheme".to_owned(),
            "https:///empty-host".to_owned(),
            format!("https://relay.example/{}", "x".repeat(MAX_RELAY_CHARS)),
        ];

        for bad_relay in bad_relays {
            let mut ann = base.clone();
            ann.subject = Subject::Endpoint {
                node_id: [0x11; 32],
                relay: Some(bad_relay),
            };
            prop_assert!(ann.validate().is_err());
        }
    }

    #[test]
    fn announcement_accepts_after_enforces_world_and_strict_seq(
        (_key, prev) in arb_valid_announcement_with_key(),
        next_seq in any::<u64>(),
        other_world in any::<[u8; 32]>(),
    ) {
        prop_assert!(prev.accepts_after(None).is_ok());

        let mut same_world = prev.clone();
        same_world.seq = next_seq;
        let expected_ok = next_seq > prev.seq;
        prop_assert_eq!(same_world.accepts_after(Some(&prev)).is_ok(), expected_ok);

        prop_assume!(other_world != prev.world_id);
        let mut diff_world = prev.clone();
        diff_world.world_id = other_world;
        diff_world.seq = prev.seq.saturating_add(1);
        prop_assert!(diff_world.accepts_after(Some(&prev)).is_err());
    }

    #[test]
    fn announcement_from_bytes_rejects_over_budget_payloads(
        extra in 1usize..=128usize,
        fill in any::<u8>(),
    ) {
        let oversized = vec![fill; MAX_PACKET_BYTES + extra];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
    }

    #[test]
    fn announcement_encode_body_is_deterministic_and_seq_sensitive(
        (_key, ann) in arb_valid_announcement_with_key(),
    ) {
        let Ok(first) = ann.encode_body() else {
            return Err(TestCaseError::fail("first encode_body failed"));
        };
        let Ok(second) = ann.encode_body() else {
            return Err(TestCaseError::fail("second encode_body failed"));
        };
        prop_assert_eq!(&first, &second);

        let mut next = ann;
        next.seq = next.seq.wrapping_add(1);
        let Ok(next_bytes) = next.encode_body() else {
            return Err(TestCaseError::fail("mutated encode_body failed"));
        };
        prop_assert_ne!(first, next_bytes);
    }
}
