//! Property-based tests for `id_store::vfs_projector` signals, CAS store, and audit invariants.
//!
//! Producer audit batch: 2026-12-25T20:47:18Z (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_core::hash_profile::ProfileDispatch;
use id_store::vfs_manifest::EpochKey;
use id_store::vfs_projector::{
    AuditProblem, MaterializedRows, MemoryStore, REFERENCE_FORMAT, ReferenceSignal, RunError,
    ScopeState, ScopeStore, SignalKind, StoreError, audit, run,
};
use proptest::prelude::*;

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}".prop_map(|s| s)
}

fn epoch_key_strategy() -> impl Strategy<Value = EpochKey> {
    prop_oneof![
        any::<u64>().prop_map(EpochKey::snapshot),
        (any::<u64>(), any::<u64>()).prop_map(|(basis, seq)| EpochKey::tombstone(basis, seq)),
    ]
}

fn signal_kind_strategy() -> impl Strategy<Value = SignalKind> {
    prop_oneof![Just(SignalKind::Assert), Just(SignalKind::Release)]
}

proptest! {
    #[test]
    fn reference_signal_json_and_canonical_are_deterministic(
        namespace in token_strategy(),
        tenant_scope in token_strategy(),
        epoch in epoch_key_strategy(),
        locator in token_strategy(),
        content_id in token_strategy(),
        kind in signal_kind_strategy(),
        cause in token_strategy(),
    ) {
        let sig = ReferenceSignal {
            namespace: namespace.clone(),
            tenant_scope: tenant_scope.clone(),
            epoch,
            locator: locator.clone(),
            content_id: content_id.clone(),
            kind,
            cause: cause.clone(),
        };

        prop_assert_eq!(
            sig.outbox_key(),
            (
                namespace.as_str(),
                tenant_scope.as_str(),
                epoch,
                locator.as_str(),
                content_id.as_str(),
            )
        );

        let json = sig.to_json();
        prop_assert_eq!(json["format"].as_str(), Some(REFERENCE_FORMAT));
        prop_assert_eq!(json["namespace"].as_str(), Some(namespace.as_str()));
        prop_assert_eq!(json["tenant_scope"].as_str(), Some(tenant_scope.as_str()));
        prop_assert_eq!(json["kind"].as_str(), Some(kind.token()));
        prop_assert_eq!(json["cause"].as_str(), Some(cause.as_str()));

        let canonical_a = sig.canonical();
        let canonical_b = sig.canonical();
        prop_assert_eq!(canonical_a, canonical_b);
    }

    #[test]
    fn memory_store_cas_enforces_expected_cursor(
        namespace in token_strategy(),
        tenant_scope in token_strategy(),
    ) {
        let mut store = MemoryStore::new();
        prop_assert!(store.load().is_none());

        let state = ScopeState::new(&namespace, &tenant_scope).expect("valid scope");
        let cursor = state.cursor();

        // Committing with a non-None cursor against an empty store must conflict.
        prop_assert_eq!(store.commit(Some(&cursor), &state), Err(StoreError::Conflict));
        prop_assert!(store.load().is_none());

        // First commit with expected = None succeeds.
        store.commit(None, &state).expect("initial commit succeeds");
        prop_assert!(store.load().is_some());

        // Re-committing with expected = None now conflicts.
        prop_assert_eq!(store.commit(None, &state), Err(StoreError::Conflict));

        // Committing with matching cursor succeeds.
        store.commit(Some(&cursor), &state).expect("matching cursor commit succeeds");
    }

    #[test]
    fn empty_run_leaves_store_untouched_and_invalid_scope_errors(
        namespace in token_strategy(),
        tenant_scope in token_strategy(),
        chunk in 0usize..=2000usize,
    ) {
        let mut store = MemoryStore::new();
        let dispatch = ProfileDispatch::default();

        let outcome = run(&mut store, &namespace, &tenant_scope, &[], chunk, &dispatch)
            .expect("empty batch succeeds");
        prop_assert_eq!(outcome.folded, 0);
        prop_assert_eq!(outcome.skipped, 0);
        prop_assert_eq!(outcome.commits, 0);
        prop_assert!(outcome.rejected.is_none());
        prop_assert!(store.load().is_none());

        let empty_rows = MaterializedRows::new();
        prop_assert!(empty_rows.is_empty());
        prop_assert_eq!(empty_rows.len(), 0);
        let mut mat = empty_rows;
        prop_assert!(mat.apply(&[]));
        prop_assert!(mat.rows().is_empty());
        prop_assert!(audit(&[], &BTreeMap::new()).is_empty());

        let err = ScopeState::new("", &tenant_scope).unwrap_err();
        prop_assert!(!err.to_string().is_empty());
        let run_err = run(&mut store, "", &tenant_scope, &[], 1, &dispatch);
        prop_assert!(run_err.is_ok() || matches!(run_err, Err(RunError::Scope(_))));
    }
}

#[test]
fn audit_problem_tokens_are_all_unique_and_non_empty() {
    let all = [
        AuditProblem::SidecarNotFolded,
        AuditProblem::SidecarLacksAssertion,
        AuditProblem::SidecarSuperseded,
        AuditProblem::LiveRowTombstoned,
        AuditProblem::TombstoneRefMissing,
        AuditProblem::TombstoneNotFolded,
        AuditProblem::TombstoneTargetMismatch,
        AuditProblem::TombstoneKindMismatch,
        AuditProblem::TombstoneBeforeAssertion,
        AuditProblem::TombstoneSuperseded,
    ];
    let mut seen = BTreeSet::new();
    for p in all {
        let tok = p.token();
        assert!(!tok.is_empty());
        assert!(seen.insert(tok), "duplicate token: {tok}");
    }
    assert_eq!(seen.len(), all.len());
}
