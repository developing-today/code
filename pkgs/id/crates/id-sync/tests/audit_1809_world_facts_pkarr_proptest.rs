//! Property-based tests for `id_sync::world_facts_pkarr`.
//!
//! Covers `Publisher::publish_with_facts` / `resolve_with_facts` round-trips,
//! `facts_records` extraction under `FACTS_RECORD_LABEL`, `FactsState::Verified`
//! vs `FactsState::Absent` join-plan binding, and error rejection on wrong
//! world keys, corrupted relay payloads, and truncated payloads.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher, resolve};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn make_announcement(world_key: &SigningKey, node_seed: &[u8; 32], name: &str) -> Announcement {
    let node = SigningKey::from_bytes(node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "proptest world".to_owned(),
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

fn make_facts(
    operator_seed: &[u8; 32],
    world_name: &str,
    epoch: u64,
    ruleset: &str,
    issued_at: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(operator_seed);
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
            issued_at,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    #[test]
    fn publish_with_facts_roundtrips_and_verifies_join_state(
        world_seed in arb_seed(),
        node_seed in arb_seed(),
        operator_seed in arb_seed(),
        world_name in "[a-z][a-z0-9-]{0,12}",
        ruleset in "[a-z][a-z0-9-]{0,12}",
        epoch in 1u64..10_000u64,
        issued in 1_700_000_000u64..1_800_000_000u64,
        resolve_offset in 0u64..300u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_bytes = world_key.verifying_key().to_bytes();
        let announcement = make_announcement(&world_key, &node_seed, &world_name);
        let record = make_facts(&operator_seed, &world_name, epoch, &ruleset, issued);

        let mut publisher = match Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Publisher::new failed: {err}");
                return Ok(());
            }
        };
        let item = match publisher.publish_with_facts(&announcement, &record, issued * 1_000_000) {
            Ok(i) => i,
            Err(err) => {
                prop_assert!(false, "publish_with_facts failed: {err}");
                return Ok(());
            }
        };

        // DNS packet carries exactly one `_idf` facts TXT record.
        let extracted = match facts_records(&item.dns_packet, &world_bytes) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "facts_records failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(extracted.len(), 1);

        let payload = item.to_relay_payload();
        let now = issued.saturating_add(resolve_offset);

        // resolve_facts and resolve_with_facts both recover the exact SignedWorldFacts.
        let resolved_only = match resolve_facts(&world_bytes, &payload) {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "resolve_facts failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(resolved_only, Some(record.clone()));

        let (signed, resolved_facts) = match resolve_with_facts(&world_bytes, &payload, now) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "resolve_with_facts failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        prop_assert_eq!(resolved_facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, resolved_facts.as_ref()),
            FactsState::Verified(_)
        ));

        // Plain announcement resolver agrees on the signed announcement.
        let plain = match resolve(&world_bytes, &payload, now) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "announcement_pkarr::resolve failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(plain, signed);
    }

    #[test]
    fn publish_without_facts_resolves_to_absent(
        world_seed in arb_seed(),
        node_seed in arb_seed(),
        world_name in "[a-z][a-z0-9-]{0,12}",
        issued in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_bytes = world_key.verifying_key().to_bytes();
        let announcement = make_announcement(&world_key, &node_seed, &world_name);

        let mut publisher = match Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Publisher::new failed: {err}");
                return Ok(());
            }
        };
        let item = match publisher.publish(&announcement, issued * 1_000_000) {
            Ok(i) => i,
            Err(err) => {
                prop_assert!(false, "publish failed: {err}");
                return Ok(());
            }
        };

        let payload = item.to_relay_payload();
        let (signed, facts) = match resolve_with_facts(&world_bytes, &payload, issued + 10) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "resolve_with_facts failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(facts.is_none());
        prop_assert!(matches!(
            facts_state(&signed.announcement, facts.as_ref()),
            FactsState::Absent
        ));
    }

    #[test]
    fn resolve_facts_rejects_wrong_world_key_and_corrupted_payload(
        world_seed in arb_seed(),
        wrong_seed in arb_seed(),
        node_seed in arb_seed(),
        operator_seed in arb_seed(),
        flip_index in 0usize..64usize,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        let world_bytes = world_key.verifying_key().to_bytes();
        let wrong_bytes = wrong_key.verifying_key().to_bytes();

        let issued = 1_763_500_000u64;
        let announcement = make_announcement(&world_key, &node_seed, "harbor");
        let record = make_facts(&operator_seed, "harbor", 1, "rules", issued);

        let mut publisher = match Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Publisher::new failed: {err}");
                return Ok(());
            }
        };
        let item = match publisher.publish_with_facts(&announcement, &record, issued * 1_000_000) {
            Ok(i) => i,
            Err(err) => {
                prop_assert!(false, "publish_with_facts failed: {err}");
                return Ok(());
            }
        };
        let payload = item.to_relay_payload();

        // Wrong world key fails verification.
        if world_bytes != wrong_bytes {
            prop_assert!(resolve_facts(&wrong_bytes, &payload).is_err());
        }

        // Flipping any byte in the 64-byte pkarr signature fails verification.
        let mut tampered = payload.clone();
        if flip_index < tampered.len() {
            tampered[flip_index] ^= 0xFF;
            prop_assert!(resolve_facts(&world_bytes, &tampered).is_err());
        }

        // Truncated payload fails decode.
        let truncated = &payload[..payload.len().min(32)];
        prop_assert!(resolve_facts(&world_bytes, truncated).is_err());
    }
}

#[test]
fn facts_record_label_matches_spec() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
}
