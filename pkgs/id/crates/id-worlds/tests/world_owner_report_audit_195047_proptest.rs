//! Property-based audit tests for `id_worlds::world_owner_report`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world_owner_report.rs`.
//! Run: `gemini-id-worlds-audit-20261227-195047` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::world_owner_report::{
    OWNER_REPORT_SCHEMA_VERSION, PreflightShortfallAccumulator, PreflightShortfallCell,
    PreflightShortfallError, PreflightShortfallKind, PreflightShortfallSample,
    aggregate_preflight_shortfalls,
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
    (0u8..8u8, kind_strategy()).prop_map(|(id, kind)| {
        let mut participant = [0u8; 16];
        participant[0] = id;
        participant[15] = id.wrapping_mul(17);
        PreflightShortfallSample { participant, kind }
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_invalid_threshold_below_two_is_always_refused(
        threshold in 0usize..2usize,
        budget in 0usize..128usize,
        samples in prop::collection::vec(sample_strategy(), 0..8),
    ) {
        prop_assert_eq!(OWNER_REPORT_SCHEMA_VERSION, 1);
        prop_assert!(matches!(
            PreflightShortfallAccumulator::new(threshold, budget),
            Err(PreflightShortfallError::InvalidThreshold)
        ));
        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, threshold, budget),
            Err(PreflightShortfallError::InvalidThreshold)
        );
    }

    #[test]
    fn prop_dedup_suppression_and_streaming_match_reference_oracle(
        samples in prop::collection::vec(sample_strategy(), 0..40),
        threshold in 2usize..6usize,
        extra_budget in 0usize..16usize,
    ) {
        let budget = samples.len().saturating_add(extra_budget);

        // Reference oracle: deduplicate participants per kind, drop below threshold.
        let mut ref_map: BTreeMap<PreflightShortfallKind, BTreeSet<[u8; 16]>> = BTreeMap::new();
        for sample in &samples {
            ref_map.entry(sample.kind).or_default().insert(sample.participant);
        }
        let expected: Vec<PreflightShortfallCell> = ref_map
            .into_iter()
            .filter_map(|(kind, set)| {
                let count = set.len();
                (count >= threshold).then_some(PreflightShortfallCell {
                    kind,
                    participants: count,
                })
            })
            .collect();

        // Batch API matches oracle.
        let batch = match aggregate_preflight_shortfalls(&samples, threshold, budget) {
            Ok(cells) => cells,
            Err(err) => return Err(TestCaseError::fail(format!("batch aggregate failed: {err:?}"))),
        };
        prop_assert_eq!(&batch, &expected);

        // Streaming accumulator matches batch API identically.
        let mut acc = match PreflightShortfallAccumulator::new(threshold, budget) {
            Ok(acc) => acc,
            Err(err) => return Err(TestCaseError::fail(format!("accumulator new failed: {err:?}"))),
        };
        for &sample in &samples {
            if let Err(err) = acc.observe(sample) {
                return Err(TestCaseError::fail(format!("observe failed: {err:?}")));
            }
        }
        let streamed = match acc.finish() {
            Ok(cells) => cells,
            Err(err) => return Err(TestCaseError::fail(format!("finish failed: {err:?}"))),
        };
        prop_assert_eq!(streamed, expected);

        // Every released cell strictly obeys the threshold floor.
        for cell in &batch {
            prop_assert!(cell.participants >= threshold);
        }
    }

    #[test]
    fn prop_exceeding_sample_budget_invalidates_entire_window(
        samples in prop::collection::vec(sample_strategy(), 2..24),
        threshold in 2usize..5usize,
    ) {
        let tight_budget = samples.len().saturating_sub(1);
        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, threshold, tight_budget),
            Err(PreflightShortfallError::TooManySamples)
        );

        let mut acc = match PreflightShortfallAccumulator::new(threshold, tight_budget) {
            Ok(acc) => acc,
            Err(err) => return Err(TestCaseError::fail(format!("new failed: {err:?}"))),
        };
        let mut saw_err = false;
        for &sample in &samples {
            if let Err(err) = acc.observe(sample) {
                prop_assert_eq!(err, PreflightShortfallError::TooManySamples);
                saw_err = true;
            }
        }
        prop_assert!(saw_err);
        prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
    }

    #[test]
    fn prop_sample_debug_omits_participant_identifier(
        secret_byte in 1u8..255u8,
        kind in kind_strategy(),
    ) {
        let sample = PreflightShortfallSample {
            participant: [secret_byte; 16],
            kind,
        };
        let rendered = format!("{sample:?}");
        prop_assert!(rendered.contains("PreflightShortfallSample"));
        prop_assert!(!rendered.contains("participant"));
    }
}
