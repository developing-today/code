//! Property-based tests for `id_sync::announcement` (`Announcement` validation,
//! sequence monotonicity, Ed25519 signing/verification, and CBOR packet budget).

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

fn arb_relay_url() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,12}".prop_map(|label| format!("https://{label}.relay.example/"))
}

fn arb_subject() -> impl Strategy<Value = Subject> {
    prop_oneof![
        (any::<[u8; 32]>(), proptest::option::of(arb_relay_url()))
            .prop_map(|(node_id, relay)| Subject::Endpoint { node_id, relay }),
        any::<[u8; 32]>().prop_map(|content_hash| Subject::Program { content_hash }),
    ]
}

fn arb_valid_announcement_with_key() -> impl Strategy<Value = (SigningKey, Announcement)> {
    (
        any::<[u8; 32]>(),
        "[a-zA-Z0-9 _-]{0,32}",
        "[a-zA-Z0-9 _.,-]{0,80}",
        arb_subject(),
        arb_occupancy(),
        prop::collection::vec("[a-z0-9-]{1,16}", 0..=MAX_TAGS),
        arb_visibility(),
        0_u64..=(u64::MAX - MAX_LIFETIME_SECONDS - 10),
        1_u64..=MAX_LIFETIME_SECONDS,
        any::<u64>(),
        proptest::option::of(any::<[u8; 32]>()),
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

fn base_announcement(key: &SigningKey) -> Announcement {
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "Arcade".to_owned(),
        description: "Test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [7_u8; 32],
            relay: Some("https://relay.example/".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["coop".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_700_000_000,
        expires_at: 1_700_003_600,
        seq: 1,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn signed_announcement_cbor_roundtrip_and_verify(
        (key, announcement) in arb_valid_announcement_with_key(),
    ) {
        prop_assert!(announcement.validate().is_ok());
        prop_assert!(announcement.validate_at(announcement.issued_at).is_ok());
        prop_assert!(announcement.validate_at(announcement.expires_at - 1).is_ok());
        prop_assert!(announcement.validate_at(announcement.expires_at).is_err());

        let signed = SignedAnnouncement::sign(&key, announcement.clone()).unwrap();
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(announcement.issued_at).is_ok());
        prop_assert!(signed.verify_at(announcement.expires_at - 1).is_ok());
        prop_assert!(signed.verify_at(announcement.expires_at).is_err());

        let bytes = signed.to_bytes().unwrap();
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);

        let decoded = SignedAnnouncement::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn encode_body_is_deterministic(
        (_key, announcement) in arb_valid_announcement_with_key(),
    ) {
        let first = announcement.encode_body().unwrap();
        let second = announcement.encode_body().unwrap();
        prop_assert_eq!(first, second);
    }

    #[test]
    fn sign_refuses_mismatched_world_key(
        (key, announcement) in arb_valid_announcement_with_key(),
        other_seed in any::<[u8; 32]>(),
    ) {
        let other_key = SigningKey::from_bytes(&other_seed);
        prop_assume!(other_key.verifying_key().to_bytes() != key.verifying_key().to_bytes());
        prop_assert!(SignedAnnouncement::sign(&other_key, announcement).is_err());
    }

    #[test]
    fn tampering_body_or_signature_breaks_verify(
        (key, announcement) in arb_valid_announcement_with_key(),
        sig_index in 0_usize..64,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let signed = SignedAnnouncement::sign(&key, announcement).unwrap();

        let mut bad_sig = signed.clone();
        bad_sig.signature[sig_index] ^= flip_mask;
        prop_assert!(bad_sig.verify().is_err());

        let mut bad_seq = signed.clone();
        bad_seq.announcement.seq = bad_seq.announcement.seq.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());

        let mut bad_vis = signed.clone();
        bad_vis.announcement.visibility = match bad_vis.announcement.visibility {
            Visibility::Listed => Visibility::Unlisted,
            Visibility::Unlisted => Visibility::Listed,
        };
        prop_assert!(bad_vis.verify().is_err());

        let mut bad_facts = signed;
        bad_facts.announcement.facts_hash = match bad_facts.announcement.facts_hash {
            Some(mut h) => {
                h[0] ^= 0x01;
                Some(h)
            }
            None => Some([0xAA_u8; 32]),
        };
        prop_assert!(bad_facts.verify().is_err());
    }

    #[test]
    fn accepts_after_enforces_world_identity_and_strict_seq_monotonicity(
        (key, mut prev) in arb_valid_announcement_with_key(),
        other_world in any::<[u8; 32]>(),
        prev_seq in any::<u64>(),
        next_seq in any::<u64>(),
    ) {
        prev.seq = prev_seq;
        let mut same_world_next = prev.clone();
        same_world_next.seq = next_seq;

        prop_assert!(same_world_next.accepts_after(None).is_ok());
        prop_assert_eq!(same_world_next.accepts_after(Some(&prev)).is_ok(), next_seq > prev_seq);

        prop_assume!(other_world != key.verifying_key().to_bytes());
        let mut diff_world_next = same_world_next;
        diff_world_next.world_id = other_world;
        prop_assert!(diff_world_next.accepts_after(Some(&prev)).is_err());
    }

    #[test]
    fn relay_hint_rejects_raw_ipv4_and_schemeless_hosts(
        a in any::<u8>(),
        b in any::<u8>(),
        c in any::<u8>(),
        d in any::<u8>(),
        host in "[a-z][a-z0-9-]{0,16}",
    ) {
        let key = SigningKey::from_bytes(&[1_u8; 32]);

        let mut raw_ip = base_announcement(&key);
        raw_ip.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(format!("https://{a}.{b}.{c}.{d}/")),
        };
        prop_assert!(raw_ip.validate().is_err());

        let mut schemeless = base_announcement(&key);
        schemeless.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(format!("{host}.example/")),
        };
        prop_assert!(schemeless.validate().is_err());

        let mut valid = base_announcement(&key);
        valid.subject = Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some(format!("https://{host}.example/")),
        };
        prop_assert!(valid.validate().is_ok());
    }

    #[test]
    fn from_bytes_rejects_over_budget_payloads(extra in 1_usize..=128) {
        let oversized = vec![0_u8; MAX_PACKET_BYTES + extra];
        prop_assert!(SignedAnnouncement::from_bytes(&oversized).is_err());
    }
}

#[test]
fn field_caps_and_lifetime_exact_boundaries() {
    let key = SigningKey::from_bytes(&[9_u8; 32]);

    // Name boundary
    let mut ann = base_announcement(&key);
    ann.name = "a".repeat(MAX_NAME_CHARS);
    assert!(ann.validate().is_ok());
    ann.name = "a".repeat(MAX_NAME_CHARS + 1);
    assert!(ann.validate().is_err());

    // Description boundary
    let mut ann = base_announcement(&key);
    ann.description = "d".repeat(MAX_DESCRIPTION_CHARS);
    assert!(ann.validate().is_ok());
    ann.description = "d".repeat(MAX_DESCRIPTION_CHARS + 1);
    assert!(ann.validate().is_err());

    // Tag count and tag length boundaries
    let mut ann = base_announcement(&key);
    ann.tags = vec!["t".repeat(MAX_TAG_CHARS); MAX_TAGS];
    assert!(ann.validate().is_ok());
    ann.tags.push("x".to_owned());
    assert!(ann.validate().is_err());

    let mut ann = base_announcement(&key);
    ann.tags = vec!["t".repeat(MAX_TAG_CHARS + 1)];
    assert!(ann.validate().is_err());

    // Relay length boundary
    let prefix = "https://";
    let mut ann = base_announcement(&key);
    ann.subject = Subject::Endpoint {
        node_id: [3_u8; 32],
        relay: Some(format!(
            "{prefix}{}",
            "r".repeat(MAX_RELAY_CHARS - prefix.len())
        )),
    };
    assert!(ann.validate().is_ok());
    ann.subject = Subject::Endpoint {
        node_id: [3_u8; 32],
        relay: Some(format!(
            "{prefix}{}",
            "r".repeat(MAX_RELAY_CHARS - prefix.len() + 1)
        )),
    };
    assert!(ann.validate().is_err());

    // Lifetime boundaries: 0, underflow, MAX_LIFETIME_SECONDS, MAX_LIFETIME_SECONDS + 1
    let mut ann = base_announcement(&key);
    ann.issued_at = 1_000;
    ann.expires_at = 1_000;
    assert!(ann.validate().is_err());
    ann.expires_at = 999;
    assert!(ann.validate().is_err());
    ann.expires_at = 1_000 + MAX_LIFETIME_SECONDS;
    assert!(ann.validate().is_ok());
    ann.expires_at = 1_000 + MAX_LIFETIME_SECONDS + 1;
    assert!(ann.validate().is_err());
}
