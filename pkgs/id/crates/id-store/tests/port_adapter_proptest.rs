//! Property-based tests for `id_store::port_adapter` (Refs #10160, #10174, #22060, #9082, #9110).
//!
//! Validates capability profile invariants for `redb_profile()` and `turso_profile()`:
//! - Write-policy deduplication, order preservation, and local vs. hosted enforcement.
//! - Agreement between `StoreProfile::declares_scope` and `StoreProfile::check_commit`.
//! - Typed `PortError::Conditional` refusal when a conditional scope is requested unmet.
//! - `StoreProfile::resolve_outcome` determinism for definitive vs. readback-ambiguous backends.

use std::collections::HashSet;

use id_core::port::{Port, PortError, PortKind};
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

fn arb_policy_token() -> impl Strategy<Value = String> {
    prop_oneof![Just(String::new()), "[a-z0-9._:/-]{1,48}", "\\PC{1,24}",]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn write_policy_dedup_and_local_vs_hosted_enforcement(
        declared in prop::collection::vec(arb_policy_token(), 0..24),
        probe in arb_policy_token(),
    ) {
        let local = redb_profile().with_enforced_write_policies(declared.iter().cloned());
        let hosted = turso_profile().with_enforced_write_policies(declared.iter().cloned());

        prop_assert!(local.is_local());
        prop_assert!(!hosted.is_local());

        // Deduplication preserves first-seen order and drops repeats.
        let mut expected_unique = Vec::new();
        let mut seen = HashSet::new();
        for token in &declared {
            if seen.insert(token.clone()) {
                expected_unique.push(token.clone());
            }
        }
        prop_assert_eq!(local.enforced_write_policies(), expected_unique.as_slice());
        prop_assert_eq!(hosted.enforced_write_policies(), expected_unique.as_slice());

        // Local profile enforces declared policies and refuses undeclared ones.
        for token in &expected_unique {
            prop_assert!(local.enforces_write_policy(token));
            prop_assert_eq!(local.check_write_policy(token), Ok(()));
        }

        if seen.contains(&probe) {
            prop_assert!(local.enforces_write_policy(&probe));
            prop_assert_eq!(local.check_write_policy(&probe), Ok(()));
        } else {
            prop_assert!(!local.enforces_write_policy(&probe));
            prop_assert_eq!(
                local.check_write_policy(&probe),
                Err(PortError::UnenforceableWritePolicy {
                    policy: probe.clone(),
                    port: PortKind::RecordStore,
                })
            );
        }

        // Hosted profile delegates write-policy enforcement to the service contract.
        prop_assert_eq!(hosted.check_write_policy(&probe), Ok(()));
    }

    #[test]
    fn declares_scope_and_check_commit_always_agree(
        use_turso in any::<bool>(),
        scope in arb_scope(),
        condition_met in any::<bool>(),
    ) {
        let profile = if use_turso { turso_profile() } else { redb_profile() };
        let declared = profile.declares_scope(scope, condition_met);
        let checked = profile.check_commit(scope, condition_met);

        prop_assert_eq!(declared, checked.is_ok());

        if use_turso && scope == AtomicScope::WholeDatabase && !condition_met {
            match checked {
                Err(PortError::Conditional { capability, condition }) => {
                    prop_assert_eq!(capability, TXN_WHOLE_DATABASE);
                    prop_assert!(!condition.is_empty());
                }
                other => prop_assert!(false, "expected Conditional error, got {other:?}"),
            }
        } else {
            prop_assert_eq!(checked, Ok(()));
        }
    }

    #[test]
    fn resolve_outcome_matches_ambiguity_contract(
        reported in arb_outcome(),
        readback in prop::option::of(any::<bool>()),
    ) {
        let redb = redb_profile();
        let turso = turso_profile();

        prop_assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
        prop_assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);
        prop_assert_eq!(turso.commit_ambiguity(), CommitAmbiguity::UnknownUntilReadback);
        prop_assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);

        // Definitive backend always returns the reported outcome unchanged.
        prop_assert_eq!(redb.resolve_outcome(reported, readback), reported);

        // Ambiguous backend resolves only Unknown via stable-ID readback.
        let resolved = turso.resolve_outcome(reported, readback);
        match (reported, readback) {
            (CommitOutcome::Unknown, Some(true)) => prop_assert_eq!(resolved, CommitOutcome::Committed),
            (CommitOutcome::Unknown, Some(false)) => prop_assert_eq!(resolved, CommitOutcome::NotCommitted),
            (CommitOutcome::Unknown, None) => prop_assert_eq!(resolved, CommitOutcome::Unknown),
            (known, _) => prop_assert_eq!(resolved, known),
        }
    }
}

#[test]
fn atomic_scope_order_and_required_capabilities() {
    assert!(AtomicScope::SingleRecord < AtomicScope::SingleNamespace);
    assert!(AtomicScope::SingleNamespace < AtomicScope::WholeDatabase);
    assert_eq!(AtomicScope::SingleRecord.required_capability(), None);
    assert_eq!(
        AtomicScope::SingleNamespace.required_capability(),
        Some(TXN_MULTI_RECORD)
    );
    assert_eq!(
        AtomicScope::WholeDatabase.required_capability(),
        Some(TXN_WHOLE_DATABASE)
    );

    let redb = redb_profile();
    let turso = turso_profile();
    assert_eq!(redb.descriptor().kind, PortKind::RecordStore);
    assert_eq!(turso.descriptor().kind, PortKind::RecordStore);
    assert!(redb.enforced_write_policies().is_empty());
    assert!(turso.enforced_write_policies().is_empty());
}
