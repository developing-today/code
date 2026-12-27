//! Defensive offline-replay verification tests for `id_events::groups::fold`.
//!
//! Covers `FoldError::DuplicateId`, `FoldError::MissingDependency`, `FoldError::Cycle`,
//! permutation-invariant convergence across arrival orders, deterministic lower-ID
//! tie-breaking under concurrent member-cap contention, and `Refusal::UnresolvedRemoveMode`
//! enforcement (`#162`, `#4405`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use p2panda_core::Hash;

use id_events::groups::fold::{FoldError, Outcome, Refusal, fold};
use id_events::groups::{
    Body, Create, Event, Key, MemberOp, Policy, RemoveMode, Role, Template,
};

const OWNER: Key = [0x01; 32];
const ALICE: Key = [0x02; 32];
const BOB: Key = [0x03; 32];

fn make_event(
    id_bytes: [u8; 32],
    author: Key,
    after: Vec<Hash>,
    group: Option<Hash>,
    body: Body,
) -> Event {
    Event {
        id: Hash::from_bytes(id_bytes),
        author,
        after,
        group,
        at: Some(1_700_000_000),
        body,
    }
}

fn create_group_event(id_bytes: [u8; 32], member_cap: Option<usize>) -> Event {
    let policy = Policy {
        member_cap,
        ..Policy::default()
    };
    make_event(
        id_bytes,
        OWNER,
        Vec::new(),
        None,
        Body::Create(Create {
            template: Template::Custom,
            policy,
            members: Vec::new(),
            admins_on_create: false,
        }),
    )
}

#[test]
fn offline_replay_rejects_duplicate_event_ids() {
    let create = create_group_event([0x10; 32], None);
    let err = fold(&[create.clone(), create.clone()]).unwrap_err();
    assert_eq!(err, FoldError::DuplicateId(create.id));
}

#[test]
fn offline_replay_rejects_missing_causal_dependency() {
    let missing_parent = Hash::from_bytes([0x99; 32]);
    let orphan = make_event(
        [0x11; 32],
        OWNER,
        vec![missing_parent],
        Some(missing_parent),
        Body::Member(MemberOp::Add {
            member: ALICE,
            role: Role::Read,
        }),
    );
    let err = fold(&[orphan.clone()]).unwrap_err();
    assert_eq!(
        err,
        FoldError::MissingDependency {
            op: orphan.id,
            dependency: missing_parent,
        }
    );
}

#[test]
fn offline_replay_rejects_causal_after_cycle() {
    let id_a = Hash::from_bytes([0x21; 32]);
    let id_b = Hash::from_bytes([0x22; 32]);
    let ev_a = make_event(
        [0x21; 32],
        OWNER,
        vec![id_b],
        None,
        Body::Create(Create {
            template: Template::Custom,
            policy: Policy::default(),
            members: Vec::new(),
            admins_on_create: false,
        }),
    );
    let ev_b = make_event(
        [0x22; 32],
        OWNER,
        vec![id_a],
        Some(id_a),
        Body::Member(MemberOp::Add {
            member: ALICE,
            role: Role::Read,
        }),
    );
    let err = fold(&[ev_a, ev_b]).unwrap_err();
    assert_eq!(err, FoldError::Cycle);
}

#[test]
fn offline_replay_fold_is_permutation_invariant_across_arrival_orders() {
    let create = create_group_event([0x30; 32], None);
    let add_alice = make_event(
        [0x31; 32],
        OWNER,
        vec![create.id],
        Some(create.id),
        Body::Member(MemberOp::Add {
            member: ALICE,
            role: Role::Read,
        }),
    );
    let add_bob = make_event(
        [0x32; 32],
        OWNER,
        vec![create.id],
        Some(create.id),
        Body::Member(MemberOp::Add {
            member: BOB,
            role: Role::Write,
        }),
    );

    let forward = fold(&[create.clone(), add_alice.clone(), add_bob.clone()]).unwrap();
    let reversed = fold(&[add_bob.clone(), add_alice.clone(), create.clone()]).unwrap();
    let shuffled = fold(&[add_alice, create.clone(), add_bob]).unwrap();

    assert_eq!(forward.group(&create.id), reversed.group(&create.id));
    assert_eq!(forward.group(&create.id), shuffled.group(&create.id));
    let view = forward.group(&create.id).unwrap();
    assert!(view.members.contains_key(&ALICE));
    assert!(view.members.contains_key(&BOB));
}

#[test]
fn offline_replay_concurrent_member_cap_tie_breaks_by_lower_event_id() {
    // Cap = 2 (OWNER + 1 more member). Two concurrent adds race for the final slot.
    let create = create_group_event([0x40; 32], Some(2));
    let lower_id_add = make_event(
        [0x41; 32],
        OWNER,
        vec![create.id],
        Some(create.id),
        Body::Member(MemberOp::Add {
            member: ALICE,
            role: Role::Read,
        }),
    );
    let higher_id_add = make_event(
        [0x42; 32],
        OWNER,
        vec![create.id],
        Some(create.id),
        Body::Member(MemberOp::Add {
            member: BOB,
            role: Role::Read,
        }),
    );

    // Regardless of arrival order, lower event ID wins and higher ID hits OverCap { cap: 2 }.
    let proj_ab = fold(&[create.clone(), lower_id_add.clone(), higher_id_add.clone()]).unwrap();
    let proj_ba = fold(&[higher_id_add.clone(), create.clone(), lower_id_add.clone()]).unwrap();

    assert_eq!(proj_ab.outcome(&lower_id_add.id), Some(&Outcome::Applied));
    assert_eq!(
        proj_ab.outcome(&higher_id_add.id),
        Some(&Outcome::Refused(Refusal::OverCap { cap: 2 }))
    );
    assert_eq!(proj_ab.group(&create.id), proj_ba.group(&create.id));
    let view = proj_ab.group(&create.id).unwrap();
    assert!(view.members.contains_key(&ALICE));
    assert!(!view.members.contains_key(&BOB));
}

#[test]
fn offline_replay_refuses_unresolved_server_default_remove_mode() {
    let create = create_group_event([0x50; 32], None);
    let add_alice = make_event(
        [0x51; 32],
        OWNER,
        vec![create.id],
        Some(create.id),
        Body::Member(MemberOp::Add {
            member: ALICE,
            role: Role::Read,
        }),
    );
    let bad_remove = make_event(
        [0x52; 32],
        OWNER,
        vec![add_alice.id],
        Some(create.id),
        Body::Member(MemberOp::Remove {
            member: ALICE,
            mode: RemoveMode::ServerDefault,
        }),
    );

    let proj = fold(&[create.clone(), add_alice, bad_remove.clone()]).unwrap();
    assert_eq!(
        proj.outcome(&bad_remove.id),
        Some(&Outcome::Refused(Refusal::UnresolvedRemoveMode))
    );
    assert!(proj.group(&create.id).unwrap().members.contains_key(&ALICE));
}
