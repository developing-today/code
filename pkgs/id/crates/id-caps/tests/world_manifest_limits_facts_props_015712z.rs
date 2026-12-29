#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based integration tests for `world_manifest`,
//! `world_limits`, and `world_facts` (run `20261223-015712z`).

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal,
};
use id_caps::world_limits::{
    JOURNAL_ENTRY_OVERHEAD_BYTES, RuntimeLimits, WorldExecutionProfile, WorldMemoryBudget,
    journal_entry_charge,
};
use id_caps::world_manifest::{
    WorldManifest, WorldState, apply, fold_reported_ceiling, plan, round_trip,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `WorldExecutionProfile::resolve` never raises any limit above the hard
    /// server ceiling, preserves server-only burn concurrency fields unchanged,
    /// and `validate()` rejects zero bounds.
    #[test]
    fn world_limits_profile_resolve_never_exceeds_hard_ceiling(
        req_total_mem in prop::option::of(1u64..128_000_000),
        // validate() enforces a 16 MiB floor on native memory.
        req_native_mem in prop::option::of(16_777_216u64..128_000_000),
        req_native_cpu in prop::option::of(1u64..120),
        req_deadline_ms in prop::option::of(1u64..60_000),
        burn_conc in 0usize..16,
        per_acct_conc in 0usize..8,
    ) {
        let mut hard = RuntimeLimits::default();
        hard.guest_burn_concurrency = burn_conc;
        hard.guest_burn_per_account_concurrency = per_acct_conc;

        let profile = WorldExecutionProfile {
            wasm_fuel: None,
            wasm_memory_bytes: None,
            wasm_message_bytes: None,
            native_memory_bytes: req_native_mem,
            native_cpu_seconds: req_native_cpu,
            native_call_deadline_ms: req_deadline_ms,
            total_memory_bytes: req_total_mem,
        };
        prop_assert!(profile.validate().is_ok());

        let resolved = profile.resolve(hard).unwrap();
        prop_assert!(resolved.total_memory_bytes <= hard.total_memory_bytes);
        prop_assert!(resolved.native.memory_bytes <= hard.native.memory_bytes);
        prop_assert!(resolved.native.cpu_seconds <= hard.native.cpu_seconds);
        prop_assert!(resolved.native.call_deadline <= hard.native.call_deadline);
        prop_assert_eq!(resolved.guest_burn_concurrency, burn_conc);
        prop_assert_eq!(resolved.guest_burn_per_account_concurrency, per_acct_conc);

        if let Some(ms) = req_deadline_ms {
            let expected = Duration::from_millis(ms).min(hard.native.call_deadline);
            prop_assert_eq!(resolved.native.call_deadline, expected);
        }

        // Zero total_memory_bytes must fail validation.
        let mut zero_mem = profile;
        zero_mem.total_memory_bytes = Some(0);
        prop_assert!(zero_mem.validate().is_err());
    }

    /// `WorldMemoryBudget` maintains exact accounting, high-water monotonicity,
    /// refusal counting without mutating `charged_bytes`, and saturating release.
    #[test]
    fn world_memory_budget_accounting_and_refusal_invariants(
        limit in 128u64..65_536,
        ops in proptest::collection::vec((any::<bool>(), 0u64..4_096), 1..40),
        payload_len in 0usize..16_384,
    ) {
        prop_assert_eq!(
            journal_entry_charge(payload_len),
            (payload_len as u64).saturating_add(JOURNAL_ENTRY_OVERHEAD_BYTES)
        );

        let mut budget = WorldMemoryBudget::new(limit);
        let mut expected_charged = 0u64;
        let mut expected_hwm = 0u64;
        let mut expected_refusals = 0u64;

        for (is_charge, amount) in ops {
            if is_charge {
                let res = budget.try_charge(amount);
                if expected_charged.saturating_add(amount) <= limit {
                    prop_assert!(res.is_ok());
                    expected_charged += amount;
                    if expected_charged > expected_hwm {
                        expected_hwm = expected_charged;
                    }
                } else {
                    let err = res.unwrap_err();
                    prop_assert_eq!(err.limit_bytes, limit);
                    prop_assert_eq!(err.charged_bytes, expected_charged);
                    prop_assert_eq!(err.requested_bytes, amount);
                    expected_refusals += 1;
                }
            } else {
                budget.release(amount);
                expected_charged = expected_charged.saturating_sub(amount);
            }

            prop_assert_eq!(budget.charged_bytes(), expected_charged);
            prop_assert_eq!(budget.high_water_bytes(), expected_hwm);
            prop_assert_eq!(budget.refusal_count(), expected_refusals);
            prop_assert!(budget.high_water_bytes() >= budget.charged_bytes());
        }
    }

    /// `WorldManifest` round-trips through TOML cleanly and `plan` + `apply`
    /// converges to a zero-step plan on the resulting `WorldState`.
    #[test]
    fn world_manifest_roundtrip_and_plan_apply_convergence(
        seed in any::<u64>(),
        hash_byte in any::<u8>(),
        grant_chat in any::<bool>(),
        req_total_mem in prop::option::of(4096u64..64_000_000),
    ) {
        let hex_hash = format!("{hash_byte:02x}").repeat(32);
        let mut grants = vec!["world.info".to_owned()];
        if grant_chat {
            grants.push("chat.say".to_owned());
        }

        let manifest = WorldManifest {
            module_hash: Some(hex_hash),
            seed: Some(seed),
            grants: Some(grants),
            profile: WorldExecutionProfile {
                total_memory_bytes: req_total_mem,
                ..WorldExecutionProfile::default()
            },
            ..WorldManifest::default()
        };

        prop_assert!(manifest.validate().is_ok());
        let rt = round_trip(&manifest).unwrap();
        prop_assert_eq!(&rt, &manifest);

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(!steps.is_empty());

        let applied = apply(&steps, &mut state).unwrap();
        prop_assert_eq!(applied, steps.len());

        // Re-planning against the converged state must emit zero steps.
        let follow_up = plan(&manifest, &state);
        prop_assert!(follow_up.is_empty());

        // Folding an empty custom ceiling stays Some([]) (not default None).
        prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
    }

    /// `WorldFacts` and `SignedWorldFacts` round-trip canonically, detect
    /// signature tampering, and enforce forward-only epoch and expiry ordering.
    #[test]
    fn world_facts_canonical_roundtrip_epoch_and_expiry_guards(
        op_seed in any::<[u8; 32]>(),
        plat_seed in any::<[u8; 32]>(),
        epoch in 2u64..10_000,
        issued_at in 1_700_000_000u64..1_800_000_000u64,
        ttl in 1u64..86_400u64,
        policy_idx in 0usize..3,
        flip_byte in 0usize..64,
    ) {
        let policies = [
            PersistencePolicy::Ephemeral,
            PersistencePolicy::LocalDurable,
            PersistencePolicy::ReplicatedDurable,
        ];
        let policy = policies[policy_idx];
        prop_assert_eq!(PersistencePolicy::from_name(policy.name()), Some(policy));

        let op_key = SigningKey::from_bytes(&op_seed);
        let plat_key = SigningKey::from_bytes(&plat_seed);
        let op_id = ProviderIdentity::from_verifying_key(&op_key.verifying_key());
        let plat_id = ProviderIdentity::from_verifying_key(&plat_key.verifying_key());
        let platform = roc_world_platform_declaration(plat_id, 1, issued_at);

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "prop-world".to_owned(),
            operator: op_id,
            epoch,
            ruleset: "v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned(), "world.info".to_owned()],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at,
            expires_at: Some(issued_at + ttl),
        };

        let canon = facts.canonical_bytes();
        let parsed = WorldFacts::from_canonical_bytes(&canon).unwrap();
        prop_assert_eq!(&parsed, &facts);
        prop_assert_eq!(parsed.digest(), facts.digest());

        let signed = SignedWorldFacts::sign(facts.clone(), &op_key);
        let wire = signed.to_bytes();
        let decoded = SignedWorldFacts::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify_and_validate(&platform, Some(epoch - 1)).is_ok());

        // Non-advancing epoch must be refused.
        prop_assert_eq!(
            decoded.verify_and_validate(&platform, Some(epoch)),
            Err(WorldFactsRefusal::EpochNotForward {
                previous: epoch,
                offered: epoch,
            })
        );

        // Tampered signature byte must be refused.
        let mut tampered = signed;
        tampered.signature[flip_byte] ^= 0x01;
        prop_assert_eq!(
            tampered.verify_signature(),
            Err(WorldFactsRefusal::BadSignature)
        );

        // Non-increasing expiry must be refused.
        let mut bad_expiry = facts;
        bad_expiry.expires_at = Some(issued_at);
        let bad_signed = SignedWorldFacts::sign(bad_expiry, &op_key);
        prop_assert_eq!(
            bad_signed.verify_and_validate(&platform, None),
            Err(WorldFactsRefusal::ExpiryNotAfterIssue)
        );
    }
}
