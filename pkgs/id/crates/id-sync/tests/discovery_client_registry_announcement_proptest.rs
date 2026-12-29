//! Property-based tests for `discovery_client`, `announcement`, and `registry`
//! in `id-sync`.
//!
//! Covers:
//! - `ClientDiscoveryConfig` subscription idempotency, order preservation, and
//!   visibility / relay predicates (`pkarr_publishable`, `registry_listable`,
//!   `direct_connections_allowed`).
//! - `Announcement` validation bounds (`MAX_NAME_CHARS`, `MAX_DESCRIPTION_CHARS`,
//!   `MAX_TAGS`, `MAX_TAG_CHARS`, `MAX_LIFETIME_SECONDS`), monotonic sequence
//!   acceptance (`accepts_after`), and `SignedAnnouncement` sign/verify/wire
//!   round-trips and tamper detection.
//! - `Registry` inclusion, monotonic registry sequence numbers, delisting
//!   tombstones, quiet retirement, `SignedRegistryList` canonical CBOR
//!   round-trip, `verify_from` key pinning, and `Registry::resume` state
//!   fidelity.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_TAG_CHARS,
    MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::discovery_client::{
    ClientDiscoveryConfig, direct_connections_allowed, pkarr_publishable, registry_listable,
};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

fn arb_visibility() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_short_ascii(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', min..=max)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

fn make_announcement(
    key: &SigningKey,
    name: String,
    description: String,
    occupancy: Occupancy,
    visibility: Visibility,
    tags: Vec<String>,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    let world_id = key.verifying_key().to_bytes();
    Announcement {
        world_id,
        name,
        description,
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn discovery_client_subscribe_unsubscribe_invariants(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..16),
        relay_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.subscribed_registries.is_empty());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);

        // Subscribe idempotently preserves first-seen order.
        let mut expected_order: Vec<[u8; 32]> = Vec::new();
        for k in &keys {
            cfg.subscribe(*k);
            cfg.subscribe(*k);
            if !expected_order.contains(k) {
                expected_order.push(*k);
            }
            prop_assert!(cfg.is_subscribed(k));
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected_order);

        // Unsubscribing every key empties the list.
        for k in &expected_order {
            cfg.unsubscribe(k);
            prop_assert!(!cfg.is_subscribed(k));
        }
        prop_assert!(cfg.subscribed_registries.is_empty());
    }

    #[test]
    fn discovery_client_visibility_predicates_match_spec(
        vis in proptest::option::of(arb_visibility()),
        curated in any::<[u8; 32]>(),
    ) {
        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert_eq!(hosted.subscribed_registries.len(), 1);

        match vis {
            None => {
                prop_assert!(!pkarr_publishable(vis));
                prop_assert!(!registry_listable(vis));
            }
            Some(Visibility::Unlisted) => {
                prop_assert!(pkarr_publishable(vis));
                prop_assert!(!registry_listable(vis));
            }
            Some(Visibility::Listed) => {
                prop_assert!(pkarr_publishable(vis));
                prop_assert!(registry_listable(vis));
            }
        }
    }

    #[test]
    fn signed_announcement_roundtrip_and_tamper_rejection(
        secret in any::<[u8; 32]>(),
        name in arb_short_ascii(1, MAX_NAME_CHARS),
        description in arb_short_ascii(0, MAX_DESCRIPTION_CHARS),
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        tags in proptest::collection::vec(arb_short_ascii(1, MAX_TAG_CHARS), 0..=MAX_TAGS),
        issued_at in 1_000_u64..1_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in 1_u64..10_000_u64,
        facts_hash in proptest::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let ann = make_announcement(
            &key,
            name,
            description,
            occupancy,
            visibility,
            tags,
            issued_at,
            lifetime,
            seq,
            facts_hash,
        );
        prop_assert!(ann.validate().is_ok());
        prop_assert!(ann.validate_at(issued_at).is_ok());
        prop_assert!(ann.validate_at(issued_at + lifetime).is_err());

        let signed = SignedAnnouncement::sign(&key, ann).unwrap();
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(issued_at + lifetime).is_err());

        let bytes = signed.to_bytes().unwrap();
        let decoded = SignedAnnouncement::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        // Flipping a signature byte must invalidate verification.
        let mut tampered = decoded;
        tampered.signature[0] ^= 0x01;
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn announcement_monotonic_seq_acceptance(
        secret in any::<[u8; 32]>(),
        seq_a in 1_u64..1000_u64,
        seq_b in 1_u64..1000_u64,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let prev = make_announcement(
            &key,
            "world-a".to_owned(),
            "desc".to_owned(),
            Occupancy::HasRoom,
            Visibility::Listed,
            vec!["tag".to_owned()],
            1_000,
            3_600,
            seq_a,
            None,
        );
        let next = make_announcement(
            &key,
            "world-a".to_owned(),
            "desc".to_owned(),
            Occupancy::HasRoom,
            Visibility::Listed,
            vec!["tag".to_owned()],
            1_000,
            3_600,
            seq_b,
            None,
        );
        prop_assert!(next.accepts_after(None).is_ok());
        if seq_b > seq_a {
            prop_assert!(next.accepts_after(Some(&prev)).is_ok());
        } else {
            prop_assert!(next.accepts_after(Some(&prev)).is_err());
        }
    }

    #[test]
    fn announcement_rejects_oversized_fields(
        secret in any::<[u8; 32]>(),
        extra in 1_usize..16_usize,
    ) {
        let key = SigningKey::from_bytes(&secret);

        let bad_name = make_announcement(
            &key,
            "a".repeat(MAX_NAME_CHARS + extra),
            String::new(),
            Occupancy::HasRoom,
            Visibility::Listed,
            vec![],
            1_000,
            3_600,
            1,
            None,
        );
        prop_assert!(bad_name.validate().is_err());

        let bad_desc = make_announcement(
            &key,
            "ok".to_owned(),
            "d".repeat(MAX_DESCRIPTION_CHARS + extra),
            Occupancy::HasRoom,
            Visibility::Listed,
            vec![],
            1_000,
            3_600,
            1,
            None,
        );
        prop_assert!(bad_desc.validate().is_err());

        let bad_lifetime = make_announcement(
            &key,
            "ok".to_owned(),
            String::new(),
            Occupancy::HasRoom,
            Visibility::Listed,
            vec![],
            1_000,
            MAX_LIFETIME_SECONDS + extra as u64,
            1,
            None,
        );
        prop_assert!(bad_lifetime.validate().is_err());
    }

    #[test]
    fn registry_lifecycle_publish_verify_and_resume(
        reg_secret in any::<[u8; 32]>(),
        other_secret in any::<[u8; 32]>(),
        world_secret in any::<[u8; 32]>(),
        policy in arb_short_ascii(1, 64),
        reason in arb_short_ascii(1, 64),
        now in 10_000_u64..100_000_u64,
    ) {
        prop_assume!(reg_secret != other_secret);
        let reg_key = SigningKey::from_bytes(&reg_secret);
        let other_key = SigningKey::from_bytes(&other_secret);
        let world_key = SigningKey::from_bytes(&world_secret);
        let world_id = world_key.verifying_key().to_bytes();

        // Oversized policy rejected.
        let too_long_policy = "p".repeat(MAX_POLICY_CHARS + 1);
        prop_assert!(Registry::new(SigningKey::from_bytes(&reg_secret), too_long_policy).is_err());

        let mut reg = Registry::new(SigningKey::from_bytes(&reg_secret), policy).unwrap();
        prop_assert_eq!(reg.registry_key(), reg_key.verifying_key().to_bytes());

        let ann = make_announcement(
            &world_key,
            "listed-world".to_owned(),
            "active".to_owned(),
            Occupancy::HasRoom,
            Visibility::Listed,
            vec!["rust".to_owned()],
            now,
            3_600,
            1,
            None,
        );
        let signed = SignedAnnouncement::sign(&world_key, ann).unwrap();
        let seq1 = reg.include(signed, now).unwrap();
        prop_assert!(seq1 >= 1);

        let published1 = reg.publish(now).unwrap();
        prop_assert!(published1.verify().is_ok());
        prop_assert!(published1.verify_from(&reg.registry_key()).is_ok());
        prop_assert!(published1.verify_from(&other_key.verifying_key().to_bytes()).is_err());
        prop_assert!(published1.list.entry(&world_id).is_some());
        prop_assert!(published1.list.tombstone(&world_id).is_none());
        prop_assert_eq!(published1.list.live_entries(now).count(), 1);
        prop_assert_eq!(published1.list.live_entries(now + 3_600).count(), 0);

        // CBOR wire round-trip.
        let wire = published1.to_bytes().unwrap();
        let decoded = SignedRegistryList::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded, &published1);

        // Resume preserves state and rejects oversized delist reasons.
        let mut resumed = Registry::resume(SigningKey::from_bytes(&reg_secret), &decoded).unwrap();
        let bad_reason = "r".repeat(MAX_REASON_CHARS + 1);
        prop_assert!(resumed.delist(world_id, &bad_reason, now + 10).is_err());

        let seq2 = resumed.delist(world_id, &reason, now + 10).unwrap();
        prop_assert!(seq2 > seq1);
        let published2 = resumed.publish(now + 10).unwrap();
        prop_assert!(published2.verify().is_ok());
        prop_assert!(published2.list.entry(&world_id).is_none());
        prop_assert!(published2.list.tombstone(&world_id).is_some());
        prop_assert!(published2.list.seq > published1.list.seq);
    }

    #[test]
    fn registry_retire_quietly_removes_without_tombstone(
        reg_secret in any::<[u8; 32]>(),
        world_secret in any::<[u8; 32]>(),
        now in 10_000_u64..100_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_secret);
        let world_id = world_key.verifying_key().to_bytes();
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_secret), "open").unwrap();

        let ann = make_announcement(
            &world_key,
            "quiet-world".to_owned(),
            String::new(),
            Occupancy::NearFull,
            Visibility::Listed,
            vec![],
            now,
            3_600,
            1,
            None,
        );
        let signed = SignedAnnouncement::sign(&world_key, ann).unwrap();
        reg.include(signed, now).unwrap();
        prop_assert!(reg.retire_quietly(&world_id));
        prop_assert!(!reg.retire_quietly(&world_id));

        let published = reg.publish(now + 1).unwrap();
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.list.entry(&world_id).is_none());
        prop_assert!(published.list.tombstone(&world_id).is_none());
    }
}
