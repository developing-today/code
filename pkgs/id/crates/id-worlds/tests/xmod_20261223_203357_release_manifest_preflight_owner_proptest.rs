//! Cross-module property-based tests for `release_manifest`,
//! `release_preflight`, and `world_owner_report`
//! (`id-worlds` audit batch `20261223-203357`).

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::release_manifest::{
    JournalFormatWindow, check_journal_version, current_release_manifest,
};
use id_worlds::release_preflight::verify_active_release;
use id_worlds::world_owner_report::{
    OWNER_REPORT_SCHEMA_VERSION, PreflightShortfallAccumulator, PreflightShortfallError,
    PreflightShortfallKind, PreflightShortfallSample, aggregate_preflight_shortfalls,
};
use proptest::prelude::*;

fn shortfall_kind_strategy() -> impl Strategy<Value = PreflightShortfallKind> {
    prop::sample::select(vec![
        PreflightShortfallKind::MissingCapability,
        PreflightShortfallKind::IncompatibleProvider,
        PreflightShortfallKind::InsufficientBudget,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `JournalFormatWindow::contains` and `check` agree across all versions,
    /// the current window satisfies `min_read <= new_journal_version <= max_write <= max_read`,
    /// and `current_release_manifest().to_json()` produces valid JSON.
    #[test]
    fn journal_format_window_bounds_and_current_consistency(
        min_read in 1_u32..=10,
        span in 0_u32..=10,
        probe in 0_u32..=25,
    ) {
        let max_read = min_read.saturating_add(span);
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: min_read,
            max_write: max_read,
        };
        let inside = probe >= min_read && probe <= max_read;
        prop_assert_eq!(window.contains(probe), inside);
        prop_assert_eq!(window.check(probe).is_ok(), inside);
        if let Err(err) = window.check(probe) {
            prop_assert_eq!(err.version, probe);
            prop_assert_eq!(err.window, window);
            prop_assert!(!format!("{err}").is_empty(), "expected match");
        }

        let current = JournalFormatWindow::current();
        prop_assert!(current.min_read <= current.new_journal_version);
        prop_assert!(current.new_journal_version <= current.max_write);
        prop_assert!(current.max_write <= current.max_read);
        prop_assert_eq!(check_journal_version(probe).is_ok(), current.contains(probe));

        let manifest = current_release_manifest();
        prop_assert_eq!(manifest.journal_format, current);
        let Ok(json) = manifest.to_json() else {
            return Err(TestCaseError::fail("ReleaseManifest::to_json failed"));
        };
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&json) else {
            return Err(TestCaseError::fail("ReleaseManifest JSON did not parse"));
        };
        prop_assert!(parsed.get("journal_format").is_some());
    }

    /// `verify_active_release` always refuses missing provenance with a
    /// descriptive `UnverifiedRelease` display message.
    #[test]
    fn release_preflight_rejects_missing_provenance(
        module_hash in "[a-f0-9]{8,64}",
    ) {
        let Err(err) = verify_active_release(&module_hash, None) else {
            return Err(TestCaseError::fail("expected None provenance to be refused"));
        };
        let rendered = format!("{err}");
        prop_assert!(rendered.starts_with("release unavailable: "));
    }

    /// `aggregate_preflight_shortfalls` enforces `minimum_participants >= 2`,
    /// enforces `sample_budget`, and suppresses every category with fewer than
    /// `minimum_participants` distinct participants.
    #[test]
    fn owner_report_threshold_and_suppression_invariants(
        minimum_participants in 0_usize..=5,
        sample_budget in 0_usize..=24,
        raw_samples in prop::collection::vec((0_u8..=8, shortfall_kind_strategy()), 0..=20),
    ) {
        prop_assert_eq!(OWNER_REPORT_SCHEMA_VERSION, 1);

        let samples: Vec<PreflightShortfallSample> = raw_samples
            .iter()
            .map(|&(p, kind)| PreflightShortfallSample {
                participant: [p; 16],
                kind,
            })
            .collect();

        let res = aggregate_preflight_shortfalls(&samples, minimum_participants, sample_budget);
        if minimum_participants < 2 {
            prop_assert_eq!(res, Err(PreflightShortfallError::InvalidThreshold));
            return Ok(());
        }
        if samples.len() > sample_budget {
            prop_assert_eq!(res, Err(PreflightShortfallError::TooManySamples));
            return Ok(());
        }

        let Ok(cells) = res else {
            return Err(TestCaseError::fail("expected Ok cells within budget"));
        };

        let mut expected: BTreeMap<PreflightShortfallKind, BTreeSet<[u8; 16]>> = BTreeMap::new();
        for s in &samples {
            expected.entry(s.kind).or_default().insert(s.participant);
        }
        for cell in &cells {
            prop_assert!(cell.participants >= minimum_participants);
            let distinct = expected.get(&cell.kind).map_or(0, BTreeSet::len);
            prop_assert_eq!(cell.participants, distinct);
        }
        let expected_released = expected
            .values()
            .filter(|set| set.len() >= minimum_participants)
            .count();
        prop_assert_eq!(cells.len(), expected_released);
    }

    /// `aggregate_preflight_shortfalls` is invariant to sample ordering and
    /// deduplicates repeated `(participant, kind)` observations.
    #[test]
    fn owner_report_accumulator_deduplication_and_permutation_invariance(
        minimum_participants in 2_usize..=4,
        raw_samples in prop::collection::vec((0_u8..=6, shortfall_kind_strategy()), 0..=20),
    ) {
        let samples: Vec<PreflightShortfallSample> = raw_samples
            .into_iter()
            .map(|(p, kind)| PreflightShortfallSample {
                participant: [p; 16],
                kind,
            })
            .collect();
        let mut reversed = samples.clone();
        reversed.reverse();

        let budget = samples.len();
        let a = aggregate_preflight_shortfalls(&samples, minimum_participants, budget);
        let b = aggregate_preflight_shortfalls(&reversed, minimum_participants, budget);
        prop_assert_eq!(a, b);
    }

    /// Exceeding `sample_budget` in `PreflightShortfallAccumulator::observe`
    /// invalidates the entire window so `finish()` also fails with
    /// `TooManySamples` rather than releasing a partial prefix.
    #[test]
    fn owner_report_overflow_poisons_whole_window(
        minimum_participants in 2_usize..=4,
        budget in 1_usize..=8,
        kind in shortfall_kind_strategy(),
    ) {
        let Ok(mut acc) = PreflightShortfallAccumulator::new(minimum_participants, budget) else {
            return Err(TestCaseError::fail("new failed for valid threshold"));
        };
        for i in 0..budget {
            let p = u8::try_from(i & 0xff).unwrap_or(0);
            prop_assert_eq!(
                acc.observe(PreflightShortfallSample {
                    participant: [p; 16],
                    kind,
                }),
                Ok(())
            );
        }
        prop_assert_eq!(
            acc.observe(PreflightShortfallSample {
                participant: [0xff; 16],
                kind,
            }),
            Err(PreflightShortfallError::TooManySamples)
        );
        prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
    }
}
