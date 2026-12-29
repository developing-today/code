//! Cross-module property-based tests for `conformance_kit`, `lock_diff`, and `world_facts`.
//!
//! Covers:
//! - `lock_diff` `diff_locks` reflexivity, change detection, and `lock_or_pass` defaults.
//! - `world_facts` `PersistencePolicy` name round-trips, `WorldFacts::canonical_bytes` /
//!   `from_canonical_bytes` round-trips, and malformed-byte rejection.
//! - `conformance_kit` `ConformanceReport::all_passed()` and `by_suite()` consistency.

use std::collections::BTreeMap;

use id_caps::admission_lock::{DomainLocks, LockExpr, Verb};
use id_caps::conformance_kit::{ConformanceCaseResult, ConformanceReport, ConformanceSuite};
use id_caps::declaration::ProviderIdentity;
use id_caps::lock_diff::{diff_locks, lock_or_pass};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, WORLD_FACTS_FORMAT_VERSION, WorldFacts,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn lock_diff_reflexivity_change_detection_and_default_pass(
        verb_idx in 0_usize..5,
        before_val in any::<bool>(),
        after_val in any::<bool>(),
    ) {
        let verb = Verb::ALL[verb_idx];
        let mut before: DomainLocks = BTreeMap::new();
        let mut after: DomainLocks = BTreeMap::new();
        before.insert(verb, LockExpr::Const(before_val));
        after.insert(verb, LockExpr::Const(after_val));

        prop_assert!(diff_locks(&before, &before).is_empty());
        let changes = diff_locks(&before, &after);
        if before_val == after_val {
            prop_assert!(changes.is_empty());
        } else {
            prop_assert_eq!(changes.len(), 1);
            prop_assert_eq!(changes[0].verb(), verb);
        }

        let empty: DomainLocks = BTreeMap::new();
        prop_assert_eq!(lock_or_pass(&empty, verb), LockExpr::Const(true));
        prop_assert_eq!(lock_or_pass(&before, verb), LockExpr::Const(before_val));
    }

    #[test]
    fn world_facts_canonical_bytes_roundtrip_and_malformed_rejection(
        world in "[a-z][a-z0-9-]{1,16}",
        ruleset in "[a-z][a-z0-9_-]{1,12}",
        epoch in 1_u64..100_000,
        issued_at in 1_u64..1_000_000,
        ttl in prop::option::of(1_u64..100_000),
        key in prop::array::uniform32(any::<u8>()),
        policy_idx in 0_usize..3,
        garbage in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let persistence_policy = match policy_idx {
            0 => PersistencePolicy::ReplicatedDurable,
            1 => PersistencePolicy::Ephemeral,
            _ => PersistencePolicy::LocalDurable,
        };
        prop_assert_eq!(
            PersistencePolicy::from_name(persistence_policy.name()),
            Some(persistence_policy.clone())
        );

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity(key),
            epoch,
            ruleset,
            exercised_capabilities: vec!["Ui".to_owned()],
            persistence_policy,
            platform_digest: "0".repeat(64),
            issued_at,
            expires_at: ttl.map(|d| issued_at.saturating_add(d)),
        };

        let encoded = facts.canonical_bytes();
        let decoded = WorldFacts::from_canonical_bytes(&encoded)
            .map_err(|err| TestCaseError::fail(format!("canonical roundtrip failed: {err:?}")))?;
        prop_assert_eq!(decoded, facts.clone());
        prop_assert_eq!(facts.digest().len(), 64);

        // Short random garbage must fail closed with MalformedEncoding.
        prop_assert!(WorldFacts::from_canonical_bytes(&garbage).is_err());
    }

    #[test]
    fn conformance_report_all_passed_matches_case_conjunction(
        passes in prop::collection::vec(any::<bool>(), 1..12),
    ) {
        let expected_all = passes.iter().all(|&p| p);
        let cases: Vec<ConformanceCaseResult> = passes
            .into_iter()
            .enumerate()
            .map(|(idx, passed)| ConformanceCaseResult {
                suite: ConformanceSuite::C1CapabilityHonesty,
                id: format!("case-{idx}"),
                passed,
                detail: String::new(),
            })
            .collect();
        let total = cases.len();
        let passed = cases.iter().filter(|c| c.passed).count();
        let report = ConformanceReport {
            platform: "test".to_owned(),
            total,
            passed,
            failed: total - passed,
            results: cases,
        };
        prop_assert_eq!(report.all_passed(), expected_all);
        prop_assert_eq!(report.by_suite(ConformanceSuite::C1CapabilityHonesty).len(), report.results.len());
    }
}
