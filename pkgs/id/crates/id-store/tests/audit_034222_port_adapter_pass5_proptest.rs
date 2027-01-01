//! Pass-5 property-based audit tests for `id_store::port_adapter` (Refs #10174).
//!
//! Validates:
//! - `redb_profile()` vs. `turso_profile()` commit scope declarations and `check_commit`
//!   refusals across all `(AtomicScope, condition_met)` combinations.
//! - `resolve_outcome` semantics for `Definitive` (redb) vs. `UnknownUntilReadback` (turso)
//!   across all `(CommitOutcome, Option<bool>)` pairs.
//! - `with_enforced_write_policies` deduplication and `check_write_policy` local refusal
//!   vs. hosted delegation.

use id_core::port::PortError;
use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};
use proptest::prelude::*;

fn arb_scope() -> impl Strategy<Value = AtomicScope> {
    prop_oneof![
        Just(AtomicScope::SingleRecord),
        Just(AtomicScope::SingleNamespace),
        Just(AtomicScope::WholeDatabase),
    ]
}

fn arb_outcome() -> impl Strategy<Value = CommitOutcome> {
    prop_oneof![
        Just(CommitOutcome::Committed),
        Just(CommitOutcome::NotCommitted),
        Just(CommitOutcome::Unknown),
    ]
}

fn arb_policy_name() -> impl Strategy<Value = String> {
    "[a-z0-9._/-]{1,24}"
}

proptest! {
    #[test]
    fn commit_scope_and_check_commit_match_backend_profiles(
        scope in arb_scope(),
        condition_met in any::<bool>(),
    ) {
        let redb = redb_profile();
        prop_assert!(redb.is_local());
        prop_assert_eq!(redb.atomic_scope(), AtomicScope::WholeDatabase);
        prop_assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);
        prop_assert!(redb.declares_scope(scope, condition_met));
        prop_assert!(redb.check_commit(scope, condition_met).is_ok());

        let turso = turso_profile();
        prop_assert!(!turso.is_local());
        prop_assert_eq!(turso.atomic_scope(), AtomicScope::SingleNamespace);
        prop_assert_eq!(turso.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
        prop_assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);

        match scope {
            AtomicScope::SingleRecord => {
                prop_assert_eq!(scope.required_capability(), None);
                prop_assert!(turso.declares_scope(scope, condition_met));
                prop_assert!(turso.check_commit(scope, condition_met).is_ok());
            }
            AtomicScope::SingleNamespace => {
                prop_assert_eq!(scope.required_capability(), Some(TXN_MULTI_RECORD));
                prop_assert!(turso.declares_scope(scope, condition_met));
                prop_assert!(turso.check_commit(scope, condition_met).is_ok());
            }
            AtomicScope::WholeDatabase => {
                prop_assert_eq!(scope.required_capability(), Some(TXN_WHOLE_DATABASE));
                prop_assert_eq!(turso.declares_scope(scope, condition_met), condition_met);
                if condition_met {
                    prop_assert!(turso.check_commit(scope, true).is_ok());
                } else {
                    let conditional = matches!(
                        turso.check_commit(scope, false),
                        Err(PortError::Conditional { capability, .. })
                            if capability == TXN_WHOLE_DATABASE
                    );
                    prop_assert!(conditional);
                }
            }
        }
    }

    #[test]
    fn resolve_outcome_honors_definitive_vs_readback_semantics(
        reported in arb_outcome(),
        readback in prop::option::of(any::<bool>()),
    ) {
        let redb = redb_profile();
        prop_assert_eq!(redb.resolve_outcome(reported, readback), reported);

        let turso = turso_profile();
        let expected = match (reported, readback) {
            (CommitOutcome::Unknown, Some(true)) => CommitOutcome::Committed,
            (CommitOutcome::Unknown, Some(false)) => CommitOutcome::NotCommitted,
            (CommitOutcome::Unknown, None) => CommitOutcome::Unknown,
            (known, _) => known,
        };
        prop_assert_eq!(turso.resolve_outcome(reported, readback), expected);
    }

    #[test]
    fn write_policy_enforcement_deduplicates_and_gates_local_writes(
        declared in prop::collection::vec(arb_policy_name(), 0..8),
        probe in arb_policy_name(),
    ) {
        // Duplicate entries in declared list must not produce duplicate stored entries.
        let mut doubled = declared.clone();
        doubled.extend(declared.iter().cloned());

        let redb = redb_profile().with_enforced_write_policies(doubled);
        let stored = redb.enforced_write_policies();
        for (idx, item) in stored.iter().enumerate() {
            prop_assert!(!stored[idx + 1..].contains(item));
        }

        let is_declared = declared.contains(&probe);
        prop_assert_eq!(redb.enforces_write_policy(&probe), is_declared);
        if is_declared {
            prop_assert!(redb.check_write_policy(&probe).is_ok());
        } else {
            let unenforceable = matches!(
                redb.check_write_policy(&probe),
                Err(PortError::UnenforceableWritePolicy { policy, .. }) if policy == probe
            );
            prop_assert!(unenforceable);
        }

        // Hosted profile delegates write policy enforcement and never refuses locally.
        let turso = turso_profile();
        prop_assert!(turso.check_write_policy(&probe).is_ok());
    }
}
