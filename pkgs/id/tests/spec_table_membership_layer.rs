#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived test tables for `id_core::membership::layer`.
//!
//! Covers causal event gating, holding/releasing out-of-order events, duplicate
//! suppression, malformed/gate/authority refusals, concurrent create canonical
//! displacement, and position-pinned membership and manager queries.

use id_core::membership::gate::Rejection;
use id_core::membership::{AuthId, CausalEvent, Membership, Outcome, Refusal, Role};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

fn key(seed: u8) -> [u8; 32] {
    [seed; 32]
}

fn hash(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

fn individual(seed: u8) -> GroupMember<AuthId> {
    GroupMember::Individual(AuthId::Key(key(seed)))
}

fn create_event(
    id: Hash,
    after: Vec<Hash>,
    author: u8,
    group: Option<Hash>,
    initial_members: Vec<(GroupMember<AuthId>, Access<()>)>,
) -> CausalEvent {
    CausalEvent {
        id,
        after,
        role: Role::Auth {
            author: key(author),
            authorization_actor: None,
            group,
            action: GroupAction::Create { initial_members },
        },
    }
}

fn add_event(
    id: Hash,
    after: Vec<Hash>,
    author: u8,
    group: Option<Hash>,
    member: u8,
    access: Access<()>,
) -> CausalEvent {
    CausalEvent {
        id,
        after,
        role: Role::Auth {
            author: key(author),
            authorization_actor: None,
            group,
            action: GroupAction::Add {
                member: individual(member),
                access,
            },
        },
    }
}

fn remove_event(
    id: Hash,
    after: Vec<Hash>,
    author: u8,
    group: Option<Hash>,
    member: u8,
) -> CausalEvent {
    CausalEvent {
        id,
        after,
        role: Role::Auth {
            author: key(author),
            authorization_actor: None,
            group,
            action: GroupAction::Remove {
                member: individual(member),
            },
        },
    }
}

fn other_event(id: Hash, after: Vec<Hash>) -> CausalEvent {
    CausalEvent {
        id,
        after,
        role: Role::Other,
    }
}

#[test]
fn table_lifecycle_apply_duplicate_and_non_auth_walkthrough() {
    let mut layer = Membership::new();
    let create_id = hash("b47-s1-create");
    let note_id = hash("b47-s1-note");
    let add_id = hash("b47-s1-add");

    let r1 = layer
        .receive(create_event(
            create_id,
            vec![],
            1,
            None,
            vec![(individual(1), Access::manage())],
        ))
        .unwrap();
    assert_eq!(r1, vec![(create_id, Outcome::Applied)]);
    assert!(layer.is_effective(&create_id));
    assert_eq!(layer.dependencies(&create_id), Some(&[][..]));

    // Receiving the same event again is a no-op duplicate.
    let dup = layer
        .receive(create_event(
            create_id,
            vec![],
            1,
            None,
            vec![(individual(1), Access::manage())],
        ))
        .unwrap();
    assert_eq!(dup, vec![(create_id, Outcome::Duplicate)]);

    // A non-auth event is applied and walked through when deriving auth dependencies.
    let r2 = layer
        .receive(other_event(note_id, vec![create_id]))
        .unwrap();
    assert_eq!(r2, vec![(note_id, Outcome::Applied)]);
    assert!(!layer.is_effective(&note_id));

    let r3 = layer
        .receive(add_event(
            add_id,
            vec![note_id],
            1,
            Some(create_id),
            2,
            Access::write(),
        ))
        .unwrap();
    assert_eq!(r3, vec![(add_id, Outcome::Applied)]);
    assert!(layer.is_effective(&add_id));
    assert_eq!(layer.dependencies(&add_id), Some(&[create_id][..]));

    let members = layer.members(create_id);
    assert!(members.contains(&(AuthId::Key(key(1)), Access::manage())));
    assert!(members.contains(&(AuthId::Key(key(2)), Access::write())));
}

#[test]
fn table_out_of_order_hold_and_release_chain() {
    let mut layer = Membership::new();
    let e1 = hash("b47-s1-chain-1");
    let e2 = hash("b47-s1-chain-2");
    let e3 = hash("b47-s1-chain-3");

    // Arrive in reverse order: e3 held on e2, e2 held on e1.
    let o3 = layer
        .receive(add_event(e3, vec![e2], 1, Some(e1), 3, Access::read()))
        .unwrap();
    assert_eq!(o3, vec![(e3, Outcome::Held(vec![e2]))]);

    let o2 = layer
        .receive(add_event(e2, vec![e1], 1, Some(e1), 2, Access::write()))
        .unwrap();
    assert_eq!(o2, vec![(e2, Outcome::Held(vec![e1]))]);

    // Duplicate while held reports Duplicate without altering held queue.
    let dup_held = layer
        .receive(add_event(e2, vec![e1], 1, Some(e1), 2, Access::write()))
        .unwrap();
    assert_eq!(dup_held, vec![(e2, Outcome::Duplicate)]);

    // Root create arrives and releases e2 then e3 in causal order.
    let o1 = layer
        .receive(create_event(
            e1,
            vec![],
            1,
            None,
            vec![(individual(1), Access::manage())],
        ))
        .unwrap();
    assert_eq!(
        o1,
        vec![
            (e1, Outcome::Applied),
            (e2, Outcome::Applied),
            (e3, Outcome::Applied),
        ]
    );
    assert_eq!(layer.members(e1).len(), 3);
}

#[test]
fn table_refusal_reasons_malformed_gate_and_authority() {
    let mut layer = Membership::new();
    let g = hash("b47-s1-refuse-group");
    let other_g = hash("b47-s1-other-group");

    layer
        .receive(create_event(
            g,
            vec![],
            1,
            None,
            vec![
                (individual(1), Access::manage()),
                (individual(2), Access::read()),
            ],
        ))
        .unwrap();

    // 1. Non-create with no group -> Refusal::Malformed, placeholder = false.
    let malformed_id = hash("b47-s1-malformed");
    let r_malformed = layer
        .receive(add_event(malformed_id, vec![g], 1, None, 3, Access::read()))
        .unwrap();
    assert_eq!(
        r_malformed,
        vec![(
            malformed_id,
            Outcome::Refused {
                reason: Refusal::Malformed,
                placeholder: false,
            }
        )]
    );
    assert!(!layer.is_effective(&malformed_id));

    // 2. Non-create with empty auth frontier -> Refusal::Gate(Rejection::NoDependencies).
    let no_deps_id = hash("b47-s1-nodeps");
    let r_nodeps = layer
        .receive(add_event(
            no_deps_id,
            vec![],
            1,
            Some(other_g),
            3,
            Access::read(),
        ))
        .unwrap();
    assert_eq!(
        r_nodeps,
        vec![(
            no_deps_id,
            Outcome::Refused {
                reason: Refusal::Gate(Rejection::NoDependencies),
                placeholder: false,
            }
        )]
    );

    // 3. Sequential duplicate create for existing group -> Refusal::Gate(Rejection::GroupExists).
    let dup_create_id = hash("b47-s1-dup-create");
    let r_dup_create = layer
        .receive(create_event(
            dup_create_id,
            vec![g],
            1,
            Some(g),
            vec![(individual(1), Access::manage())],
        ))
        .unwrap();
    assert_eq!(
        r_dup_create,
        vec![(
            dup_create_id,
            Outcome::Refused {
                reason: Refusal::Gate(Rejection::GroupExists),
                placeholder: false,
            }
        )]
    );

    // 4. Non-manager attempting to add a member -> Refusal::Invalid(_), placeholder = true.
    let unauth_id = hash("b47-s1-unauth");
    let r_unauth = layer
        .receive(add_event(unauth_id, vec![g], 2, Some(g), 4, Access::read()))
        .unwrap();
    assert_eq!(r_unauth.len(), 1);
    assert_eq!(r_unauth[0].0, unauth_id);
    match &r_unauth[0].1 {
        Outcome::Refused {
            reason: Refusal::Invalid(msg),
            placeholder,
        } => {
            assert!(!msg.is_empty(), "invalid refusal should carry crate reason");
            assert!(
                *placeholder,
                "manager exists at dependencies so placeholder should stand in"
            );
        }
        other => panic!("expected Refused(Invalid, placeholder=true), got {other:?}"),
    }
    assert!(!layer.is_effective(&unauth_id));
}

#[test]
fn table_concurrent_creates_converge_regardless_of_arrival_order() {
    let group_id = hash("b47-s1-derived-group");
    let c_a = hash("b47-s1-create-alpha");
    let c_b = hash("b47-s1-create-beta");
    let (winner, loser) = if c_a < c_b { (c_a, c_b) } else { (c_b, c_a) };

    let ev_winner = create_event(
        winner,
        vec![],
        1,
        Some(group_id),
        vec![(individual(1), Access::manage())],
    );
    let ev_loser = create_event(
        loser,
        vec![],
        2,
        Some(group_id),
        vec![(individual(2), Access::manage())],
    );

    // Order 1: winner arrives first, loser arrives second.
    let mut forward = Membership::new();
    forward.receive(ev_winner.clone()).unwrap();
    forward.receive(ev_loser.clone()).unwrap();

    // Order 2: loser arrives first, winner displaces it via canonical rebuild.
    let mut reversed = Membership::new();
    reversed.receive(ev_loser).unwrap();
    let refreshed = reversed.receive(ev_winner).unwrap();

    assert!(
        refreshed
            .iter()
            .any(|(id, out)| *id == winner && *out == Outcome::Applied)
    );
    assert!(refreshed.iter().any(|(id, out)| {
        *id == loser
            && matches!(
                out,
                Outcome::Refused {
                    reason: Refusal::Gate(Rejection::GroupExists),
                    placeholder: false,
                }
            )
    }));

    assert_eq!(forward.members(group_id), reversed.members(group_id));
    assert!(forward.is_effective(&winner));
    assert!(!forward.is_effective(&loser));
    assert!(reversed.is_effective(&winner));
    assert!(!reversed.is_effective(&loser));
}

#[test]
fn table_position_pinned_membership_and_self_leave() {
    let mut layer = Membership::new();
    let g = hash("b47-s1-pos-group");
    let add_bob = hash("b47-s1-add-bob");
    let bob_leaves = hash("b47-s1-bob-leaves");

    layer
        .receive(create_event(
            g,
            vec![],
            1,
            None,
            vec![(individual(1), Access::manage())],
        ))
        .unwrap();
    layer
        .receive(add_event(add_bob, vec![g], 1, Some(g), 2, Access::write()))
        .unwrap();
    // Self-leave is permitted without manage access.
    let leave_out = layer
        .receive(remove_event(bob_leaves, vec![add_bob], 2, Some(g), 2))
        .unwrap();
    assert_eq!(leave_out, vec![(bob_leaves, Outcome::Applied)]);
    assert!(layer.is_effective(&bob_leaves));

    // At create position: only key(1) is a member and manager.
    assert!(layer.is_member_at(key(1), g, &[g]).unwrap());
    assert!(!layer.is_member_at(key(2), g, &[g]).unwrap());
    assert_eq!(layer.managers_at_position(&[g], g).unwrap(), vec![key(1)]);
    assert_eq!(
        layer.members_at_position(&[g], g).unwrap(),
        vec![(key(1), Access::manage())]
    );

    // At add_bob position: both key(1) and key(2) hold access.
    assert_eq!(
        layer.access_at_position(&[add_bob], g, key(2)).unwrap(),
        Some(Access::write())
    );
    assert_eq!(
        layer.members_at_position(&[add_bob], g).unwrap(),
        vec![(key(1), Access::manage()), (key(2), Access::write())]
    );

    // At bob_leaves position: key(2) is removed again.
    assert!(!layer.is_member_at(key(2), g, &[bob_leaves]).unwrap());
    assert_eq!(
        layer.access_at_position(&[bob_leaves], g, key(2)).unwrap(),
        None
    );
}
