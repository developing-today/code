//! Property-based audit tests for `id_store::port_adapter`.
//!
//! Run tag: `034202` (model: `Gemini`, generic runtime name).
//! Validates `AtomicScope` ordering and capability mapping, `redb_profile()`
//! and `turso_profile()` scope/condition/check_commit parity, local vs. hosted
//! write-policy enforcement deduplication, and `resolve_outcome` readback
//! semantics.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::port::{Port as _, PortError};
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

fn arb_policy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,23}"
}

proptest! {
    #[test]
    fn prop_atomic_scope_order_and_capability_mapping(scope in arb_scope()) {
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
    }

    #[test]
    fn prop_redb_and_turso_declares_scope_matches_check_commit(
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

        let declared = turso.declares_scope(scope, condition_met);
        let checked = turso.check_commit(scope, condition_met);
        prop_assert_eq!(declared, checked.is_ok());

        if scope == AtomicScope::WholeDatabase && !condition_met {
            let matched = matches!(
                checked,
                Err(PortError::Conditional { capability, .. }) if capability == TXN_WHOLE_DATABASE
            );
            prop_assert!(matched);
        }
    }

    #[test]
    fn prop_write_policy_enforcement_and_deduplication(
        policies in prop::collection::vec(arb_policy(), 0..12),
        query in arb_policy(),
    ) {
        let redb = redb_profile().with_enforced_write_policies(policies.clone());
        let turso = turso_profile().with_enforced_write_policies(policies.clone());

        // Deduplication preserves unique policies only
        let mut unique = Vec::new();
        for p in &policies {
            if !unique.contains(p) {
                unique.push(p.clone());
            }
        }
        prop_assert_eq!(redb.enforced_write_policies(), unique.as_slice());
        prop_assert_eq!(turso.enforced_write_policies(), unique.as_slice());

        // Local adapter enforces declared policies strictly; hosted always allows
        let is_declared = unique.contains(&query);
        prop_assert_eq!(redb.enforces_write_policy(&query), is_declared);
        if is_declared {
            prop_assert!(redb.check_write_policy(&query).is_ok());
        } else {
            let matched = matches!(
                redb.check_write_policy(&query),
                Err(PortError::UnenforceableWritePolicy { policy, port })
                    if policy == query && port == redb.descriptor().kind
            );
            prop_assert!(matched);
        }
        prop_assert!(turso.check_write_policy(&query).is_ok());
    }

    #[test]
    fn prop_resolve_outcome_definitive_vs_readback(
        reported in arb_outcome(),
        readback in prop::option::of(any::<bool>()),
    ) {
        let redb = redb_profile();
        prop_assert_eq!(redb.resolve_outcome(reported, readback), reported);

        let turso = turso_profile();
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
