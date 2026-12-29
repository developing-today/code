//! Spec-derived test table: Membership Admission Gate (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/membership/gate.rs` (P2.2).
//!
//! - Self-cycles (`op.dependencies.contains(&op.id)`) are rejected fail-closed
//!   with `Rejection::GroupAbsent` rather than parked in `Admission::Wait`.
//! - Missing dependencies return `Admission::Wait(missing)` with deduplicated
//!   hashes in order of appearance.
//! - A `Create` operation is admitted when no standing create exists for
//!   `group_id` or when `standing.id == op.id`; a sequential create that
//!   causally follows the standing create returns `Rejection::GroupExists`; a
//!   concurrent create for the same group returns `Admission::Displace(standing.id)`.
//! - A non-create with empty dependencies returns `Rejection::NoDependencies`.
//! - A non-create whose `group_id` does not exist at its dependencies returns
//!   `Rejection::GroupAbsent`; otherwise it returns `Admission::Admit`.
//!
//! Coverage statement: covers `Admission`, `Rejection`, and `admit` across all
//! decision branches. Does not cover `GroupCrdt::process` authority validation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::gate::{Admission, Rejection, admit};
use id_core::membership::{AuthId, AuthOperation, Graph, GroupState};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

fn key(n: u8) -> AuthId {
    AuthId::Key([n; 32])
}

fn group(n: u8) -> AuthId {
    AuthId::Group(Hash::digest([n]))
}

fn make_op(
    id: u8,
    group_id: AuthId,
    deps: &[u8],
    action: GroupAction<AuthId, ()>,
) -> AuthOperation {
    AuthOperation {
        id: Hash::digest([id]),
        author: key(1),
        authorization_actor: None,
        dependencies: deps.iter().map(|d| Hash::digest([*d])).collect(),
        group_id,
        action,
    }
}

fn create_op(id: u8, group_id: AuthId, deps: &[u8], members: &[u8]) -> AuthOperation {
    let initial_members = members
        .iter()
        .map(|m| (GroupMember::Individual(key(*m)), Access::manage()))
        .collect();
    make_op(id, group_id, deps, GroupAction::Create { initial_members })
}

fn state_with_group(id: u8) -> GroupState {
    let op = create_op(id, group(id), &[], &[1, 2]);
    Graph::process(Graph::init(), &op).unwrap()
}

#[test]
fn self_cycle_and_missing_dependencies_are_handled_before_group_checks() {
    let empty = Graph::init();

    // Self-cycle fails closed with GroupAbsent.
    let self_cycle = create_op(1, group(1), &[1], &[1]);
    assert_eq!(
        admit(&empty, &self_cycle),
        Admission::Reject(Rejection::GroupAbsent)
    );

    // Missing dependencies return deduplicated Wait list in encounter order.
    let waiting = make_op(
        5,
        group(1),
        &[10, 11, 10],
        GroupAction::Add {
            member: GroupMember::Individual(key(3)),
            access: Access::read(),
        },
    );
    assert_eq!(
        admit(&empty, &waiting),
        Admission::Wait(vec![Hash::digest([10]), Hash::digest([11])])
    );
}

#[test]
fn create_admission_idempotence_sequential_reject_and_concurrent_displace() {
    let empty = Graph::init();
    let c1 = create_op(10, group(10), &[], &[1, 2]);
    assert_eq!(admit(&empty, &c1), Admission::Admit);

    let state = Graph::process(empty, &c1).unwrap();

    // Re-checking the exact standing create is admitted (idempotent).
    assert_eq!(admit(&state, &c1), Admission::Admit);

    // Sequential duplicate create (depends on c1) is rejected with GroupExists.
    let seq_dup = create_op(11, group(10), &[10], &[1]);
    assert_eq!(
        admit(&state, &seq_dup),
        Admission::Reject(Rejection::GroupExists)
    );

    // Concurrent duplicate create (no dependency on c1) triggers Displace(c1.id).
    let conc_dup = create_op(12, group(10), &[], &[2]);
    assert_eq!(admit(&state, &conc_dup), Admission::Displace(c1.id));
}

#[test]
fn non_create_requires_dependencies_and_existing_group() {
    let state = state_with_group(10);

    // Non-create with empty dependencies -> NoDependencies.
    let no_deps = make_op(
        20,
        group(10),
        &[],
        GroupAction::Remove {
            member: GroupMember::Individual(key(2)),
        },
    );
    assert_eq!(
        admit(&state, &no_deps),
        Admission::Reject(Rejection::NoDependencies)
    );

    // Non-create targeting a group absent at its dependencies -> GroupAbsent.
    let absent_group = make_op(
        21,
        group(99),
        &[10],
        GroupAction::Add {
            member: GroupMember::Individual(key(3)),
            access: Access::read(),
        },
    );
    assert_eq!(
        admit(&state, &absent_group),
        Admission::Reject(Rejection::GroupAbsent)
    );

    // Non-create targeting an existing group at its dependencies -> Admit.
    let valid_add = make_op(
        22,
        group(10),
        &[10],
        GroupAction::Add {
            member: GroupMember::Individual(key(3)),
            access: Access::read(),
        },
    );
    assert_eq!(admit(&state, &valid_add), Admission::Admit);
}
