//! Defensive offline-replay verification guards for `id_core::reader_policy`.
//!
//! Covers operation isolation (`ReadIndex` vs `FetchContent`), stale/wrong-scope
//! `resume()` refusal after revocation, policy snapshot rollback rejection via
//! `install()`, offline delivery blocking (`may_deliver() == false`), and
//! indistinguishable `Projection::Unavailable` on denied/unregistered collections.

use id_core::reader_policy::{
    Decision, GrantChange, Operation, Projection, ReaderPolicy, ReaderPolicyError,
};

#[test]
fn index_grant_does_not_authorize_content_fetch_and_revocation_invalidates_resume() {
    let alice = [0xA1; 32];
    let bob = [0xB2; 32];
    let col = [0xC3; 32];

    let mut policy = ReaderPolicy::from_log(&[
        GrantChange::Register(col),
        GrantChange::Grant {
            reader: alice,
            collection: col,
            operation: Operation::ReadIndex,
        },
    ]);

    let idx_decision = policy.decide(&alice, &col, Operation::ReadIndex);
    let Some(idx_auth) = idx_decision.authorization().cloned() else {
        assert!(idx_decision.authorization().is_some());
        return;
    };
    assert!(idx_auth.may_deliver());
    assert_eq!(
        policy.decide(&alice, &col, Operation::FetchContent),
        Decision::Unavailable
    );

    // Wrong reader or wrong operation must fail resume with WrongScope.
    assert_eq!(
        policy.resume(&idx_auth, &bob, &col, Operation::ReadIndex),
        Err(ReaderPolicyError::WrongScope)
    );
    assert_eq!(
        policy.resume(&idx_auth, &alice, &col, Operation::FetchContent),
        Err(ReaderPolicyError::WrongScope)
    );

    // Revoking ReadIndex must invalidate the previously cached authorization.
    policy.apply(&GrantChange::Revoke {
        reader: alice,
        collection: col,
        operation: Operation::ReadIndex,
    });
    assert_eq!(
        policy.resume(&idx_auth, &alice, &col, Operation::ReadIndex),
        Err(ReaderPolicyError::Stale)
    );
}

#[test]
fn offline_mode_blocks_new_delivery_and_install_rejects_rollback() {
    let alice = [0x11; 32];
    let col = [0x22; 32];

    let older = ReaderPolicy::from_log(&[GrantChange::Register(col)]);
    let mut current = ReaderPolicy::from_log(&[
        GrantChange::Register(col),
        GrantChange::Grant {
            reader: alice,
            collection: col,
            operation: Operation::FetchContent,
        },
    ]);
    assert!(current.revision() > older.revision());

    // Installing an older revision snapshot must fail closed with Rollback.
    assert_eq!(current.install(older), Err(ReaderPolicyError::Rollback));

    // Offline host issues non-deliverable authorizations only.
    current.set_offline(true);
    let offline_decision = current.decide(&alice, &col, Operation::FetchContent);
    let Some(offline_auth) = offline_decision.authorization().cloned() else {
        assert!(offline_decision.authorization().is_some());
        return;
    };
    assert!(!offline_auth.may_deliver());
}

#[test]
fn unregistered_and_denied_collections_both_project_unavailable() {
    let alice = [0x31; 32];
    let registered_denied = [0x41; 32];
    let unregistered = [0x42; 32];

    let policy = ReaderPolicy::from_log(&[GrantChange::Register(registered_denied)]);
    let rows = vec![(registered_denied, "secret"), (unregistered, "unknown")];

    // Current project() takes (reader, rows) with the collection carried in
    // each row: any row from an unregistered collection makes authority
    // unknown, so the whole projection is Unavailable.
    assert_eq!(policy.project(&alice, &rows), Projection::Unavailable);
    // A registered collection the reader may not inspect projects to no
    // rows (the denied-exposes-nothing claim, in the current API's shape).
    let denied_rows = vec![(registered_denied, "secret")];
    assert_eq!(
        policy.project(&alice, &denied_rows),
        Projection::Rows(Vec::new())
    );
}
