//! Additive property-based audit tests for `id_store::port_adapter`.
//!
//! Covers `AtomicScope` total ordering and required capability mapping,
//! `redb_profile()` vs. `turso_profile()` descriptor/scope/ambiguity/retry
//! invariants, conditional commit checks, write-policy deduplication and
//! local-vs-hosted enforcement gates, and `resolve_outcome` semantics.

use std::collections::BTreeSet;

use id_core::port::{PORT_CONTRACT_VERSION, Port, PortError, PortKind};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};
use proptest::prelude::*;

fn atomic_scope_strategy() -> impl Strategy<Value = AtomicScope> {
    prop_oneof![
        Just(AtomicScope::SingleRecord),
        Just(AtomicScope::SingleNamespace),
        Just(AtomicScope::WholeDatabase),
    ]
}

fn commit_outcome_strategy() -> impl Strategy<Value = CommitOutcome> {
    prop_oneof![
        Just(CommitOutcome::Committed),
        Just(CommitOutcome::NotCommitted),
        Just(CommitOutcome::Unknown),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn atomic_scope_order_and_required_capabilities_are_consistent(
        scope in atomic_scope_strategy(),
    ) {
        prop_assert!(AtomicScope::SingleRecord < AtomicScope::SingleNamespace);
        prop_assert!(AtomicScope::SingleNamespace < AtomicScope::WholeDatabase);

        match scope {
            AtomicScope::SingleRecord => {
                prop_assert_eq!(scope.required_capability(), None);
            }
            AtomicScope::SingleNamespace => {
                prop_assert_eq!(scope.required_capability(), Some(TXN_MULTI_RECORD));
            }
            AtomicScope::WholeDatabase => {
                prop_assert_eq!(scope.required_capability(), Some(TXN_WHOLE_DATABASE));
            }
        }
    }

    #[test]
    fn redb_profile_commit_checks_and_descriptor_invariants(
        scope in atomic_scope_strategy(),
        condition_met in any::<bool>(),
    ) {
        let profile = redb_profile();

        prop_assert!(profile.is_local());
        prop_assert_eq!(profile.descriptor().kind, PortKind::RecordStore);
        prop_assert_eq!(profile.descriptor().contract_version, PORT_CONTRACT_VERSION);
        prop_assert_eq!(profile.atomic_scope(), AtomicScope::WholeDatabase);
        prop_assert_eq!(profile.conditional_atomic_scope(), None);
        prop_assert_eq!(profile.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(profile.retry_rule(), RetryRule::RetryAsNewOperation);
        prop_assert!(profile.enforced_write_policies().is_empty());

        prop_assert!(profile.declares_scope(scope, condition_met));
        prop_assert_eq!(profile.check_commit(scope, condition_met), Ok(()));
    }

    #[test]
    fn turso_profile_conditional_whole_database_scope_enforced(
        scope in atomic_scope_strategy(),
        condition_met in any::<bool>(),
    ) {
        let profile = turso_profile();

        prop_assert!(!profile.is_local());
        prop_assert_eq!(profile.descriptor().kind, PortKind::RecordStore);
        prop_assert_eq!(profile.descriptor().contract_version, PORT_CONTRACT_VERSION);
        prop_assert_eq!(profile.atomic_scope(), AtomicScope::SingleNamespace);
        prop_assert!(profile.conditional_atomic_scope().is_some());
        prop_assert_eq!(
            profile.commit_ambiguity(),
            CommitAmbiguity::UnknownUntilReadback
        );
        prop_assert_eq!(profile.retry_rule(), RetryRule::ReadbackBeforeRetry);

        let expected_ok = scope <= AtomicScope::SingleNamespace || condition_met;
        prop_assert_eq!(profile.declares_scope(scope, condition_met), expected_ok);

        match (scope, condition_met) {
            (AtomicScope::WholeDatabase, false) => {
                let res = profile.check_commit(scope, false);
                prop_assert!(matches!(
                    res,
                    Err(PortError::Conditional {
                        capability,
                        ..
                    }) if capability == TXN_WHOLE_DATABASE
                ), "expected Err");
            }
            _ => {
                prop_assert_eq!(profile.check_commit(scope, condition_met), Ok(()));
            }
        }
    }

    #[test]
    fn local_adapter_deduplicates_and_enforces_declared_write_policies(
        declared in prop::collection::vec("[a-z0-9._-]{1,24}", 0..=12),
        probe in "[a-z0-9._-]{1,24}",
    ) {
        let mut with_dups = declared.clone();
        with_dups.extend(declared.iter().cloned());

        let profile = redb_profile().with_enforced_write_policies(with_dups);
        let unique_expected: BTreeSet<&String> = declared.iter().collect();
        let unique_actual: BTreeSet<&String> = profile.enforced_write_policies().iter().collect();

        prop_assert_eq!(profile.enforced_write_policies().len(), unique_expected.len());
        prop_assert_eq!(unique_actual, unique_expected);

        let is_declared = declared.iter().any(|item| item == &probe);
        prop_assert_eq!(profile.enforces_write_policy(&probe), is_declared);

        if is_declared {
            prop_assert_eq!(profile.check_write_policy(&probe), Ok(()));
        } else {
            prop_assert_eq!(
                profile.check_write_policy(&probe),
                Err(PortError::UnenforceableWritePolicy {
                    policy: probe,
                    port: PortKind::RecordStore,
                })
            );
        }
    }

    #[test]
    fn hosted_adapter_allows_write_policy_regardless_of_local_declarations(
        declared in prop::collection::vec("[a-z0-9._-]{1,20}", 0..=6),
        probe in "[a-z0-9._-]{1,20}",
    ) {
        let profile = turso_profile().with_enforced_write_policies(declared.clone());
        let is_declared = declared.iter().any(|item| item == &probe);

        prop_assert_eq!(profile.enforces_write_policy(&probe), is_declared);
        prop_assert_eq!(profile.check_write_policy(&probe), Ok(()));
    }

    #[test]
    fn resolve_outcome_matches_definitive_and_readback_rules(
        reported in commit_outcome_strategy(),
        readback in proptest::option::of(any::<bool>()),
    ) {
        let redb = redb_profile();
        let turso = turso_profile();

        prop_assert_eq!(redb.resolve_outcome(reported, readback), reported);

        let expected_turso = match (reported, readback) {
            (CommitOutcome::Unknown, Some(true)) => CommitOutcome::Committed,
            (CommitOutcome::Unknown, Some(false)) => CommitOutcome::NotCommitted,
            (CommitOutcome::Unknown, None) => CommitOutcome::Unknown,
            (other, _) => other,
        };
        prop_assert_eq!(turso.resolve_outcome(reported, readback), expected_turso);
    }
}
