//! Cross-module property-based tests for `world_facts`, `world_scopes`, and
//! `ceiling_audit` (`20261224-100430z`).
//!
//! Verifies:
//! - `SignedWorldFacts` canonical wire round-trip, Ed25519 tamper detection,
//!   and `verify_and_validate` epoch monotonicity against `PlatformDeclaration`.
//! - `WorldScopes` lattice attenuation (`attenuate` succeeds iff `contains`),
//!   `implied` idempotence, and `ALL` vs `all_recognized` admin-bit separation.
//! - `ceiling_audit` purity-ceiling antitonicity, fail-closed `UnscopedImpure`
//!   reporting, and `audit_declared_purity` lattice agreement with
//!   `PROVIDER_REGISTRY`.

use ed25519_dalek::SigningKey;
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_policy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

fn arb_recognized_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid recognized scope bits", WorldScopes::from_bits)
}

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_signed_world_facts_roundtrip_and_epoch_monotonicity(
        key_bytes in prop::array::uniform32(any::<u8>()),
        world in "[a-z][a-z0-9_-]{0,16}",
        ruleset in "[a-z][a-z0-9_-]{0,16}",
        epoch in 1u64..=10_000u64,
        policy in arb_policy(),
        issued_at in 1u64..=1_900_000_000u64,
        flip_bit in 0u8..8u8,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let operator = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let platform = roc_world_platform_declaration(operator.clone(), 1, issued_at);

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator,
            epoch,
            ruleset,
            exercised_capabilities: vec!["time.now".to_owned()],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at.saturating_add(3600)),
        };

        let signed = SignedWorldFacts::sign(facts.clone(), &key);
        let wire = signed.to_bytes();
        let Ok(decoded) = SignedWorldFacts::from_bytes(&wire) else {
            prop_assert!(false, "signed world facts wire encoding must round-trip");
            return Ok(());
        };
        prop_assert_eq!(&decoded.facts, &facts);
        let validated = decoded.verify_and_validate(&platform, None);
        prop_assert!(validated.is_ok(), "validate failed: {validated:?}");
        prop_assert!(decoded.verify_and_validate(&platform, Some(epoch - 1)).is_ok());
        prop_assert!(decoded.verify_and_validate(&platform, Some(epoch)).is_err());

        // Single-bit signature tamper must fail verification.
        let mut tampered = decoded;
        tampered.signature[0] ^= 1u8 << flip_bit;
        prop_assert!(tampered.verify_signature().is_err());
    }

    #[test]
    fn prop_world_scopes_attenuation_and_implied_lattice(
        parent in arb_recognized_scopes(),
        requested in arb_recognized_scopes(),
    ) {
        let attenuated = parent.attenuate(requested);
        let expected_attenuated = if parent.contains(WorldScopes::DELEGATE)
            && requested.contains(WorldScopes::JOIN)
            && parent.implied().contains(requested)
        {
            Some(requested)
        } else {
            None
        };
        prop_assert_eq!(attenuated, expected_attenuated);

        let imp = parent.implied();
        prop_assert!(imp.contains(parent));
        prop_assert_eq!(imp.implied(), imp);
        if parent.contains(WorldScopes::CHAT) {
            prop_assert!(imp.contains(WorldScopes::HISTORY));
        }
        prop_assert!(!WorldScopes::ALL.is_builder());
        prop_assert!(!WorldScopes::ALL.is_moderator());
        prop_assert!(WorldScopes::all_recognized().is_builder());
        prop_assert!(WorldScopes::all_recognized().is_moderator());
    }

    #[test]
    fn prop_ceiling_audit_antitone_and_declared_purity_order(
        a in arb_purity_level(),
        b in arb_purity_level(),
        pairs in prop::collection::vec((0usize..200usize, arb_purity_level()), 0..=8),
    ) {
        let (low, high) = if a <= b { (a, b) } else { (b, a) };
        let base = audit_default_registry();
        let audit_low = audit_default_registry_with_purity_ceiling(low);
        let audit_high = audit_default_registry_with_purity_ceiling(high);

        prop_assert_eq!(&audit_low.entries, &base.entries);
        prop_assert_eq!(&audit_high.entries, &base.entries);
        prop_assert!(audit_high.purity_findings().count() <= audit_low.purity_findings().count());

        let expected_unscoped = base
            .in_default_ceiling()
            .filter(|entry| entry.min_purity_level == PurityLevel::UnscopedImpure)
            .count();
        let actual_unscoped = audit_high
            .purity_findings()
            .filter(|finding| matches!(finding, CeilingAuditFinding::UnscopedImpureInDefaultCeiling { .. }))
            .count();
        prop_assert_eq!(actual_unscoped, expected_unscoped);

        let entries = PROVIDER_REGISTRY.entries();
        prop_assert!(!entries.is_empty());
        let decls: Vec<(&'static str, PurityLevel)> = pairs
            .into_iter()
            .map(|(idx, declared)| (entries[idx % entries.len()].name, declared))
            .collect();
        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &decls);
        let expected_violations = decls
            .iter()
            .filter(|(name, declared)| {
                let derived = PROVIDER_REGISTRY.min_purity_level_for_name(name);
                derived > *declared || !derived.is_certified()
            })
            .count();
        prop_assert_eq!(findings.len(), expected_violations);
    }
}
