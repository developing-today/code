//! Cross-module property-based tests for `world_profile`, `world_owner_report`,
//! and `world_caller_context` (`id-worlds` audit batch `20261224-113749`).

use id_sync::rich_profile::InterpolationCadence;
use id_worlds::world_caller_context::{
    InvalidWorldCallerContext, WORLD_CALLER_CONTEXT_LIFETIME_SECONDS, WORLD_CALLER_CONTEXT_TYPE,
    WorldCallerContextVerifier, WorldCallerJurisdiction, WorldCallerVerifierConfigError,
};
use id_worlds::world_owner_report::{
    OWNER_REPORT_SCHEMA_VERSION, PreflightShortfallAccumulator, PreflightShortfallError,
    PreflightShortfallKind, PreflightShortfallSample, aggregate_preflight_shortfalls,
};
use id_worlds::world_profile::{MAX_CACHED_ASSETS, MAX_RETAINED_DELTAS, RichReplicaTracker};
use proptest::prelude::*;

fn arb_shortfall_kind() -> impl Strategy<Value = PreflightShortfallKind> {
    prop_oneof![
        Just(PreflightShortfallKind::MissingCapability),
        Just(PreflightShortfallKind::IncompatibleProvider),
        Just(PreflightShortfallKind::InsufficientBudget),
    ]
}

fn arb_jurisdiction() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
        Just(WorldCallerJurisdiction::Fedramp),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RichReplicaTracker::new` validates room IDs, starts with zeroed snapshot/epoch
    /// state, and evaluates interpolation steps monotonically.
    #[test]
    fn prop_world_profile_tracker_init_and_cadence(
        room_id in "[a-z][a-z0-9_-]{2,20}",
        elapsed_ms in 0.0f64..=200.0f64,
    ) {
        prop_assert!(MAX_CACHED_ASSETS >= 1);
        prop_assert!(MAX_RETAINED_DELTAS >= 1);

        let cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 60,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };
        prop_assert!(RichReplicaTracker::new(String::new(), cadence).is_err());

        let tracker = RichReplicaTracker::new(room_id.clone(), cadence)
            .map_err(|err| TestCaseError::fail(format!("tracker new failed: {err}")))?;
        prop_assert_eq!(tracker.room_id(), room_id.as_str());
        prop_assert!(!tracker.has_snapshot());
        prop_assert_eq!(tracker.epoch(), 0);
        prop_assert_eq!(tracker.head_seq(), 0);
        prop_assert_eq!(tracker.entity_count(), 0);
        prop_assert!(tracker.asset_cache().is_empty());

        let step_now = tracker.should_interpolate_step(elapsed_ms);
        let step_later = tracker.should_interpolate_step(elapsed_ms + 1_000.0);
        if step_now {
            prop_assert!(step_later);
        }
    }

    /// `PreflightShortfallAccumulator` rejects thresholds below 2, enforces sample
    /// budgets, deduplicates repeat participant keys, and suppresses sub-threshold cells.
    #[test]
    fn prop_owner_report_shortfall_k_anonymity_and_budget(
        min_participants in 2usize..=5usize,
        kind in arb_shortfall_kind(),
        distinct_count in 1usize..=8usize,
        repeat_count in 1usize..=3usize,
    ) {
        prop_assert_eq!(OWNER_REPORT_SCHEMA_VERSION, 1);
        prop_assert_eq!(
            PreflightShortfallAccumulator::new(0, 10).err(),
            Some(PreflightShortfallError::InvalidThreshold)
        );
        prop_assert_eq!(
            PreflightShortfallAccumulator::new(1, 10).err(),
            Some(PreflightShortfallError::InvalidThreshold)
        );

        let mut samples = Vec::new();
        for p in 0..distinct_count {
            let mut key = [0u8; 16];
            key[0] = u8::try_from(p).unwrap_or(0);
            for _ in 0..repeat_count {
                samples.push(PreflightShortfallSample {
                    participant: key,
                    kind,
                });
            }
        }

        let cells = aggregate_preflight_shortfalls(&samples, min_participants, samples.len())
            .map_err(|err| TestCaseError::fail(format!("aggregation failed: {err:?}")))?;
        if distinct_count >= min_participants {
            prop_assert_eq!(cells.len(), 1);
            prop_assert_eq!(cells[0].kind, kind);
            prop_assert_eq!(cells[0].participants, distinct_count);
        } else {
            prop_assert!(cells.is_empty());
        }

        // Tighter sample budget must refuse with TooManySamples.
        if !samples.is_empty() {
            let tight = aggregate_preflight_shortfalls(
                &samples,
                min_participants,
                samples.len().saturating_sub(1),
            );
            prop_assert_eq!(tight, Err(PreflightShortfallError::TooManySamples));
        }
    }

    /// `WorldCallerContextVerifier` enforces minimum 32-byte secrets and non-empty
    /// issuer/audience, and fails closed with opaque `InvalidWorldCallerContext` on
    /// arbitrary untrusted tokens.
    #[test]
    fn prop_world_caller_context_config_and_fail_closed_verify(
        short_secret in prop::collection::vec(any::<u8>(), 0..=31),
        good_secret in prop::collection::vec(any::<u8>(), 32..=64),
        issuer in "[a-z0-9.-]{2,16}",
        audience in "[a-z0-9.-]{2,16}",
        junk_token in "[a-zA-Z0-9._-]{0,80}",
        now_secs in 1_000u64..=2_000_000_000u64,
        jurisdiction in arb_jurisdiction(),
    ) {
        prop_assert_eq!(WORLD_CALLER_CONTEXT_TYPE, "id-world-caller+jwt");
        prop_assert_eq!(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS, 30);
        prop_assert!(!jurisdiction.as_str().is_empty());

        prop_assert_eq!(
            WorldCallerContextVerifier::new(&short_secret, &issuer, &audience).err(),
            Some(WorldCallerVerifierConfigError::SecretTooShort)
        );
        prop_assert_eq!(
            WorldCallerContextVerifier::new(&good_secret, "  ", &audience).err(),
            Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        );
        prop_assert_eq!(
            WorldCallerContextVerifier::new(&good_secret, &issuer, "").err(),
            Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        );

        let verifier = WorldCallerContextVerifier::new(&good_secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier new failed: {err}")))?;
        prop_assert_eq!(
            verifier.verify(&junk_token, now_secs),
            Err(InvalidWorldCallerContext)
        );
    }
}
