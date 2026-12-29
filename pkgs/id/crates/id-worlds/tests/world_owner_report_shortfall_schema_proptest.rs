//! Property-based tests for `world_owner_report` preflight shortfall
//! k-anonymity suppression, sample-budget invalidation, `Debug` redaction,
//! and schema-version gatekeeping.
//!
//! Refs #20785.

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::world_owner_report::{
    OWNER_REPORT_SCHEMA_VERSION, PreflightShortfallAccumulator, PreflightShortfallCell,
    PreflightShortfallError, PreflightShortfallKind, PreflightShortfallSample,
    aggregate_preflight_shortfalls, check_schema_version,
};
use proptest::prelude::*;
use serde_json::json;

fn shortfall_kind_strategy() -> impl Strategy<Value = PreflightShortfallKind> {
    prop::sample::select(vec![
        PreflightShortfallKind::MissingCapability,
        PreflightShortfallKind::IncompatibleProvider,
        PreflightShortfallKind::InsufficientBudget,
    ])
}

fn sample_strategy() -> impl Strategy<Value = PreflightShortfallSample> {
    (0_u8..=12_u8, shortfall_kind_strategy()).prop_map(|(pid, kind)| PreflightShortfallSample {
        participant: [pid; 16],
        kind,
    })
}

proptest! {
    #[test]
    fn threshold_below_two_is_always_refused(
        minimum_participants in 0_usize..=1_usize,
        sample_budget in 0_usize..=128_usize,
        samples in prop::collection::vec(sample_strategy(), 0..8),
    ) {
        prop_assert_eq!(
            PreflightShortfallAccumulator::new(minimum_participants, sample_budget).err(),
            Some(PreflightShortfallError::InvalidThreshold)
        );
        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, minimum_participants, sample_budget),
            Err(PreflightShortfallError::InvalidThreshold)
        );
    }

    #[test]
    fn shortfall_aggregation_suppresses_small_cells_and_is_permutation_invariant(
        minimum_participants in 2_usize..=8_usize,
        samples in prop::collection::vec(sample_strategy(), 0..40),
    ) {
        let budget = samples.len().saturating_add(4);
        let Ok(cells) = aggregate_preflight_shortfalls(&samples, minimum_participants, budget) else {
            prop_assert!(false, "expected aggregation within budget to succeed");
            return Ok(());
        };

        let mut reversed = samples.clone();
        reversed.reverse();
        let Ok(cells_rev) = aggregate_preflight_shortfalls(&reversed, minimum_participants, budget) else {
            prop_assert!(false, "expected reversed aggregation within budget to succeed");
            return Ok(());
        };
        prop_assert_eq!(&cells, &cells_rev);

        // Reference model: distinct participants per kind, keeping only >= minimum_participants.
        let mut expected_map: BTreeMap<PreflightShortfallKind, BTreeSet<[u8; 16]>> = BTreeMap::new();
        for s in &samples {
            expected_map.entry(s.kind).or_default().insert(s.participant);
        }
        let expected: Vec<PreflightShortfallCell> = expected_map
            .into_iter()
            .filter_map(|(kind, set)| {
                let count = set.len();
                (count >= minimum_participants).then_some(PreflightShortfallCell {
                    kind,
                    participants: count,
                })
            })
            .collect();
        prop_assert_eq!(&cells, &expected);

        for cell in &cells {
            prop_assert!(cell.participants >= minimum_participants);
        }
    }

    #[test]
    fn exceeding_sample_budget_invalidates_entire_window(
        minimum_participants in 2_usize..=6_usize,
        budget in 0_usize..=12_usize,
        extra in 1_usize..=8_usize,
        samples in prop::collection::vec(sample_strategy(), 1..30),
    ) {
        let needed = budget.saturating_add(extra);
        let expanded: Vec<PreflightShortfallSample> = samples
            .iter()
            .copied()
            .cycle()
            .take(needed)
            .collect();

        // Batch API fails closed with TooManySamples.
        prop_assert_eq!(
            aggregate_preflight_shortfalls(&expanded, minimum_participants, budget),
            Err(PreflightShortfallError::TooManySamples)
        );

        // Streaming API invalidates the whole window so finish() also returns TooManySamples.
        let Ok(mut acc) = PreflightShortfallAccumulator::new(minimum_participants, budget) else {
            prop_assert!(false, "accumulator construction should succeed for threshold >= 2");
            return Ok(());
        };
        let mut saw_error = false;
        for sample in expanded {
            if acc.observe(sample).is_err() {
                saw_error = true;
            }
        }
        prop_assert!(saw_error);
        prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
    }

    #[test]
    fn sample_debug_never_leaks_raw_participant_bytes(
        participant in prop::array::uniform16(100_u8..=250_u8),
        kind in shortfall_kind_strategy(),
    ) {
        let sample = PreflightShortfallSample { participant, kind };
        let rendered = format!("{sample:?}");
        prop_assert!(rendered.contains("PreflightShortfallSample"));
        prop_assert!(!rendered.contains("participant"));
    }

    #[test]
    fn check_schema_version_accepts_only_current_major_version(
        version in any::<u64>(),
        extra_field in "[a-z_]{1,12}",
    ) {
        let doc = json!({
            "schema_version": version,
            extra_field: "allowed-extension"
        });
        let expected_v = u64::from(OWNER_REPORT_SCHEMA_VERSION);
        if version == expected_v {
            prop_assert_eq!(check_schema_version(&doc), Ok(OWNER_REPORT_SCHEMA_VERSION));
        } else {
            prop_assert_eq!(check_schema_version(&doc), Err(Some(version)));
        }

        let missing = json!({ "other": 1 });
        prop_assert_eq!(check_schema_version(&missing), Err(None));

        let non_numeric = json!({ "schema_version": "1" });
        prop_assert_eq!(check_schema_version(&non_numeric), Err(None));
    }
}
