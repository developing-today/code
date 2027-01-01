//! Property-based tests for `id_caps::cap_class` and `id_caps::world_facts`.

use ed25519_dalek::SigningKey;
use id_caps::cap_class::{
    CAP_CLASSES, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class, resolve_cap_class,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_cap_class_lookup_and_fail_closed_invariants(
        class_idx in 0usize..CAP_CLASSES.len(),
        cat_idx in 0usize..CATALOG.len(),
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let entry = &CAP_CLASSES[class_idx];
        prop_assert_eq!(cap_class(entry.id), Some(entry));
        prop_assert!(is_known_cap_class(entry.id));
        prop_assert_eq!(resolve_cap_class(entry.id), entry);
        prop_assert_eq!(entry.disclosing(), !entry.is_none());

        let unknown_id = format!("unknown.class.{unknown_suffix}");
        prop_assert_eq!(cap_class(&unknown_id), None);
        prop_assert!(!is_known_cap_class(&unknown_id));
        prop_assert_eq!(resolve_cap_class(&unknown_id), &UNKNOWN_CAP_CLASS);
        prop_assert!(resolve_cap_class(&unknown_id).is_unknown());

        let cat_class = PROVIDER_REGISTRY.class_for_name(CATALOG[cat_idx]);
        prop_assert!(is_known_cap_class(cat_class.id));
        prop_assert_eq!(
            PROVIDER_REGISTRY.class_for_name(&unknown_id),
            &UNKNOWN_CAP_CLASS
        );
    }

    #[test]
    fn prop_persistence_policy_wire_round_trip(
        policy_idx in 0usize..3,
        unknown_suffix in "[a-z0-9]{1,10}",
    ) {
        const POLICIES: [PersistencePolicy; 3] = [
            PersistencePolicy::Ephemeral,
            PersistencePolicy::LocalDurable,
            PersistencePolicy::ReplicatedDurable,
        ];
        let p = POLICIES[policy_idx];
        prop_assert_eq!(PersistencePolicy::from_name(p.name()), Some(p));
        let bad = format!("invalid-policy-{unknown_suffix}");
        prop_assert_eq!(PersistencePolicy::from_name(&bad), None);
    }

    #[test]
    fn prop_world_facts_canonical_and_signed_round_trip(
        world in "[a-z][a-z0-9_-]{1,12}",
        ruleset in "[a-z][a-z0-9_-]{1,12}",
        epoch in 1u64..10_000,
        issued_at in 1_000_000u64..2_000_000_000,
        expires_delta in proptest::option::of(1u64..100_000),
        policy_idx in 0usize..3,
        key_bytes in any::<[u8; 32]>(),
    ) {
        const POLICIES: [PersistencePolicy; 3] = [
            PersistencePolicy::Ephemeral,
            PersistencePolicy::LocalDurable,
            PersistencePolicy::ReplicatedDurable,
        ];
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&signing_key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec!["chat.say".to_owned(), "world.info".to_owned()],
            persistence_policy: POLICIES[policy_idx],
            platform_digest: "a".repeat(64),
            issued_at,
            expires_at: expires_delta.map(|d| issued_at.saturating_add(d)),
        };

        let canon = facts.canonical_bytes();
        prop_assert_eq!(WorldFacts::from_canonical_bytes(&canon), Ok(facts.clone()));
        prop_assert_eq!(facts.digest().len(), 64);
        prop_assert_eq!(facts.digest(), facts.digest());
        if !canon.is_empty() {
            prop_assert!(WorldFacts::from_canonical_bytes(&canon[..canon.len() - 1]).is_err());
        }

        let signed = SignedWorldFacts::sign(facts, &signing_key);
        let wire = signed.to_bytes();
        let decoded = SignedWorldFacts::from_bytes(&wire);
        prop_assert_eq!(decoded, Ok(signed.clone()));
        prop_assert_eq!(signed.verify_signature(), Ok(()));
    }
}
