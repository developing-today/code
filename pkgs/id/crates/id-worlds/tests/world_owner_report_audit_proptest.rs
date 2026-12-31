//! Property-based tests for `id_worlds::world_owner_report` preflight shortfall aggregation.

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::world_owner_report::{
    PreflightShortfallAccumulator, PreflightShortfallCell, PreflightShortfallError,
    PreflightShortfallKind, PreflightShortfallSample, aggregate_preflight_shortfalls,
};
use proptest::prelude::*;

fn kind_strategy() -> impl Strategy<Value = PreflightShortfallKind> {
    prop_oneof![
        Just(PreflightShortfallKind::MissingCapability),
        Just(PreflightShortfallKind::IncompatibleProvider),
        Just(PreflightShortfallKind::InsufficientBudget),
    ]
}

fn sample_strategy() -> impl Strategy<Value = PreflightShortfallSample> {
    // Small participant pool (0..8) ensures frequent duplicates and threshold crossings.
    (0_u8..8, kind_strategy()).prop_map(|(id, kind)| PreflightShortfallSample {
        participant: [id; 16],
        kind,
    })
}

proptest! {
    #[test]
    fn threshold_below_two_is_always_refused(
        minimum in 0_usize..2,
        budget in 0_usize..1024,
        samples in prop::collection::vec(sample_strategy(), 0..16),
    ) {
        prop_assert_eq!(
            PreflightShortfallAccumulator::new(minimum, budget).err(),
            Some(PreflightShortfallError::InvalidThreshold)
        );
        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, minimum, budget),
            Err(PreflightShortfallError::InvalidThreshold)
        );
    }

    #[test]
    fn aggregation_matches_distinct_participant_counts_and_streaming_accumulator(
        samples in prop::collection::vec(sample_strategy(), 0..48),
        minimum in 2_usize..8,
        extra_budget in 0_usize..16,
    ) {
        let budget = samples.len().saturating_add(extra_budget);

        // Reference model: exact distinct participants per kind, suppressed below minimum.
        let mut expected_sets: BTreeMap<PreflightShortfallKind, BTreeSet<[u8; 16]>> = BTreeMap::new();
        for sample in &samples {
            expected_sets
                .entry(sample.kind)
                .or_default()
                .insert(sample.participant);
        }
        let expected: Vec<PreflightShortfallCell> = expected_sets
            .into_iter()
            .filter_map(|(kind, set)| {
                let participants = set.len();
                (participants >= minimum).then_some(PreflightShortfallCell { kind, participants })
            })
            .collect();

        let batch = aggregate_preflight_shortfalls(&samples, minimum, budget);
        prop_assert_eq!(batch.clone(), Ok(expected.clone()));

        // Streaming accumulator produces identical output.
        let Ok(mut acc) = PreflightShortfallAccumulator::new(minimum, budget) else {
            return Err(TestCaseError::fail("valid minimum >= 2 must construct accumulator"));
        };
        for sample in &samples {
            prop_assert_eq!(acc.observe(*sample), Ok(()));
        }
        prop_assert_eq!(acc.finish(), Ok(expected));
    }

    #[test]
    fn exceeding_sample_budget_poisons_window_with_no_prefix_release(
        samples in prop::collection::vec(sample_strategy(), 1..40),
        minimum in 2_usize..6,
        shortfall in 1_usize..10,
    ) {
        let budget = samples.len().saturating_sub(shortfall);
        prop_assume!(samples.len() > budget);

        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, minimum, budget),
            Err(PreflightShortfallError::TooManySamples)
        );

        let Ok(mut acc) = PreflightShortfallAccumulator::new(minimum, budget) else {
            return Err(TestCaseError::fail("valid minimum >= 2 must construct accumulator"));
        };
        let mut saw_err = false;
        for (idx, sample) in samples.iter().enumerate() {
            let res = acc.observe(*sample);
            if idx < budget {
                prop_assert_eq!(res, Ok(()));
            } else {
                prop_assert_eq!(res, Err(PreflightShortfallError::TooManySamples));
                saw_err = true;
            }
        }
        prop_assert!(saw_err);
        // Once poisoned, finish() must refuse rather than releasing a partial prefix.
        prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
    }

    #[test]
    fn sample_debug_redacts_participant_identifier(
        participant in any::<[u8; 16]>(),
        kind in kind_strategy(),
    ) {
        let sample = PreflightShortfallSample { participant, kind };
        let debug_str = format!("{sample:?}");
        prop_assert!(debug_str.contains("PreflightShortfallSample"));
        prop_assert!(!debug_str.contains("participant"));
    }
}
