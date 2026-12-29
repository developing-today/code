//! Property-based tests for `id_sync::world_facts_pkarr` (#18843 step 3b).
//!
//! Covers:
//! - Round-trip `Publisher::publish_with_facts` -> `resolve_with_facts` /
//!   `resolve_facts` / `announcement_pkarr::resolve` across arbitrary keys,
//!   epochs, and timestamps within TTL.
//! - Absent-facts publish (`Publisher::publish`) resolving to `Ok(None)` via
//!   `resolve_facts` and `(signed, None)` via `resolve_with_facts`.
//! - Fail-closed rejection under wrong `world_key`, single-bit payload tamper,
//!   expired `now`, and arbitrary truncated/garbage relay payloads.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{self, DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{resolve_facts, resolve_with_facts};
use proptest::prelude::*;
use id_sync::world_facts_pkarr::FACTS_RECORD_LABEL;
use id_sync::announcement_pkarr::PkarrItem;
use id_sync::announcement_pkarr::RECORD_LABEL;


fn make_announcement(world_key: &SigningKey, node_seed: [u8; 32]) -> Announcement {
    let node = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "a quiet test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn make_facts(op_seed: [u8; 32], epoch: u64, issued_at: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `publish_with_facts` round-trips cleanly through `resolve_with_facts`,
    /// `resolve_facts`, and plain `announcement_pkarr::resolve`, and renders
    /// `FactsState::Verified` in the join plan.
    #[test]
    fn prop_publish_with_facts_round_trip_verifies(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        issued_sec in 1_000_000u64..2_000_000_000,
        offset_sec in 0u64..DEFAULT_LIFETIME_SECONDS,
        epoch in 1u64..100_000,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let fields = make_announcement(&world_sk, node_seed);
        let record = make_facts(op_seed, epoch, issued_sec);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields, &record, issued_sec * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();
        let now = issued_sec + offset_sec;

        let (signed, facts_opt) = resolve_with_facts(&world_vk, &payload, now).unwrap();
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        let resolved_facts = facts_opt.unwrap();
        prop_assert_eq!(&resolved_facts, &record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));

        // Standalone `resolve_facts` and plain `announcement_pkarr::resolve` agree.
        prop_assert_eq!(resolve_facts(&world_vk, &payload).unwrap(), Some(record));
        prop_assert_eq!(
            announcement_pkarr::resolve(&world_vk, &payload, now).unwrap(),
            signed
        );
    }

    /// A packet published without facts resolves to `Ok(None)` in `resolve_facts`
    /// and `(signed, None)` with `FactsState::Absent` in `resolve_with_facts`.
    #[test]
    fn prop_publish_without_facts_resolves_none(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued_sec in 1_000_000u64..2_000_000_000,
        offset_sec in 0u64..DEFAULT_LIFETIME_SECONDS,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let fields = make_announcement(&world_sk, node_seed);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&fields, issued_sec * 1_000_000).unwrap();
        let payload = item.to_relay_payload();
        let now = issued_sec + offset_sec;

        let (signed, facts_opt) = resolve_with_facts(&world_vk, &payload, now).unwrap();
        prop_assert_eq!(facts_opt, None);
        prop_assert_eq!(resolve_facts(&world_vk, &payload).unwrap(), None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    /// Wrong world key, single-bit payload tamper, or expired `now` always fails
    /// closed without panicking.
    #[test]
    fn prop_wrong_key_tamper_and_expiry_refused(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        issued_sec in 1_000_000u64..2_000_000_000,
        flip_idx in 0usize..1024,
        flip_bit in 0u8..8,
        expire_extra in 0u64..10_000,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_vk = world_sk.verifying_key().to_bytes();
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(world_vk != other_vk);

        let fields = make_announcement(&world_sk, node_seed);
        let record = make_facts(op_seed, 1, issued_sec);

        let mut publisher = Publisher::new(world_sk, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&fields, &record, issued_sec * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();
        let now = issued_sec + 1;

        // Wrong world key is rejected by both resolvers.
        prop_assert!(resolve_facts(&other_vk, &payload).is_err());
        prop_assert!(resolve_with_facts(&other_vk, &payload, now).is_err());

        // Single-bit flip anywhere in the relay payload is rejected.
        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 1u8 << flip_bit;
        prop_assert!(resolve_facts(&world_vk, &tampered).is_err());
        prop_assert!(resolve_with_facts(&world_vk, &tampered, now).is_err());

        // Expired `now` (>= issued_sec + DEFAULT_LIFETIME_SECONDS) fails resolve_with_facts.
        let expired_now = issued_sec
            .saturating_add(DEFAULT_LIFETIME_SECONDS)
            .saturating_add(expire_extra);
        prop_assert!(resolve_with_facts(&world_vk, &payload, expired_now).is_err());
    }

    /// Arbitrary garbage or truncated relay payloads never panic.
    #[test]
    fn prop_garbage_payload_never_panics(
        world_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        now in any::<u64>(),
    ) {
        let world_vk = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let _ = resolve_facts(&world_vk, &payload);
        let _ = resolve_with_facts(&world_vk, &payload, now);
    }
}

fn arb_persistence() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::Replicated),
    ]
}

fn build_facts(
    operator_secret: [u8; 32],
    world_name: String,
    epoch: u64,
    persistence_policy: PersistencePolicy,
    issued_at: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_secret);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name,
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        &operator,
    )
}

fn build_fields(world_key: &SigningKey, node_secret: [u8; 32], name: String) -> Announcement {
    let node = SigningKey::from_bytes(&node_secret);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["pub".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn publish_with_facts_round_trips_and_verifies_join_state(
        world_secret in any::<[u8; 32]>(),
        node_secret in any::<[u8; 32]>(),
        op_secret in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9_-]{0,15}",
        epoch in 1_u64..=10_000,
        persistence in arb_persistence(),
        issued_at in 1_000_000_u64..=2_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&world_secret);
        let world_id = key.verifying_key().to_bytes();
        let fields = build_fields(&key, node_secret, world_name.clone());
        let record = build_facts(op_secret, world_name, epoch, persistence, issued_at);

        let Ok(mut publisher) = Publisher::new(key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("publisher init must succeed"));
        };
        let Ok(item) = publisher.publish_with_facts(&fields, &record, issued_at * 1_000_000) else {
            return Err(TestCaseError::fail("publish_with_facts must succeed"));
        };
        let payload = item.to_relay_payload();

        let Ok((signed, resolved_facts)) = resolve_with_facts(&world_id, &payload, issued_at + 1) else {
            return Err(TestCaseError::fail("resolve_with_facts must succeed"));
        };
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        prop_assert_eq!(resolved_facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, resolved_facts.as_ref()),
            FactsState::Verified(_)
        ));

        // Exact expiry boundary: live at expires_at - 1, expired at expires_at.
        let expires = signed.announcement.expires_at;
        prop_assert!(resolve_with_facts(&world_id, &payload, expires - 1).is_ok());
        prop_assert!(resolve_with_facts(&world_id, &payload, expires).is_err());

        // Plain announcement resolver ignores the sibling _idf record.
        let Ok(plain) = announcement_pkarr::resolve(&world_id, &payload, issued_at + 1) else {
            return Err(TestCaseError::fail("plain announcement resolve must succeed"));
        };
        prop_assert_eq!(plain, signed);
    }

    #[test]
    fn packet_without_facts_resolves_absent(
        world_secret in any::<[u8; 32]>(),
        node_secret in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9_-]{0,15}",
        issued_at in 1_000_000_u64..=2_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&world_secret);
        let world_id = key.verifying_key().to_bytes();
        let fields = build_fields(&key, node_secret, world_name);

        let Ok(mut publisher) = Publisher::new(key, DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("publisher init must succeed"));
        };
        let Ok(item) = publisher.publish(&fields, issued_at * 1_000_000) else {
            return Err(TestCaseError::fail("plain publish must succeed"));
        };
        let payload = item.to_relay_payload();

        let Ok((signed, facts)) = resolve_with_facts(&world_id, &payload, issued_at + 1) else {
            return Err(TestCaseError::fail("resolve_with_facts must succeed"));
        };
        prop_assert!(facts.is_none());
        prop_assert!(matches!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Absent
        ));
    }

    #[test]
    fn mismatched_facts_hash_refused_without_consuming_timestamp(
        world_secret in any::<[u8; 32]>(),
        node_secret in any::<[u8; 32]>(),
        op_secret in any::<[u8; 32]>(),
        wrong_hash in any::<[u8; 32]>(),
        issued_at in 1_000_000_u64..=2_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&world_secret);
        let record = build_facts(
            op_secret,
            "harbor".to_owned(),
            1,
            PersistencePolicy::LocalDurable,
            issued_at,
        );
        prop_assume!(wrong_hash != record.facts.digest_bytes());

        let Ok(mut publisher) = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("publisher init must succeed"));
        };
        let mut wrong_fields = build_fields(&key, node_secret, "harbor".to_owned());
        wrong_fields.facts_hash = Some(wrong_hash);
        prop_assert!(publisher.publish_with_facts(&wrong_fields, &record, issued_at * 1_000_000).is_err());

        // Sequence/timestamp was not consumed by the refused publish.
        let clean_fields = build_fields(&key, node_secret, "harbor".to_owned());
        let Ok(item) = publisher.publish_with_facts(&clean_fields, &record, issued_at * 1_000_000) else {
            return Err(TestCaseError::fail("subsequent publish at same timestamp must succeed"));
        };
        prop_assert_eq!(item.timestamp_us, issued_at * 1_000_000);
    }

    #[test]
    fn forged_facts_signature_and_wrong_world_key_refused(
        world_secret in any::<[u8; 32]>(),
        other_secret in any::<[u8; 32]>(),
        node_secret in any::<[u8; 32]>(),
        op_secret in any::<[u8; 32]>(),
        bit_index in 0_usize..512,
        issued_at in 1_000_000_u64..=2_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&world_secret);
        let world_id = key.verifying_key().to_bytes();
        let other_id = SigningKey::from_bytes(&other_secret).verifying_key().to_bytes();
        prop_assume!(world_id != other_id);

        let fields = build_fields(&key, node_secret, "harbor".to_owned());
        let record = build_facts(
            op_secret,
            "harbor".to_owned(),
            1,
            PersistencePolicy::LocalDurable,
            issued_at,
        );
        let Ok(mut publisher) = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS) else {
            return Err(TestCaseError::fail("publisher init must succeed"));
        };
        let Ok(item) = publisher.publish_with_facts(&fields, &record, issued_at * 1_000_000) else {
            return Err(TestCaseError::fail("publish_with_facts must succeed"));
        };
        let valid_payload = item.to_relay_payload();
        prop_assert!(resolve_facts(&other_id, &valid_payload).is_err());

        // Flip one bit of the operator signature and re-sign the pkarr packet.
        let mut forged = record;
        let byte_idx = bit_index / 8;
        let bit_mask = 1_u8 << (bit_index % 8);
        if let Some(slot) = forged.signature.get_mut(byte_idx) {
            *slot ^= bit_mask;
        }
        let Ok(signed) = announcement_pkarr::resolve(&world_id, &valid_payload, issued_at + 1) else {
            return Err(TestCaseError::fail("resolve valid announcement must succeed"));
        };
        let Ok(ann_bytes) = signed.to_bytes() else {
            return Err(TestCaseError::fail("announcement to_bytes must succeed"));
        };
        let forged_bytes = forged.to_bytes();
        let Ok(dns) = announcement_pkarr::txt_packet_multi(
            &world_id,
            &[
                (RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged_bytes.as_slice()),
            ],
        ) else {
            return Err(TestCaseError::fail("txt_packet_multi must succeed"));
        };
        let Ok(tampered) = PkarrItem::sign_packet(&key, item.timestamp_us, dns) else {
            return Err(TestCaseError::fail("sign_packet must succeed"));
        };
        let tampered_payload = tampered.to_relay_payload();
        prop_assert!(resolve_facts(&world_id, &tampered_payload).is_err());
        prop_assert!(resolve_with_facts(&world_id, &tampered_payload, issued_at + 1).is_err());
    }

    #[test]
    fn duplicate_facts_records_and_corrupt_payloads_rejected(
        world_secret in any::<[u8; 32]>(),
        op_secret in any::<[u8; 32]>(),
        junk in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let key = SigningKey::from_bytes(&world_secret);
        let world_id = key.verifying_key().to_bytes();
        prop_assert!(resolve_facts(&world_id, &junk).is_err());

        let record = build_facts(
            op_secret,
            "harbor".to_owned(),
            1,
            PersistencePolicy::Ephemeral,
            1_763_500_000,
        );
        let rec_bytes = record.to_bytes();
        let Ok(dns) = announcement_pkarr::txt_packet_multi(
            &world_id,
            &[
                (FACTS_RECORD_LABEL, rec_bytes.as_slice()),
                (FACTS_RECORD_LABEL, rec_bytes.as_slice()),
            ],
        ) else {
            return Err(TestCaseError::fail("duplicate _idf packet build must succeed"));
        };
        let Ok(item) = PkarrItem::sign_packet(&key, 1_763_500_000 * 1_000_000, dns) else {
            return Err(TestCaseError::fail("sign_packet must succeed"));
        };
        prop_assert!(resolve_facts(&world_id, &item.to_relay_payload()).is_err());
    }
}
