//! Property-based tests for `id_sync::world_facts_pkarr`.
//!
//! Covers `FACTS_RECORD_LABEL`, lossless publish/resolve round-trips across
//! visibility modes, absence semantics when published without facts, wrong-key
//! refusal, tampered facts-signature refusal, and panic-free rejection of
//! arbitrary relay payloads.
//!
//! Refs #18843.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    self, DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, RECORD_LABEL,
};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

fn sample_announcement(
    world_key: &SigningKey,
    node_seed: [u8; 32],
    world_name: &str,
    visibility: Visibility,
) -> Announcement {
    let node_key = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: world_name.to_owned(),
        description: "audit proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn sample_facts(
    operator_seed: [u8; 32],
    world_name: &str,
    epoch: u64,
    issued_at: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        &operator,
    )
}

#[test]
fn test_facts_record_label_constant() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
    assert_ne!(FACTS_RECORD_LABEL, RECORD_LABEL);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Publishing an announcement with signed world facts round-trips across
    /// both `Listed` and `Unlisted` visibilities and binds the exact digest.
    #[test]
    fn prop_publish_with_facts_roundtrips_for_both_visibilities(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{0,14}",
        listed in any::<bool>(),
        epoch in 1_u64..10_000,
        issued_s in 1_700_000_000_u64..1_800_000_000_u64,
        offset_s in 0_u64..300,
    ) {
        let visibility = if listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let announcement = sample_announcement(&world_key, node_seed, &world_name, visibility);
        let record = sample_facts(operator_seed, &world_name, epoch, issued_s);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|err| TestCaseError::fail(format!("Publisher::new failed: {err}")))?;
        let item = publisher
            .publish_with_facts(&announcement, &record, issued_s * 1_000_000)
            .map_err(|err| TestCaseError::fail(format!("publish_with_facts failed: {err}")))?;
        let payload = item.to_relay_payload();

        let (signed, resolved_facts) = resolve_with_facts(&world_pub, &payload, issued_s + offset_s)
            .map_err(|err| TestCaseError::fail(format!("resolve_with_facts failed: {err}")))?;
        prop_assert_eq!(signed.announcement.visibility, visibility);
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        prop_assert_eq!(resolved_facts.as_ref(), Some(&record));

        let standalone = resolve_facts(&world_pub, &payload)
            .map_err(|err| TestCaseError::fail(format!("resolve_facts failed: {err}")))?;
        prop_assert_eq!(standalone, Some(record.clone()));

        let raw_records = facts_records(&item.dns_packet, &world_pub)
            .map_err(|err| TestCaseError::fail(format!("facts_records failed: {err}")))?;
        prop_assert_eq!(raw_records.len(), 1);
        let expected_bytes = record.to_bytes();
        prop_assert_eq!(&raw_records[0], &expected_bytes);
    }

    /// Publishing without facts resolves to `None`, and resolving any valid
    /// packet under a different `world_pub` fails closed.
    #[test]
    fn prop_wrong_world_key_and_without_facts_invariants(
        world_seed in any::<[u8; 32]>(),
        other_world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{0,14}",
        issued_s in 1_700_000_000_u64..1_800_000_000_u64,
        offset_s in 0_u64..300,
    ) {
        prop_assume!(world_seed != other_world_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let other_pub = SigningKey::from_bytes(&other_world_seed)
            .verifying_key()
            .to_bytes();
        let announcement = sample_announcement(&world_key, node_seed, &world_name, Visibility::Listed);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|err| TestCaseError::fail(format!("Publisher::new failed: {err}")))?;
        let item = publisher
            .publish(&announcement, issued_s * 1_000_000)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        let payload = item.to_relay_payload();

        let (signed, resolved_facts) = resolve_with_facts(&world_pub, &payload, issued_s + offset_s)
            .map_err(|err| TestCaseError::fail(format!("resolve_with_facts failed: {err}")))?;
        prop_assert_eq!(signed.announcement.facts_hash, None);
        prop_assert_eq!(resolved_facts, None);

        let standalone = resolve_facts(&world_pub, &payload)
            .map_err(|err| TestCaseError::fail(format!("resolve_facts failed: {err}")))?;
        prop_assert_eq!(standalone, None);

        // Wrong world public key must fail closed.
        prop_assert!(resolve_facts(&other_pub, &payload).is_err());
        prop_assert!(resolve_with_facts(&other_pub, &payload, issued_s + offset_s).is_err());
    }

    /// Single-bit tampering of the facts operator signature or arbitrary
    /// unauthenticated relay payloads are rejected without panicking.
    #[test]
    fn prop_tampered_facts_signature_and_arbitrary_payloads_rejected(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        byte_idx in 0_usize..64,
        bit_idx in 0_u8..8,
        issued_s in 1_700_000_000_u64..1_800_000_000_u64,
        garbage in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let announcement = sample_announcement(&world_key, node_seed, "harbor", Visibility::Listed);
        let record = sample_facts(operator_seed, "harbor", 1, issued_s);

        let mut publisher = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS)
            .map_err(|err| TestCaseError::fail(format!("Publisher::new failed: {err}")))?;
        let item = publisher
            .publish_with_facts(&announcement, &record, issued_s * 1_000_000)
            .map_err(|err| TestCaseError::fail(format!("publish_with_facts failed: {err}")))?;
        let signed_ann = announcement_pkarr::resolve(&world_pub, &item.to_relay_payload(), issued_s + 30)
            .map_err(|err| TestCaseError::fail(format!("announcement_pkarr::resolve failed: {err}")))?;
        let signed_ann_bytes = signed_ann
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;

        let mut forged = record;
        forged.signature[byte_idx] ^= 1_u8 << bit_idx;
        let packet = announcement_pkarr::txt_packet_multi(
            &world_pub,
            &[
                (RECORD_LABEL, signed_ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .map_err(|err| TestCaseError::fail(format!("txt_packet_multi failed: {err}")))?;
        let tampered = PkarrItem::sign_packet(&world_key, item.timestamp_us, packet)
            .map_err(|err| TestCaseError::fail(format!("sign_packet failed: {err}")))?;
        let tampered_payload = tampered.to_relay_payload();

        prop_assert!(resolve_facts(&world_pub, &tampered_payload).is_err());
        prop_assert!(resolve_with_facts(&world_pub, &tampered_payload, issued_s + 30).is_err());

        prop_assert!(resolve_facts(&world_pub, &garbage).is_err());
        prop_assert!(resolve_with_facts(&world_pub, &garbage, issued_s + 30).is_err());
    }
}
