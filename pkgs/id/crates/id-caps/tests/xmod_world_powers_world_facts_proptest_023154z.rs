//! Cross-module property-based tests for `world_powers` and `world_facts`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-27T02:31:54Z
//! - Timestamp (America/Chicago): 2026-12-26T20:31:54-06:00
//! - Randomization seed: `Gemini|2026-12-27T02:31:54Z|2026-12-26T20:31:54-06:00`
//! - Refs: #4403, #25105

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn policy_strategy() -> impl Strategy<Value = PersistencePolicy> {
    prop_oneof![
        Just(PersistencePolicy::Ephemeral),
        Just(PersistencePolicy::LocalDurable),
        Just(PersistencePolicy::ReplicatedDurable),
    ]
}

proptest! {
    #[test]
    fn prop_world_powers_bit_algebra_and_scope_implication(
        raw_a in any::<u16>(),
        raw_b in any::<u16>(),
        scope_bits in 0u8..=0b0111_1111,
        tag in "[a-z][a-z0-9_-]{0,12}",
    ) {
        let mask = WorldPowers::all_recognized().bits();
        prop_assert_eq!(WorldPowers::from_bits(raw_a).is_some(), raw_a & !mask == 0);

        let a = WorldPowers::from_bits(raw_a & mask).unwrap_or(WorldPowers::EMPTY);
        let b = WorldPowers::from_bits(raw_b & mask).unwrap_or(WorldPowers::EMPTY);

        // Boolean algebra & count/round-trip laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.difference(b).intersect(b), WorldPowers::EMPTY);
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);
        prop_assert_eq!(a.contains(b), a.intersect(b) == b);
        prop_assert_eq!(a.is_empty(), a.count() == 0);

        let names: Vec<&str> = a.names().collect();
        prop_assert_eq!(names.len() as u32, a.count());
        prop_assert_eq!(WorldPowers::from_names(names), Some(a));

        // Effective powers = implied_by(scopes) union granted.
        let scopes = WorldScopes::from_bits(scope_bits).unwrap_or(WorldScopes::EMPTY);
        let implied = WorldPowers::implied_by(scopes);
        let eff = WorldPowers::effective(scopes, a);
        prop_assert_eq!(eff, implied.union(a));
        prop_assert!(eff.contains(implied));
        prop_assert!(eff.contains(a));

        // Muted tag requires MUTE; all other tags require TAG.
        let required = power_to_change_tag(&tag);
        if tag == MUTED_TAG {
            prop_assert_eq!(required, WorldPowers::MUTE);
        } else {
            prop_assert_eq!(required, WorldPowers::TAG);
        }
    }

    #[test]
    fn prop_signed_world_facts_roundtrip_and_epoch_monotonicity(
        world in "[a-z][a-z0-9-]{2,14}",
        ruleset in "[a-z][a-z0-9-]{2,14}",
        policy in policy_strategy(),
        epoch in 1u64..=10_000,
        prev_epoch in 0u64..=10_000,
        issued_at in 1_000_000u64..=2_000_000_000,
        op_seed in any::<[u8; 32]>(),
        plat_seed in any::<[u8; 32]>(),
        flip_byte_idx in 0usize..=63,
    ) {
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));

        let op_key = SigningKey::from_bytes(&op_seed);
        let plat_key = SigningKey::from_bytes(&plat_seed);
        let platform = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&plat_key.verifying_key()),
            1,
            issued_at,
        );

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec!["chat.say".to_owned(), "world.info".to_owned()],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: None,
        };

        // Canonical bytes round-trip & digest determinism.
        let canon = facts.canonical_bytes();
        let decoded_facts = WorldFacts::from_canonical_bytes(&canon);
        prop_assert_eq!(decoded_facts, Ok(facts.clone()));
        prop_assert_eq!(facts.digest().len(), 64);

        // Signed wire bytes round-trip & signature verification.
        let signed = SignedWorldFacts::sign(facts, &op_key);
        let wire = signed.to_bytes();
        let decoded = SignedWorldFacts::from_bytes(&wire);
        prop_assert_eq!(decoded, Ok(signed.clone()));
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        // Flipping any signature byte breaks verification.
        let mut tampered = wire;
        tampered[flip_byte_idx] ^= 0x01;
        if let Ok(bad_signed) = SignedWorldFacts::from_bytes(&tampered) {
            prop_assert_eq!(
                bad_signed.verify_signature(),
                Err(WorldFactsRefusal::BadSignature)
            );
        }

        // Forward-only epoch enforcement.
        let validation = signed.verify_and_validate(&platform, Some(prev_epoch));
        if epoch <= prev_epoch {
            prop_assert_eq!(
                validation,
                Err(WorldFactsRefusal::EpochNotForward {
                    previous: prev_epoch,
                    candidate: epoch,
                })
            );
        } else {
            prop_assert_eq!(validation, Ok(()));
        }
    }
}
