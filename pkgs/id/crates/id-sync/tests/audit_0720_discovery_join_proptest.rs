//! Property-based tests for `id_sync::discovery_join` routing, facts, and disclosure invariants (#4406, #25105).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use proptest::prelude::*;

fn build_facts(op_seed: [u8; 32], epoch: u64, issued_at: u64) -> SignedWorldFacts {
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

fn build_announcement(
    world_seed: [u8; 32],
    node_id: [u8; 32],
    issued_at: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    let key = SigningKey::from_bytes(&world_seed);
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "discovery join proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["join".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(3_600),
        seq: 1,
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn route_for_relay_required_never_opens_direct_and_rejects_missing_relay(
        relay_id in 0u32..100_000,
    ) {
        let config = ClientDiscoveryConfig::fresh_self_host().with_relay_required(true);
        let relay = format!("https://relay-{relay_id}.example");

        let Ok(route) = route_for(&config, Some(relay.as_str())) else {
            return Err(TestCaseError::fail("expected RelayOnly route when relay is present"));
        };
        prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay });
        prop_assert!(!route.opens_direct());
        prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);

        prop_assert!(route_for(&config, None).is_err());
    }

    #[test]
    fn route_for_direct_allowed_preserves_optional_relay_and_disclosure(
        has_relay in any::<bool>(),
        relay_id in 0u32..100_000,
    ) {
        let config = ClientDiscoveryConfig::fresh_self_host().with_relay_required(false);
        let relay = has_relay.then(|| format!("https://relay-{relay_id}.example"));

        let Ok(route) = route_for(&config, relay.as_deref()) else {
            return Err(TestCaseError::fail("expected DirectAllowed route to succeed"));
        };
        prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay });
        prop_assert!(route.opens_direct());
        prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
    }

    #[test]
    fn facts_state_verified_when_hash_and_signature_match(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
    ) {
        let record = build_facts(op_seed, epoch, issued_at);
        let announcement = build_announcement(
            world_seed,
            node_id,
            issued_at,
            Some(record.facts.digest_bytes()),
        );

        let state = facts_state(&announcement, Some(&record));
        prop_assert!(state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_VERIFIED_DISCLOSURE);
        prop_assert_eq!(state, FactsState::Verified(record));
    }

    #[test]
    fn facts_state_absent_whenever_no_record_supplied(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        facts_hash in any::<Option<[u8; 32]>>(),
    ) {
        let announcement = build_announcement(world_seed, node_id, issued_at, facts_hash);
        let state = facts_state(&announcement, None);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
        prop_assert_eq!(state, FactsState::Absent);
    }

    #[test]
    fn facts_state_mismatched_on_unbound_wrong_hash_or_bad_signature(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        other_op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
    ) {
        prop_assume!(op_seed != other_op_seed);
        let record = build_facts(op_seed, epoch, issued_at);
        let digest = record.facts.digest_bytes();

        // 1. Unbound announcement with supplied record.
        let unbound_ann = build_announcement(world_seed, node_id, issued_at, None);
        let unbound_state = facts_state(&unbound_ann, Some(&record));
        prop_assert!(!unbound_state.is_verified());
        prop_assert_eq!(unbound_state.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        prop_assert!(matches!(unbound_state, FactsState::Mismatched(_)));

        // 2. Wrong bound hash.
        let mut wrong_digest = digest;
        wrong_digest[0] ^= 0xFF;
        let wrong_hash_ann = build_announcement(world_seed, node_id, issued_at, Some(wrong_digest));
        let wrong_hash_state = facts_state(&wrong_hash_ann, Some(&record));
        prop_assert!(!wrong_hash_state.is_verified());
        prop_assert_eq!(wrong_hash_state.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        prop_assert!(matches!(wrong_hash_state, FactsState::Mismatched(_)));

        // 3. Matching hash but signature produced by a different operator key.
        let mut forged = record.clone();
        let other_key = SigningKey::from_bytes(&other_op_seed);
        forged.signature = SignedWorldFacts::sign(forged.facts.clone(), &other_key).signature;
        let bound_ann = build_announcement(world_seed, node_id, issued_at, Some(digest));
        let forged_state = facts_state(&bound_ann, Some(&forged));
        prop_assert!(!forged_state.is_verified());
        prop_assert_eq!(forged_state.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        prop_assert!(matches!(forged_state, FactsState::Mismatched(_)));
    }

    #[test]
    fn client_discovery_config_subscription_idempotence_and_flags(
        reg_a in any::<[u8; 32]>(),
        reg_b in any::<[u8; 32]>(),
        relay_req in any::<bool>(),
        facts_req in any::<bool>(),
    ) {
        prop_assume!(reg_a != reg_b);
        let mut config = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_req)
            .with_facts_required(facts_req);

        prop_assert!(config.is_invite_only());
        prop_assert_eq!(config.subscription_count(), 0);
        prop_assert_eq!(config.relay_required, relay_req);
        prop_assert_eq!(config.facts_required, facts_req);

        config.subscribe(reg_a);
        config.subscribe(reg_a);
        prop_assert!(!config.is_invite_only());
        prop_assert!(config.is_subscribed(&reg_a));
        prop_assert_eq!(config.subscription_count(), 1);

        config.subscribe(reg_b);
        prop_assert_eq!(config.subscription_count(), 2);

        config.unsubscribe(&reg_a);
        prop_assert!(!config.is_subscribed(&reg_a));
        prop_assert!(config.is_subscribed(&reg_b));
        prop_assert_eq!(config.subscription_count(), 1);
    }
}
