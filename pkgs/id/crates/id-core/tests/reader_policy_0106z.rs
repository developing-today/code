//! Integration tests for `id_core::reader_policy` (#22254).

use std::error::Error;

use id_core::reader_policy::{
    CollectionId, Decision, GrantChange, Operation, Projection, ReaderId, ReaderPolicy,
    ReaderPolicyError,
};

const COL_A: CollectionId = [0x11; 32];
const COL_B: CollectionId = [0x22; 32];
const COL_UNREG: CollectionId = [0x33; 32];
const ALICE: ReaderId = [0xA1; 32];
const BOB: ReaderId = [0xB2; 32];

fn grant(reader: ReaderId, collection: CollectionId, operation: Operation) -> GrantChange {
    GrantChange::Grant {
        reader,
        collection,
        operation,
    }
}

fn revoke(reader: ReaderId, collection: CollectionId, operation: Operation) -> GrantChange {
    GrantChange::Revoke {
        reader,
        collection,
        operation,
    }
}

#[test]
fn empty_policy_and_revision_monotonicity() {
    let mut policy = ReaderPolicy::new();
    assert_eq!(policy.revision(), 0);
    assert_eq!(
        policy.decide(&ALICE, &COL_A, Operation::ReadIndex),
        Decision::Unavailable
    );
    assert_eq!(
        policy
            .decide(&ALICE, &COL_A, Operation::ReadIndex)
            .authorization(),
        None
    );

    // Granting before registering still leaves authority unknown until Register is applied.
    policy.apply(&grant(ALICE, COL_A, Operation::ReadIndex));
    assert_eq!(policy.revision(), 1);
    assert_eq!(
        policy.decide(&ALICE, &COL_A, Operation::ReadIndex),
        Decision::Unavailable
    );

    policy.apply(&GrantChange::Register(COL_A));
    assert_eq!(policy.revision(), 2);
    let decision = policy.decide(&ALICE, &COL_A, Operation::ReadIndex);
    let Some(auth) = decision.authorization() else {
        assert!(decision.authorization().is_some());
        return;
    };
    assert_eq!(auth.reader(), &ALICE);
    assert_eq!(auth.collection(), &COL_A);
    assert_eq!(auth.operation(), Operation::ReadIndex);
    assert_eq!(auth.revision(), 2);
    assert!(auth.may_deliver());
}

#[test]
fn resume_error_precedence_checks_scope_before_offline_before_stale() {
    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COL_A),
        GrantChange::Register(COL_B),
        grant(ALICE, COL_A, Operation::ReadIndex),
    ]);

    let decision = policy.decide(&ALICE, &COL_A, Operation::ReadIndex);
    let Some(auth) = decision.authorization().cloned() else {
        assert!(decision.authorization().is_some());
        return;
    };

    // Revoke the grant AND take the host offline.
    policy.apply(&revoke(ALICE, COL_A, Operation::ReadIndex));
    policy.set_offline(true);

    // Wrong reader, wrong collection, or wrong operation must return WrongScope first.
    assert_eq!(
        policy.resume(&auth, &BOB, &COL_A, Operation::ReadIndex),
        Err(ReaderPolicyError::WrongScope)
    );
    assert_eq!(
        policy.resume(&auth, &ALICE, &COL_B, Operation::ReadIndex),
        Err(ReaderPolicyError::WrongScope)
    );
    assert_eq!(
        policy.resume(&auth, &ALICE, &COL_A, Operation::FetchContent),
        Err(ReaderPolicyError::WrongScope)
    );

    // Matching scope while offline returns Offline even though the grant was revoked.
    assert_eq!(
        policy.resume(&auth, &ALICE, &COL_A, Operation::ReadIndex),
        Err(ReaderPolicyError::Offline)
    );

    // Coming back online exposes Stale for the revoked grant.
    policy.set_offline(false);
    assert_eq!(
        policy.resume(&auth, &ALICE, &COL_A, Operation::ReadIndex),
        Err(ReaderPolicyError::Stale)
    );
}

#[test]
fn install_rejects_rollback_and_preserves_host_offline_flag() {
    let base_log = vec![
        GrantChange::Register(COL_A),
        grant(ALICE, COL_A, Operation::ReadEvents),
    ];
    let older = ReaderPolicy::from_log(&base_log);

    let mut current = older.clone();
    current.apply(&grant(ALICE, COL_A, Operation::FetchContent));
    current.set_offline(true);
    assert_eq!(current.revision(), 3);

    // Older revision is refused as Rollback without mutating state.
    assert_eq!(current.install(older), Err(ReaderPolicyError::Rollback));
    assert_eq!(current.revision(), 3);

    // Newer online snapshot installs cleanly while preserving this host's offline flag.
    let mut newer = ReaderPolicy::from_log(&base_log);
    newer.apply(&grant(ALICE, COL_A, Operation::FetchContent));
    newer.apply(&grant(BOB, COL_A, Operation::ReadIndex));
    assert_eq!(newer.revision(), 4);

    assert_eq!(current.install(newer), Ok(()));
    assert_eq!(current.revision(), 4);

    let bob_decision = current.decide(&BOB, &COL_A, Operation::ReadIndex);
    let Some(bob_auth) = bob_decision.authorization() else {
        assert!(bob_decision.authorization().is_some());
        return;
    };
    assert!(!bob_auth.may_deliver());
    assert_eq!(
        current.resume(bob_auth, &BOB, &COL_A, Operation::ReadIndex),
        Err(ReaderPolicyError::Offline)
    );
}

#[test]
fn project_filters_registered_collections_in_order_and_fails_closed_on_unknown() {
    let policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COL_A),
        GrantChange::Register(COL_B),
        grant(ALICE, COL_A, Operation::ReadIndex),
        grant(ALICE, COL_B, Operation::ReadEvents), // ReadEvents does not grant ReadIndex
    ]);

    let rows = [(COL_A, "row-1"), (COL_B, "row-2"), (COL_A, "row-3")];
    assert_eq!(
        policy.project(&ALICE, &rows),
        Projection::Rows(vec!["row-1", "row-3"])
    );
    assert_eq!(policy.project(&BOB, &rows), Projection::Rows(Vec::new()));

    // Even a single unregistered collection in the batch fails closed to Unavailable.
    let mixed = [(COL_A, "row-1"), (COL_UNREG, "unknown")];
    assert_eq!(policy.project(&ALICE, &mixed), Projection::Unavailable);
}

#[test]
fn error_display_and_std_error_impl_are_non_empty() {
    let variants = [
        ReaderPolicyError::WrongScope,
        ReaderPolicyError::Stale,
        ReaderPolicyError::Offline,
        ReaderPolicyError::Rollback,
    ];
    for err in variants {
        assert!(!err.to_string().is_empty());
        assert!(err.source().is_none());
    }
}
