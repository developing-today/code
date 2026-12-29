#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::reader_policy`.
//!
//! Covers separate operation scoping (`ReadEvents`, `ReadIndex`,
//! `FetchContent`), monotonic revision/rollback protection (`install`),
//! `resume` recheck errors (`WrongScope`, `Stale`, `Offline`), and fail-closed
//! `project` behavior when any collection is unregistered.

use id_core::reader_policy::{
    CollectionId, Decision, GrantChange, Operation, Projection, ReaderId, ReaderPolicy,
    ReaderPolicyError,
};

const COL_NOTES: CollectionId = [1; 32];
const COL_DOCS: CollectionId = [2; 32];
const COL_UNREG: CollectionId = [3; 32];
const ALICE: ReaderId = [10; 32];
const BOB: ReaderId = [11; 32];

#[test]
fn decide_isolates_operations_and_requires_registration() {
    let mut policy = ReaderPolicy::new();
    assert_eq!(policy.revision(), 0);
    assert_eq!(
        policy.decide(&ALICE, &COL_NOTES, Operation::ReadEvents),
        Decision::Unavailable
    );

    // Granting before registration still yields Unavailable.
    policy.apply(&GrantChange::Grant {
        reader: ALICE,
        collection: COL_NOTES,
        operation: Operation::ReadIndex,
    });
    assert_eq!(policy.revision(), 1);
    assert_eq!(
        policy.decide(&ALICE, &COL_NOTES, Operation::ReadIndex),
        Decision::Unavailable
    );

    // Registering activates only the granted operation.
    policy.apply(&GrantChange::Register(COL_NOTES));
    assert_eq!(policy.revision(), 2);

    let index_auth = policy
        .decide(&ALICE, &COL_NOTES, Operation::ReadIndex)
        .authorization()
        .unwrap()
        .clone();
    assert_eq!(index_auth.reader(), &ALICE);
    assert_eq!(index_auth.collection(), &COL_NOTES);
    assert_eq!(index_auth.operation(), Operation::ReadIndex);
    assert_eq!(index_auth.revision(), 2);
    assert!(index_auth.may_deliver());

    assert_eq!(
        policy.decide(&ALICE, &COL_NOTES, Operation::ReadEvents),
        Decision::Unavailable
    );
    assert_eq!(
        policy.decide(&ALICE, &COL_NOTES, Operation::FetchContent),
        Decision::Unavailable
    );
    assert_eq!(
        policy.decide(&BOB, &COL_NOTES, Operation::ReadIndex),
        Decision::Unavailable
    );
}

#[test]
fn resume_install_and_offline_boundary_table() {
    let base_log = vec![
        GrantChange::Register(COL_NOTES),
        GrantChange::Grant {
            reader: ALICE,
            collection: COL_NOTES,
            operation: Operation::FetchContent,
        },
    ];
    let mut policy = ReaderPolicy::from_log(&base_log);
    let auth = policy
        .decide(&ALICE, &COL_NOTES, Operation::FetchContent)
        .authorization()
        .unwrap()
        .clone();

    // Wrong reader, collection, or operation -> WrongScope.
    assert_eq!(
        policy.resume(&auth, &BOB, &COL_NOTES, Operation::FetchContent),
        Err(ReaderPolicyError::WrongScope)
    );
    assert_eq!(
        policy.resume(&auth, &ALICE, &COL_DOCS, Operation::FetchContent),
        Err(ReaderPolicyError::WrongScope)
    );
    assert_eq!(
        policy.resume(&auth, &ALICE, &COL_NOTES, Operation::ReadEvents),
        Err(ReaderPolicyError::WrongScope)
    );

    // Offline host issues non-deliverable authorizations and refuses resume with Offline.
    policy.set_offline(true);
    let offline_auth = policy
        .decide(&ALICE, &COL_NOTES, Operation::FetchContent)
        .authorization()
        .unwrap()
        .clone();
    assert!(!offline_auth.may_deliver());
    assert_eq!(
        policy.resume(&auth, &ALICE, &COL_NOTES, Operation::FetchContent),
        Err(ReaderPolicyError::Offline)
    );

    // Back online: revoke makes prior authorization Stale.
    policy.set_offline(false);
    let older_snapshot = policy.clone();
    policy.apply(&GrantChange::Revoke {
        reader: ALICE,
        collection: COL_NOTES,
        operation: Operation::FetchContent,
    });
    assert_eq!(
        policy.resume(&auth, &ALICE, &COL_NOTES, Operation::FetchContent),
        Err(ReaderPolicyError::Stale)
    );

    // Installing an older revision is rejected as Rollback.
    assert_eq!(
        policy.install(older_snapshot),
        Err(ReaderPolicyError::Rollback)
    );
}

#[test]
fn project_filters_by_read_index_and_fails_closed_on_unregistered() {
    let policy = ReaderPolicy::from_log(&[
        GrantChange::Register(COL_NOTES),
        GrantChange::Register(COL_DOCS),
        GrantChange::Grant {
            reader: ALICE,
            collection: COL_NOTES,
            operation: Operation::ReadIndex,
        },
        GrantChange::Grant {
            reader: ALICE,
            collection: COL_DOCS,
            operation: Operation::ReadEvents,
        },
    ]);

    let rows = vec![
        (COL_NOTES, "note-1"),
        (COL_DOCS, "doc-1"),
        (COL_NOTES, "note-2"),
    ];
    assert_eq!(
        policy.project(&ALICE, &rows),
        Projection::Rows(vec!["note-1", "note-2"])
    );
    assert_eq!(policy.project(&BOB, &rows), Projection::Rows(vec![]));

    // Any row from an unregistered collection makes the entire projection Unavailable.
    let mixed_with_unregistered = vec![(COL_NOTES, "note-1"), (COL_UNREG, "secret")];
    assert_eq!(
        policy.project(&ALICE, &mixed_with_unregistered),
        Projection::Unavailable
    );
}
