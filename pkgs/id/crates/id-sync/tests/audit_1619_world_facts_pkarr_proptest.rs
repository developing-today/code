//! Property-based tests for `id_sync::world_facts_pkarr`:
//! signed pkarr packet round-trips with and without sibling `_idf` facts records,
//! `facts_hash` binding verification, wrong-key rejection, and payload corruption.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, resolve_facts, resolve_with_facts};
use proptest::prelude::*;

const ISSUED_BASE: u64 = 1_763_500_000;

fn build_announcement(world_key: &SigningKey, node_seed: [u8; 32], name: String) -> Announcement {
    let node = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "proptest world facts".to_owned(),
        subject: Subject::Endpoint {
            node_id: node.verifying_key().to_bytes(),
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

fn build_facts(
    operator_seed: [u8; 32],
    world_name: String,
    epoch: u64,
    ruleset: String,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name,
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: ISSUED_BASE,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn publish_with_facts_roundtrips_and_verifies_hash_binding(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,15}",
        ruleset in "[a-z][a-z0-9-]{1,15}",
        epoch in 1u64..10_000,
        elapsed_secs in 1u64..3_600,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world = key.verifying_key().to_bytes();
        let fields = build_announcement(&key, node_seed, world_name.clone());
        let record = build_facts(operator_seed, world_name, epoch, ruleset);

        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Publisher::new failed: {err:#}"))),
        };
        let item = match publisher.publish_with_facts(&fields, &record, ISSUED_BASE * 1_000_000) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("publish_with_facts failed: {err:#}"))),
        };
        let payload = item.to_relay_payload();

        let (signed, facts_opt) = match resolve_with_facts(&world, &payload, ISSUED_BASE + elapsed_secs) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("resolve_with_facts failed: {err:#}"))),
        };
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        let Some(facts) = facts_opt else {
            return Err(TestCaseError::fail("expected Some(SignedWorldFacts), got None"));
        };
        prop_assert_eq!(&facts, &record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&facts)),
            FactsState::Verified(_)
        ));
    }

    #[test]
    fn publish_without_facts_resolves_to_absent(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{1,15}",
        elapsed_secs in 1u64..3_600,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world = key.verifying_key().to_bytes();
        let fields = build_announcement(&key, node_seed, world_name);

        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Publisher::new failed: {err:#}"))),
        };
        let item = match publisher.publish(&fields, ISSUED_BASE * 1_000_000) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("publish failed: {err:#}"))),
        };
        let payload = item.to_relay_payload();

        let (signed, facts_opt) = match resolve_with_facts(&world, &payload, ISSUED_BASE + elapsed_secs) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("resolve_with_facts failed: {err:#}"))),
        };
        prop_assert_eq!(signed.announcement.facts_hash, None);
        prop_assert_eq!(facts_opt, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));
    }

    #[test]
    fn resolve_facts_rejects_wrong_world_key_and_corrupted_payload(
        world_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..64,
    ) {
        prop_assume!(world_seed != other_seed);
        let key = SigningKey::from_bytes(&world_seed);
        let world = key.verifying_key().to_bytes();
        let other_world = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        prop_assume!(world != other_world);

        let fields = build_announcement(&key, node_seed, "harbor".to_owned());
        let record = build_facts(operator_seed, "harbor".to_owned(), 1, "rules".to_owned());

        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("Publisher::new failed: {err:#}"))),
        };
        let item = match publisher.publish_with_facts(&fields, &record, ISSUED_BASE * 1_000_000) {
            Ok(i) => i,
            Err(err) => return Err(TestCaseError::fail(format!("publish_with_facts failed: {err:#}"))),
        };
        let mut payload = item.to_relay_payload();

        // Wrong world key must fail pkarr verification.
        prop_assert!(resolve_facts(&other_world, &payload).is_err());
        prop_assert!(resolve_with_facts(&other_world, &payload, ISSUED_BASE + 60).is_err());

        // Flipping a bit in the signature/payload prefix must fail verification.
        let pos = flip_idx % payload.len();
        payload[pos] ^= 0x01;
        prop_assert!(resolve_facts(&world, &payload).is_err());
    }
}

#[test]
fn facts_record_label_is_stable() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
}
