//! Cross-module property-based tests for `world_facts`, `world_limits`,
//! and `platform_declaration` (run `2026-12-25T01:04:05Z`, `Refs #4403`, `Refs #25105`).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PlatformRefusal, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration, validate_platform_declaration,
};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal, validate_world_facts,
};
use id_caps::world_limits::{
    RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget, journal_entry_charge,
};
use proptest::prelude::*;

fn key_from_byte(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn persistence_policy_round_trip_and_unknown_rejection(
        variant in 0u8..3u8,
        unknown in "policy_[a-z0-9]{1,10}",
    ) {
        let policy = match variant {
            0 => PersistencePolicy::Ephemeral,
            1 => PersistencePolicy::LocalDurable,
            _ => PersistencePolicy::ReplicatedDurable,
        };
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));
        prop_assert_eq!(PersistencePolicy::from_name(&unknown), None);
    }

    #[test]
    fn signed_world_facts_wire_round_trip_and_platform_validation(
        op_seed in 1u8..200u8,
        plat_seed in 1u8..200u8,
        epoch in 1u64..1_000u64,
        issued_at in 1_700_000_000u64..1_800_000_000u64,
        ttl in 1u64..86_400u64,
        world_name in "[a-z][a-z0-9-]{2,14}",
        ruleset in "[a-z][a-z0-9-]{2,12}",
        use_unknown_cap in any::<bool>(),
    ) {
        let op_key = key_from_byte(op_seed);
        let plat_key = key_from_byte(plat_seed);
        let platform = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&plat_key.verifying_key()),
            epoch,
            issued_at,
        );
        let signed_plat = SignedPlatformDeclaration::sign(platform.clone(), &plat_key);
        prop_assert_eq!(signed_plat.verify_and_validate(None), Ok(()));
        prop_assert_eq!(
            validate_platform_declaration(&platform, Some(epoch)),
            Err(PlatformRefusal::NonAdvancingEpoch {
                previous: epoch,
                got: epoch,
            })
        );

        let mut exercised = vec!["world.info".to_string()];
        if use_unknown_cap {
            exercised.push("nonexistent.cap.xyz".to_string());
        }
        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_string(),
            world: world_name,
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: exercised,
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at + ttl),
        };

        let signed = SignedWorldFacts::sign(facts.clone(), &op_key);
        let bytes = signed.to_bytes();
        let decoded = SignedWorldFacts::from_bytes(&bytes);
        prop_assert_eq!(decoded, Ok(signed.clone()));
        prop_assert_eq!(signed.verify_signature(), Ok(()));

        // Truncated wire bytes and trailing garbage must be rejected.
        if bytes.len() > 65 {
            prop_assert!(matches!(
                SignedWorldFacts::from_bytes(&bytes[..bytes.len() - 1]),
                Err(WorldFactsRefusal::MalformedEncoding)
            ));
        }
        let mut extended = bytes;
        extended.push(0xAA);
        prop_assert!(matches!(
            SignedWorldFacts::from_bytes(&extended),
            Err(WorldFactsRefusal::MalformedEncoding)
        ));

        let val = validate_world_facts(&facts, &platform, None);
        if use_unknown_cap {
            prop_assert!(matches!(val, Err(WorldFactsRefusal::UnrecognizedCapability(_))));
        } else {
            prop_assert_eq!(val, Ok(()));
            // Same epoch must be refused as non-advancing.
            prop_assert!(matches!(
                validate_world_facts(&facts, &platform, Some(epoch)),
                Err(WorldFactsRefusal::NonAdvancingEpoch { .. })
            ), "expected WorldFactsRefusal::NonAdvancingEpoch");
        }
    }

    #[test]
    fn platform_declaration_expiry_and_digest_determinism(
        plat_seed in 1u8..200u8,
        epoch in 1u64..10_000u64,
        issued_at in 1_700_000_000u64..1_800_000_000u64,
        ttl in 1u64..100_000u64,
    ) {
        let key = key_from_byte(plat_seed);
        let mut decl = gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            issued_at,
        );
        let exp = issued_at + ttl;
        decl.expires_at = Some(exp);

        prop_assert_eq!(decl.canonical_bytes(), decl.canonical_bytes());
        prop_assert_eq!(decl.digest(), decl.digest());
        prop_assert!(!decl.is_expired_at(exp.saturating_sub(1)));
        prop_assert!(decl.is_expired_at(exp));
        prop_assert!(decl.is_expired_at(exp.saturating_add(1)));
    }

    #[test]
    fn world_memory_budget_conservation_and_profile_clamping(
        limit in 1024u64..1_000_000u64,
        charge_a in 1u64..800_000u64,
        charge_b in 1u64..800_000u64,
        release_amt in 0u64..800_000u64,
        payload_len_a in 0usize..4096usize,
        payload_len_b in 0usize..4096usize,
    ) {
        let mut budget = WorldMemoryBudget::new(limit);
        prop_assert_eq!(budget.remaining_bytes(), limit);
        prop_assert_eq!(budget.charged_bytes(), 0);

        let mut expected_charged = 0u64;
        let mut expected_high_water = 0u64;
        let mut expected_refusals = 0u64;

        for req in [charge_a, charge_b] {
            let res = budget.try_charge(req);
            if expected_charged.saturating_add(req) <= limit {
                prop_assert!(res.is_ok());
                expected_charged += req;
                expected_high_water = expected_high_water.max(expected_charged);
            } else {
                expected_refusals += 1;
                prop_assert!(res.is_err());
                if let Err(refusal) = res {
                    prop_assert_eq!(refusal.limit_bytes, limit);
                    prop_assert_eq!(refusal.charged_bytes, expected_charged);
                    prop_assert_eq!(refusal.requested_bytes, req);
                    prop_assert_eq!(
                        refusal.deficit_bytes(),
                        expected_charged.saturating_add(req).saturating_sub(limit)
                    );
                }
            }
        }

        prop_assert_eq!(budget.charged_bytes(), expected_charged);
        prop_assert_eq!(budget.high_water_bytes(), expected_high_water);
        prop_assert_eq!(budget.refusal_count(), expected_refusals);
        prop_assert_eq!(budget.remaining_bytes(), limit - expected_charged);

        budget.release(release_amt);
        prop_assert_eq!(budget.charged_bytes(), expected_charged.saturating_sub(release_amt));
        prop_assert_eq!(budget.high_water_bytes(), expected_high_water);

        // journal_entry_charge is monotone in serialized_len.
        let lo = payload_len_a.min(payload_len_b);
        let hi = payload_len_a.max(payload_len_b);
        prop_assert!(journal_entry_charge(lo) <= journal_entry_charge(hi));

        // WorldExecutionProfile::resolve clamps total_memory_bytes to hard ceiling.
        let hard = RuntimeLimits::default();
        let profile = WorldExecutionProfile {
            wasm_fuel: None,
            wasm_memory_bytes: None,
            wasm_message_bytes: None,
            native_memory_bytes: None,
            native_cpu_seconds: None,
            native_call_deadline_ms: None,
            total_memory_bytes: Some(hard.total_memory_bytes.saturating_add(limit)),
        };
        if let Ok(resolved) = profile.resolve(hard.clone()) {
            prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
        }
    }
}
