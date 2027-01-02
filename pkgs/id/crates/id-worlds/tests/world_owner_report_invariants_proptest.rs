//! Property-based invariant tests for [`id_worlds::world_owner_report`].
//!
//! Covers [`PreflightShortfallAccumulator`] threshold validation, sample cap
//! fail-closed refusal, deduplication per participant key, and
//! [`aggregate_preflight_shortfalls`] equivalence.

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::world_owner_report::{
    OWNER_REPORT_SCHEMA_VERSION, PreflightShortfallAccumulator, PreflightShortfallError,
    PreflightShortfallKind, PreflightShortfallSample, aggregate_preflight_shortfalls,
};
use proptest::prelude::*;

fn arb_kind() -> impl Strategy<Value = PreflightShortfallKind> {
    prop_oneof![
        Just(PreflightShortfallKind::MissingCapability),
        Just(PreflightShortfallKind::IncompatibleProvider),
        Just(PreflightShortfallKind::InsufficientBudget),
    ]
}

fn arb_sample() -> impl Strategy<Value = PreflightShortfallSample> {
    (0_u8..12, arb_kind()).prop_map(|(id, kind)| {
        let mut participant = [0_u8; 16];
        participant[0] = id;
        PreflightShortfallSample { participant, kind }
    })
}

proptest! {
    #[test]
    fn accumulator_rejects_thresholds_below_two(
        threshold in 0_usize..2,
        budget in 0_usize..128,
    ) {
        prop_assert_eq!(
            PreflightShortfallAccumulator::new(threshold, budget).err(),
            Some(PreflightShortfallError::InvalidThreshold),
        );
    }

    #[test]
    fn schema_version_is_positive(_unit in any::<u8>()) {
        prop_assert_eq!(OWNER_REPORT_SCHEMA_VERSION, 1);
    }

    #[test]
    fn aggregate_matches_distinct_participant_counts_above_threshold(
        samples in prop::collection::vec(arb_sample(), 0..64),
        threshold in 2_usize..=6,
    ) {
        let budget = samples.len().saturating_add(4);
        let result = aggregate_preflight_shortfalls(&samples, threshold, budget);
        let mut expected: BTreeMap<PreflightShortfallKind, BTreeSet<[u8; 16]>> = BTreeMap::new();
        for sample in &samples {
            expected.entry(sample.kind).or_default().insert(sample.participant);
        }
        let expected_cells: Vec<(PreflightShortfallKind, usize)> = expected
            .into_iter()
            .filter_map(|(k, set)| (set.len() >= threshold).then_some((k, set.len())))
            .collect();
        match result {
            Ok(cells) => {
                let actual: Vec<(PreflightShortfallKind, usize)> =
                    cells.into_iter().map(|c| (c.kind, c.participants)).collect();
                prop_assert_eq!(actual, expected_cells);
            }
            Err(err) => {
                prop_assert!(false, "unexpected error within budget: {:?}", err);
            }
        }
    }

    #[test]
    fn repeated_participant_counts_once_per_kind(
        participant_byte in any::<u8>(),
        kind in arb_kind(),
        repeats in 2_usize..=16,
    ) {
        let mut participant = [0_u8; 16];
        participant[0] = participant_byte;
        let samples = vec![PreflightShortfallSample { participant, kind }; repeats];
        let result = aggregate_preflight_shortfalls(&samples, 2, repeats);
        prop_assert_eq!(result, Ok(Vec::new()));
    }

    #[test]
    fn excess_samples_refuse_whole_window_fail_closed(
        samples in prop::collection::vec(arb_sample(), 2..32),
        threshold in 2_usize..=4,
    ) {
        let budget = samples.len().saturating_sub(1);
        let result = aggregate_preflight_shortfalls(&samples, threshold, budget);
        prop_assert_eq!(result, Err(PreflightShortfallError::TooManySamples));
    }

    #[test]
    fn accumulator_stays_refused_after_overflow(
        samples in prop::collection::vec(arb_sample(), 1..16),
    ) {
        let acc_result = PreflightShortfallAccumulator::new(2, 0);
        prop_assert!(acc_result.is_ok());
        if let Ok(mut acc) = acc_result {
            for sample in samples {
                prop_assert_eq!(
                    acc.observe(sample),
                    Err(PreflightShortfallError::TooManySamples),
                );
            }
            prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
        }
    }
}
