//! Property-based tests for `id_sync::world_facts_pkarr` (Crate Audit 1A).
//!
//! Verifies absent-facts resolution, combined announcement + `SignedWorldFacts`
//! pkarr packet round-trips, `facts_records` extraction, `FactsState::Verified`
//! binding against `facts_hash`, and tamper/expiry/wrong-key rejection.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

const BASE_ISSUED: u64 = 1_763_500_000;

fn make_announcement(world_id: [u8; 32], node_id: [u8; 32], name: &str) -> Announcement {
    Announcement {
        world_id,
        name: name.to_owned(),
        description: "facts audit".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn make_facts(
    operator: &SigningKey,
    world_name: &str,
    epoch: u64,
    ruleset: &str,
) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: ruleset.to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_ISSUED,
            expires_at: None,
        },
        operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn publish_without_facts_resolves_absent(
        world_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        world_name in "[a-z]{3,12}",
    ) {
        prop_assume!(world_seed != node_seed);
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");

        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_id = SigningKey::from_bytes(&node_seed)
            .verifying_key()
            .to_bytes();

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|err| TestCaseError::fail(format!("Publisher::new failed: {err}")))?;
        let item = publisher
            .publish(
                &make_announcement(world_id, node_id, &world_name),
                BASE_ISSUED.saturating_mul(1_000_000),
            )
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        let records = facts_records(&item.dns_packet, &world_id)
            .map_err(|err| TestCaseError::fail(format!("facts_records failed: {err}")))?;
        prop_assert!(records.is_empty());

        let payload = item.to_relay_payload();
        let facts_only = resolve_facts(&world_id, &payload)
            .map_err(|err| TestCaseError::fail(format!("resolve_facts failed: {err}")))?;
        prop_assert_eq!(facts_only, None);

        let (signed, facts) = resolve_with_facts(&world_id, &payload, BASE_ISSUED + 60)
            .map_err(|err| TestCaseError::fail(format!("resolve_with_facts failed: {err}")))?;
        prop_assert_eq!(signed.announcement.world_id, world_id);
        prop_assert_eq!(facts, None);
    }

    #[test]
    fn publish_with_facts_roundtrips_verified_and_rejects_tamper(
        world_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        op_seed in prop::array::uniform32(any::<u8>()),
        world_name in "[a-z]{3,12}",
        ruleset in "[a-z-]{3,16}",
        epoch in 1_u64..=10_000_u64,
        flip_idx in 0_usize..160_usize,
    ) {
        prop_assume!(world_seed != node_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_id = SigningKey::from_bytes(&node_seed)
            .verifying_key()
            .to_bytes();
        let operator = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&operator, &world_name, epoch, &ruleset);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS)
            .map_err(|err| TestCaseError::fail(format!("Publisher::new failed: {err}")))?;
        let item = publisher
            .publish_with_facts(
                &make_announcement(world_id, node_id, &world_name),
                &record,
                BASE_ISSUED.saturating_mul(1_000_000),
            )
            .map_err(|err| TestCaseError::fail(format!("publish_with_facts failed: {err}")))?;

        let raw_records = facts_records(&item.dns_packet, &world_id)
            .map_err(|err| TestCaseError::fail(format!("facts_records failed: {err}")))?;
        prop_assert_eq!(raw_records.len(), 1);

        let payload = item.to_relay_payload();
        let (signed, resolved_facts) =
            resolve_with_facts(&world_id, &payload, BASE_ISSUED.saturating_add(60))
                .map_err(|err| TestCaseError::fail(format!("resolve_with_facts failed: {err}")))?;

        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        let Some(resolved_facts) = resolved_facts else {
            return Err(TestCaseError::fail("expected Some(SignedWorldFacts)"));
        };
        prop_assert_eq!(&resolved_facts, &record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));

        prop_assert!(resolve_with_facts(&node_id, &payload, BASE_ISSUED + 60).is_err());
        prop_assert!(
            resolve_with_facts(&world_id, &payload, signed.announcement.expires_at).is_err()
        );

        let mut tampered = payload;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert!(resolve_with_facts(&world_id, &tampered, BASE_ISSUED + 60).is_err());
    }
}
