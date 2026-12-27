#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for [`id_store::port_adapter`] (audit run `003704`, Refs #4405, #20785).

use std::collections::BTreeSet;

use id_core::port::{CapabilityId, PORT_CONTRACT_VERSION, Port, PortError, PortKind};
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};
use proptest::prelude::*;

fn policy_token() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,20}"
}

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
    fn prop_write_policy_dedup_idempotence_and_local_vs_hosted(
        declared in prop::collection::vec(policy_token(), 0..10),
        probe in policy_token(),
    ) {
        // Compute expected deduplicated order.
        let mut seen = BTreeSet::new();
        let expected_dedup: Vec<String> = declared
            .iter()
            .filter(|p| seen.insert((*p).clone()))
            .cloned()
            .collect();

        let redb = redb_profile().with_enforced_write_policies(declared.clone());
        let redb_twice = redb.clone().with_enforced_write_policies(declared.clone());
        prop_assert!(redb.is_local());
        prop_assert_eq!(redb.enforced_write_policies(), expected_dedup.as_slice());
        prop_assert_eq!(redb_twice.enforced_write_policies(), expected_dedup.as_slice());

        let is_declared = seen.contains(&probe);
        prop_assert_eq!(redb.enforces_write_policy(&probe), is_declared);
        if is_declared {
            prop_assert_eq!(redb.check_write_policy(&probe), Ok(()));
        } else {
            prop_assert_eq!(
                redb.check_write_policy(&probe),
                Err(PortError::UnenforceableWritePolicy {
                    policy: probe.clone(),
                    port: PortKind::RecordStore,
                })
            );
        }

        // Hosted adapter tracks declared policies but never refuses under the local rule.
        let turso = turso_profile().with_enforced_write_policies(declared);
        prop_assert!(!turso.is_local());
        prop_assert_eq!(turso.enforced_write_policies(), expected_dedup.as_slice());
        prop_assert_eq!(turso.enforces_write_policy(&probe), is_declared);
        prop_assert_eq!(turso.check_write_policy(&probe), Ok(()));
    }

    #[test]
    fn prop_scope_declaration_and_check_commit_agree(
        use_redb in any::<bool>(),
        scope in atomic_scope_strategy(),
        condition_met in any::<bool>(),
    ) {
        let profile = if use_redb {
            redb_profile()
        } else {
            turso_profile()
        };

        let desc = profile.descriptor();
        prop_assert_eq!(desc.kind, PortKind::RecordStore);
        prop_assert_eq!(desc.contract_version, PORT_CONTRACT_VERSION);
        prop_assert!(desc.advertises(CapabilityId::SCAN));
        prop_assert!(desc.advertises(TXN_MULTI_RECORD));
        prop_assert!(desc.advertises(TXN_WHOLE_DATABASE));
        prop_assert!(!desc.guarantees.exactly_once);

        // declares_scope and check_commit must agree on admission.
        let declared = profile.declares_scope(scope, condition_met);
        let check = profile.check_commit(scope, condition_met);
        prop_assert_eq!(declared, check.is_ok());

        // Ordering & required capability invariants.
        prop_assert!(AtomicScope::SingleRecord < AtomicScope::SingleNamespace);
        prop_assert!(AtomicScope::SingleNamespace < AtomicScope::WholeDatabase);
        match scope {
            AtomicScope::SingleRecord => prop_assert_eq!(scope.required_capability(), None),
            AtomicScope::SingleNamespace => {
                prop_assert_eq!(scope.required_capability(), Some(TXN_MULTI_RECORD));
            }
            AtomicScope::WholeDatabase => {
                prop_assert_eq!(scope.required_capability(), Some(TXN_WHOLE_DATABASE));
            }
        }

        // Turso whole-database without condition yields typed Conditional refusal.
        if !use_redb && scope == AtomicScope::WholeDatabase && !condition_met {
            match check {
                Err(PortError::Conditional { capability, condition }) => {
                    prop_assert_eq!(capability, TXN_WHOLE_DATABASE);
                    prop_assert!(!condition.is_empty());
                }
                other => prop_assert!(false, "expected Conditional refusal, got {other:?}"),
            }
        }
    }

    #[test]
    fn prop_resolve_outcome_definitive_vs_ambiguous(
        reported in commit_outcome_strategy(),
        readback in prop::option::of(any::<bool>()),
    ) {
        let redb = redb_profile();
        prop_assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);
        prop_assert_eq!(redb.resolve_outcome(reported, readback), reported);

        let turso = turso_profile();
        prop_assert_eq!(turso.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
        prop_assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);
        let resolved = turso.resolve_outcome(reported, readback);
        match (reported, readback) {
            (CommitOutcome::Unknown, Some(true)) => {
                prop_assert_eq!(resolved, CommitOutcome::Committed);
            }
            (CommitOutcome::Unknown, Some(false)) => {
                prop_assert_eq!(resolved, CommitOutcome::NotCommitted);
            }
            (CommitOutcome::Unknown, None) => {
                prop_assert_eq!(resolved, CommitOutcome::Unknown);
            }
            (other, _) => prop_assert_eq!(resolved, other),
        }
    }
}
