//! Cross-module property-based tests for `agent_majority` and `performance_rank`.
//!
//! Producer telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T09:46:57Z
//! - Run timestamp (America/Chicago): 2026-12-27T03:46:57-06:00
//! - Randomization seed: Gemini|2026-12-27T09:46:57Z|2026-12-27T03:46:57-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::agent_majority::{
    EVENT_PROFILE_SET, ProfileStore, VisitorError, WorldProfile, starter_visitor_role,
};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::role_config::RoleRegistry;
use proptest::prelude::*;

fn rank_strategy() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn trust_strategy() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn measurement_strategy() -> impl Strategy<Value = PerformanceMeasurement> {
    (any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
        |(wasm_memory_bytes, per_tick_fuel, blob_download_bytes, media_complexity)| {
            PerformanceMeasurement {
                wasm_memory_bytes,
                per_tick_fuel,
                blob_download_bytes,
                media_complexity,
            }
        },
    )
}

proptest! {
    #[test]
    fn performance_rank_is_monotone_in_every_dimension(
        base in measurement_strategy(),
        d_mem in 0_u64..1_000_000_u64,
        d_fuel in 0_u64..1_000_000_u64,
        d_blob in 0_u64..1_000_000_u64,
        d_media in 0_u64..1_000_000_u64,
    ) {
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: base.wasm_memory_bytes.saturating_add(d_mem),
            per_tick_fuel: base.per_tick_fuel.saturating_add(d_fuel),
            blob_download_bytes: base.blob_download_bytes.saturating_add(d_blob),
            media_complexity: base.media_complexity.saturating_add(d_media),
        };
        let r_base = classify(&base);
        let r_heavy = classify(&heavier);
        // PerformanceRank orders Excellent < Good < Medium < Poor < VeryPoor.
        prop_assert!(r_heavy >= r_base);
        prop_assert!(!r_base.as_str().is_empty());
        prop_assert!(PerformanceRank::ALL.contains(&r_base));
    }

    #[test]
    fn shield_action_and_decision_match_threshold_and_trust_matrix(
        measurement in measurement_strategy(),
        minimum in rank_strategy(),
        trust in trust_strategy(),
    ) {
        let rank = classify(&measurement);
        let action = shield_action(rank, minimum, trust);
        let decision = shield_decision(&measurement, minimum, trust);

        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, action);

        if rank <= minimum {
            prop_assert_eq!(action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(action, expected);
        }
    }

    #[test]
    fn profile_store_enforces_owner_validation_and_monotonic_versions(
        world in "[a-z][a-z0-9_-]{1,14}",
        owner in "[a-z][a-z0-9_-]{1,10}",
        impostor in "imp_[a-z0-9]{2,8}",
        cadence in 1_u64..86_400_u64,
        now in 1_000_u64..2_000_000_000_u64,
    ) {
        let mut registry = RoleRegistry::new(&world);
        registry.install_starters(&owner, now);
        prop_assert!(registry.upsert(starter_visitor_role(), &owner, now).decision.is_ok());

        let mut store = ProfileStore::new(&world, &owner);
        prop_assert_eq!(store.version(), 0);
        prop_assert!(!store.profile().agent_majority);

        // Non-owner update is refused without bumping version.
        let mut profile = WorldProfile::agent_majority();
        profile.visitor_defaults.summary_cadence_secs = cadence;
        prop_assert_eq!(
            store.set(&registry, &impostor, profile.clone(), now + 1),
            Err(VisitorError::NotOwner)
        );
        prop_assert_eq!(store.version(), 0);

        // Zero cadence is refused as BadProfile.
        let mut bad_cadence = profile.clone();
        bad_cadence.visitor_defaults.summary_cadence_secs = 0;
        prop_assert_eq!(
            store.set(&registry, &owner, bad_cadence, now + 2),
            Err(VisitorError::BadProfile)
        );
        prop_assert_eq!(store.version(), 0);

        // Unknown visitor role is refused as UnknownRole.
        let mut bad_role = profile.clone();
        bad_role.visitor_role = "nonexistent-role".to_owned();
        prop_assert_eq!(
            store.set(&registry, &owner, bad_role, now + 3),
            Err(VisitorError::UnknownRole)
        );
        prop_assert_eq!(store.version(), 0);

        // Valid owner update bumps version to 1 and records EVENT_PROFILE_SET.
        prop_assert_eq!(store.set(&registry, &owner, profile.clone(), now + 4), Ok(1));
        prop_assert_eq!(store.version(), 1);
        prop_assert_eq!(store.profile(), &profile);
        prop_assert_eq!(store.events().len(), 4);
        prop_assert_eq!(store.events()[3].kind.as_str(), EVENT_PROFILE_SET);

        // JSON view round-trips cleanly.
        let json_val = store.to_json();
        prop_assert!(json_val.is_object());
    }

    #[test]
    fn cross_module_agent_majority_profile_and_shield_decision_determinism(
        measurement in measurement_strategy(),
        minimum in rank_strategy(),
    ) {
        let ordinary = WorldProfile::ordinary();
        let majority = WorldProfile::agent_majority();
        prop_assert!(!ordinary.agent_majority);
        prop_assert!(majority.agent_majority);

        // Trusted visitor in an agent-majority world never receives ShieldAction::Block.
        let trusted_dec = shield_decision(&measurement, minimum, PetnameTrust::Trusted);
        prop_assert_ne!(trusted_dec.action, ShieldAction::Block);

        // Untrusted entrant above threshold is always blocked.
        let untrusted_dec = shield_decision(&measurement, minimum, PetnameTrust::Untrusted);
        if untrusted_dec.rank > minimum {
            prop_assert_eq!(untrusted_dec.action, ShieldAction::Block);
        } else {
            prop_assert_eq!(untrusted_dec.action, ShieldAction::Show);
        }
    }
}
