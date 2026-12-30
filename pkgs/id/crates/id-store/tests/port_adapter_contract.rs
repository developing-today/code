#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::port_adapter::{
    AtomicScope, CommitAmbiguity, CommitOutcome, RetryRule, TXN_MULTI_RECORD, TXN_WHOLE_DATABASE,
    redb_profile, turso_profile,
};

#[test]
fn atomic_scope_capability_mapping() {
    assert_eq!(AtomicScope::SingleRecord.required_capability(), None);
    assert_eq!(
        AtomicScope::SingleNamespace.required_capability(),
        Some(TXN_MULTI_RECORD)
    );
    assert_eq!(
        AtomicScope::WholeDatabase.required_capability(),
        Some(TXN_WHOLE_DATABASE)
    );
}

#[test]
fn redb_and_turso_profiles_declare_expected_ambiguity_and_retry_contracts() {
    let redb = redb_profile();
    assert_eq!(redb.atomic_scope(), AtomicScope::WholeDatabase);
    assert_eq!(redb.commit_ambiguity(), CommitAmbiguity::Definitive);
    assert_eq!(redb.retry_rule(), RetryRule::RetryAsNewOperation);
    assert!(redb.declares_scope(AtomicScope::WholeDatabase, false));
    assert!(redb.check_commit(AtomicScope::WholeDatabase, false).is_ok());
    assert_eq!(
        redb.resolve_outcome(CommitOutcome::Committed, None),
        CommitOutcome::Committed
    );

    let turso = turso_profile();
    assert_eq!(
        turso.commit_ambiguity(),
        CommitAmbiguity::UnknownUntilReadback
    );
    assert_eq!(turso.retry_rule(), RetryRule::ReadbackBeforeRetry);
    assert_eq!(
        turso.resolve_outcome(CommitOutcome::Unknown, None),
        CommitOutcome::Unknown
    );
    assert_eq!(
        turso.resolve_outcome(CommitOutcome::Unknown, Some(true)),
        CommitOutcome::Committed
    );
    assert_eq!(
        turso.resolve_outcome(CommitOutcome::Unknown, Some(false)),
        CommitOutcome::NotCommitted
    );
}
