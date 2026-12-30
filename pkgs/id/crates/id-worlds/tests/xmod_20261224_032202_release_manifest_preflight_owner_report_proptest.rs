//! Cross-module property-based tests for `release_manifest`,
//! `release_preflight`, and `world_owner_report` (`Refs #20785`).
//!
//! Covers `JournalFormatWindow` boundary and JSON contracts,
//! `verify_active_release` trust/provenance/tamper invariants, and
//! `PreflightShortfallAccumulator` / `aggregate_preflight_shortfalls`
//! k-anonymity suppression, permutation invariance, fail-closed budget
//! enforcement, and redacting `Debug` formatting.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    CapabilityReleaseInputs, ProgramSpec, export_with_capability_release, release_manifest_identity,
};
use id_worlds::release_manifest::{
    JournalFormatWindow, JournalOutsideWindow, ReleaseManifest, check_journal_version,
    current_release_manifest,
};
use id_worlds::release_preflight::{UnverifiedRelease, verify_active_release};
use id_worlds::world::{
    JOURNAL_VERSION, MAX_JOURNAL_VERSION, ModuleProvenance, TrustBasis, TrustDecision,
};
use id_worlds::world_owner_report::{
    OWNER_REPORT_SCHEMA_VERSION, PreflightShortfallAccumulator, PreflightShortfallCell,
    PreflightShortfallError, PreflightShortfallKind, PreflightShortfallSample,
    aggregate_preflight_shortfalls,
};
use proptest::prelude::*;

fn shortfall_kind_strategy() -> impl Strategy<Value = PreflightShortfallKind> {
    prop_oneof![
        Just(PreflightShortfallKind::MissingCapability),
        Just(PreflightShortfallKind::IncompatibleProvider),
        Just(PreflightShortfallKind::InsufficientBudget),
    ]
}

fn sample_strategy() -> impl Strategy<Value = PreflightShortfallSample> {
    (any::<[u8; 16]>(), shortfall_kind_strategy())
        .prop_map(|(participant, kind)| PreflightShortfallSample { participant, kind })
}

proptest! {
    #[test]
    fn release_manifest_window_invariants_and_json_contract(
        min_read in 1_u32..500_u32,
        span in 0_u32..500_u32,
        probe in 0_u32..1200_u32,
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
        match window.check(probe) {
            Ok(()) => prop_assert!(inside),
            Err(err) => {
                prop_assert!(!inside);
                prop_assert_eq!(err, JournalOutsideWindow { version: probe, window });
                let rendered = err.to_string();
                prop_assert!(rendered.contains(&probe.to_string()));
            }
        }

        let current = current_release_manifest();
        prop_assert_eq!(current, ReleaseManifest::current());
        prop_assert_eq!(current.journal_format.min_read, JOURNAL_VERSION);
        prop_assert_eq!(current.journal_format.max_read, MAX_JOURNAL_VERSION);
        prop_assert_eq!(
            check_journal_version(probe),
            current.journal_format.check(probe)
        );
        let json = current
            .to_json()
            .map_err(|e| TestCaseError::fail(format!("to_json failed: {e}")))?;
        let parsed: serde_json::Value = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("parse json failed: {e}")))?;
        prop_assert_eq!(
            parsed["journal_format"]["min_read"].as_u64(),
            Some(u64::from(JOURNAL_VERSION))
        );
        prop_assert_eq!(
            parsed["journal_format"]["max_read"].as_u64(),
            Some(u64::from(MAX_JOURNAL_VERSION))
        );
    }

    #[test]
    fn verify_active_release_roundtrips_trusted_bundle_and_rejects_mismatch(
        author_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{0,14}",
        version in 1_u64..10_000_u64,
        payload in prop::collection::vec(any::<u8>(), 1..96),
    ) {
        prop_assume!(author_seed != other_seed);

        let author = SigningKey::from_bytes(&author_seed);
        let spec = ProgramSpec {
            name: &name,
            version,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let bundle = export_with_capability_release(
            payload,
            spec,
            CapabilityReleaseInputs {
                requested: BTreeSet::from(["chat.say".to_owned()]),
                optional: BTreeSet::new(),
            },
            &author,
        )
        .map_err(|e| TestCaseError::fail(format!("export failed: {e}")))?;

        let mut provenance = bundle.provenance();
        let hash = provenance.program.content_hash.clone();
        let author_hex = provenance.program.author.clone();
        provenance.publisher_trust = Some(TrustDecision {
            basis: TrustBasis::SignatureVerified,
            publisher: Some(author_hex.clone()),
        });

        let Some(manifest_str) = provenance.release_manifest.as_deref() else {
            return Err(TestCaseError::fail("expected release_manifest"));
        };
        let expected_identity = release_manifest_identity(manifest_str);

        let verified = verify_active_release(&hash, Some(&ModuleProvenance::Bundle(provenance.clone())))
            .map_err(|e| TestCaseError::fail(format!("verify_active_release failed: {e}")))?;
        prop_assert_eq!(&verified.module_hash, &hash);
        prop_assert_eq!(&verified.release_identity, &expected_identity);
        prop_assert_eq!(&verified.publisher, &author_hex);

        // Missing provenance and tampered hash must both fail closed.
        prop_assert!(matches!(verify_active_release(&hash, None), Err(UnverifiedRelease(_))));
        let wrong_hash = format!("{hash}0");
        prop_assert!(matches!(
            verify_active_release(&wrong_hash, Some(&ModuleProvenance::Bundle(provenance.clone()))),
            Err(UnverifiedRelease(_))
        ));

        // Missing publisher trust decision must fail closed.
        let mut untrusted = provenance;
        untrusted.publisher_trust = None;
        prop_assert!(matches!(
            verify_active_release(&hash, Some(&ModuleProvenance::Bundle(untrusted))),
            Err(UnverifiedRelease(_))
        ));
    }

    #[test]
    fn preflight_shortfall_suppression_dedups_and_is_permutation_invariant(
        samples in prop::collection::vec(sample_strategy(), 0..48),
        threshold in 2_usize..8_usize,
    ) {
        let budget = samples.len().max(1);
        let forward = aggregate_preflight_shortfalls(&samples, threshold, budget)
            .map_err(|e| TestCaseError::fail(format!("forward aggregate failed: {e:?}")))?;

        let mut reversed = samples.clone();
        reversed.reverse();
        let backward = aggregate_preflight_shortfalls(&reversed, threshold, budget)
            .map_err(|e| TestCaseError::fail(format!("reverse aggregate failed: {e:?}")))?;
        prop_assert_eq!(&forward, &backward);

        // Oracle: exact distinct participant count per category >= threshold.
        let mut expected_sets: BTreeMap<PreflightShortfallKind, BTreeSet<[u8; 16]>> = BTreeMap::new();
        for s in &samples {
            expected_sets.entry(s.kind).or_default().insert(s.participant);
        }
        let expected: Vec<PreflightShortfallCell> = expected_sets
            .into_iter()
            .filter_map(|(kind, set)| {
                (set.len() >= threshold).then_some(PreflightShortfallCell {
                    kind,
                    participants: set.len(),
                })
            })
            .collect();
        prop_assert_eq!(&forward, &expected);
        for cell in &forward {
            prop_assert!(cell.participants >= threshold);
        }
    }

    #[test]
    fn preflight_shortfall_invalid_threshold_and_budget_overflow_fail_closed(
        samples in prop::collection::vec(sample_strategy(), 1..32),
        bad_threshold in 0_usize..=1_usize,
        budget_offset in 0_usize..32_usize,
    ) {
        prop_assert_eq!(
            PreflightShortfallAccumulator::new(bad_threshold, 16).err(),
            Some(PreflightShortfallError::InvalidThreshold)
        );
        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, bad_threshold, samples.len()),
            Err(PreflightShortfallError::InvalidThreshold)
        );

        let tight_budget = budget_offset % samples.len();
        prop_assert_eq!(
            aggregate_preflight_shortfalls(&samples, 2, tight_budget),
            Err(PreflightShortfallError::TooManySamples)
        );

        let mut acc = PreflightShortfallAccumulator::new(2, tight_budget)
            .map_err(|e| TestCaseError::fail(format!("new failed: {e:?}")))?;
        let mut hit_overflow = false;
        for &s in &samples {
            if let Err(err) = acc.observe(s) {
                prop_assert_eq!(err, PreflightShortfallError::TooManySamples);
                hit_overflow = true;
            }
        }
        prop_assert!(hit_overflow);
        prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
    }

    #[test]
    fn owner_report_sample_debug_redacts_participant_and_cells_serialize(
        participant in any::<[u8; 16]>(),
        kind in shortfall_kind_strategy(),
        count in 2_usize..1000_usize,
    ) {
        prop_assert_eq!(OWNER_REPORT_SCHEMA_VERSION, 1);
        let sample = PreflightShortfallSample { participant, kind };
        let dbg = format!("{sample:?}");
        prop_assert!(dbg.contains("PreflightShortfallSample"));
        prop_assert!(!dbg.contains("participant"));

        let cell = PreflightShortfallCell {
            kind,
            participants: count,
        };
        let json = serde_json::to_string(&cell)
            .map_err(|e| TestCaseError::fail(format!("cell json failed: {e}")))?;
        let parsed: serde_json::Value = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("cell parse failed: {e}")))?;
        prop_assert_eq!(parsed["participants"].as_u64(), Some(count as u64));
        prop_assert!(parsed["kind"].as_str().is_some());
    }
}
