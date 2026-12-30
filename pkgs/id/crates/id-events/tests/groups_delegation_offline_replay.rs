#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Defensive offline-replay verification tests for `id_events::groups::delegation` (Refs #169).

use id_events::groups::{
    Body, Create, Delegate, Delegation, Event, Key, MemberOp, Outcome, Policy, Projection, Refusal,
    RemoveMode, Role, Template, fold,
};
use p2panda_core::Hash;

fn key(n: u8) -> Key {
    [n; 32]
}

fn id(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

fn outcome_of(proj: &Projection, label: &str) -> Outcome {
    proj.outcome(&id(label))
        .expect("fold records an outcome for every event")
        .clone()
}

fn after(names: &[&str]) -> Vec<Hash> {
    names.iter().map(|n| id(n)).collect()
}

fn evt(
    name: &str,
    author: u8,
    after_names: &[&str],
    group: Option<Hash>,
    at: Option<u64>,
    body: Body,
) -> Event {
    Event {
        id: id(name),
        author: key(author),
        after: after(after_names),
        group,
        at,
        body,
    }
}

fn create_group(name: &str, author: u8, policy: Policy) -> Event {
    evt(
        name,
        author,
        &[],
        None,
        Some(10),
        Body::Create(Create {
            template: Template::Custom,
            policy,
            members: Vec::new(),
            admins_on_create: false,
        }),
    )
}

fn add_member(name: &str, by: u8, group: Hash, who: u8, role: Role, deps: &[&str]) -> Event {
    evt(
        name,
        by,
        deps,
        Some(group),
        Some(20),
        Body::Member(MemberOp::Add {
            member: key(who),
            role,
        }),
    )
}

fn grant(
    name: &str,
    by: u8,
    group: Hash,
    to: u8,
    scope: Role,
    can_redelegate: bool,
    expires_at: Option<u64>,
    at: Option<u64>,
    deps: &[&str],
) -> Event {
    evt(
        name,
        by,
        deps,
        Some(group),
        at,
        Body::Delegate(Delegate {
            grantee: key(to),
            scope,
            can_redelegate,
            expires_at,
        }),
    )
}

#[test]
fn admin_scope_self_grant_and_non_redelegatable_chain_are_refused() {
    let g = id("g");
    let events = vec![
        create_group("g", 1, Policy::default()),
        add_member("a2", 1, g, 2, Role::Write, &["g"]),
        add_member("a3", 1, g, 3, Role::Write, &["a2"]),
        // Admin is never delegable.
        grant(
            "bad_admin",
            1,
            g,
            2,
            Role::Admin,
            true,
            None,
            Some(30),
            &["a3"],
        ),
        // Self-grant is refused as BadGrantee.
        grant(
            "bad_self",
            1,
            g,
            1,
            Role::Write,
            true,
            None,
            Some(30),
            &["a3"],
        ),
        // Non-redelegatable grant 1 -> 2, followed by 2 trying to redelegate to 3 => NoChain.
        grant("g12", 1, g, 2, Role::Write, false, None, Some(30), &["a3"]),
        grant("g23", 2, g, 3, Role::Write, false, None, Some(40), &["g12"]),
    ];
    let proj = fold(&events).unwrap();
    assert_eq!(
        outcome_of(&proj, "bad_admin"),
        Outcome::Refused(Refusal::BadScope)
    );
    assert_eq!(
        outcome_of(&proj, "bad_self"),
        Outcome::Refused(Refusal::BadGrantee)
    );
    assert_eq!(outcome_of(&proj, "g12"), Outcome::Applied);
    assert_eq!(outcome_of(&proj, "g23"), Outcome::Refused(Refusal::NoChain));
}

#[test]
fn bounded_grant_fails_closed_on_untimestamped_and_expired_actions() {
    let g = id("g");
    let events = vec![
        create_group("g", 1, Policy::default()),
        add_member("a2", 1, g, 2, Role::Write, &["g"]),
        add_member("a3", 1, g, 3, Role::Write, &["a2"]),
        // Bounded redelegatable grant 1 -> 2 expiring at t = 100.
        grant(
            "g12",
            1,
            g,
            2,
            Role::Write,
            true,
            Some(100),
            Some(50),
            &["a3"],
        ),
        // Before expiry (t = 99) => Applied.
        grant(
            "ok_before",
            2,
            g,
            3,
            Role::Write,
            false,
            None,
            Some(99),
            &["g12"],
        ),
        // Exact boundary (t = 100) => Expired => NoChain.
        grant(
            "refuse_at_bound",
            2,
            g,
            3,
            Role::Write,
            false,
            None,
            Some(100),
            &["g12"],
        ),
        // Untimestamped action (at = None) fails closed against bounded grant (#14876).
        grant(
            "refuse_untimestamped",
            2,
            g,
            3,
            Role::Write,
            false,
            None,
            None,
            &["g12"],
        ),
    ];
    let proj = fold(&events).unwrap();
    assert_eq!(outcome_of(&proj, "ok_before"), Outcome::Applied);
    assert_eq!(
        outcome_of(&proj, "refuse_at_bound"),
        Outcome::Refused(Refusal::NoChain)
    );
    assert_eq!(
        outcome_of(&proj, "refuse_untimestamped"),
        Outcome::Refused(Refusal::NoChain)
    );
}

#[test]
fn crossing_grant_enforces_world_name_and_write_scope_ceiling() {
    let g = id("g");
    let events = vec![
        create_group("g", 1, Policy::default()),
        add_member("a2", 1, g, 2, Role::Manage, &["g"]),
        // Valid crossing (Write, non-empty world) => Applied.
        evt(
            "cross_ok",
            1,
            &["a2"],
            Some(g),
            Some(30),
            Body::Cross {
                delegate: Delegate {
                    grantee: key(2),
                    scope: Role::Write,
                    can_redelegate: false,
                    expires_at: None,
                },
                world: "world-beta".to_owned(),
            },
        ),
        // Scope above Write (Manage) => NotCrossable.
        evt(
            "cross_manage",
            1,
            &["a2"],
            Some(g),
            Some(30),
            Body::Cross {
                delegate: Delegate {
                    grantee: key(2),
                    scope: Role::Manage,
                    can_redelegate: false,
                    expires_at: None,
                },
                world: "world-beta".to_owned(),
            },
        ),
        // Whitespace-only or control-char world name => NotCrossable.
        evt(
            "cross_blank",
            1,
            &["a2"],
            Some(g),
            Some(30),
            Body::Cross {
                delegate: Delegate {
                    grantee: key(2),
                    scope: Role::Read,
                    can_redelegate: false,
                    expires_at: None,
                },
                world: "   ".to_owned(),
            },
        ),
        evt(
            "cross_ctrl",
            1,
            &["a2"],
            Some(g),
            Some(30),
            Body::Cross {
                delegate: Delegate {
                    grantee: key(2),
                    scope: Role::Read,
                    can_redelegate: false,
                    expires_at: None,
                },
                world: "world\x07x".to_owned(),
            },
        ),
    ];
    let proj = fold(&events).unwrap();
    assert_eq!(outcome_of(&proj, "cross_ok"), Outcome::Applied);
    assert_eq!(
        outcome_of(&proj, "cross_manage"),
        Outcome::Refused(Refusal::NotCrossable)
    );
    assert_eq!(
        outcome_of(&proj, "cross_blank"),
        Outcome::Refused(Refusal::NotCrossable)
    );
    assert_eq!(
        outcome_of(&proj, "cross_ctrl"),
        Outcome::Refused(Refusal::NotCrossable)
    );
}

#[test]
fn veto_requires_causal_visibility_and_grantor_or_manager_authority() {
    let g = id("g");
    let events = vec![
        create_group("g", 1, Policy::default()),
        add_member("a2", 1, g, 2, Role::Write, &["g"]),
        add_member("a3", 1, g, 3, Role::Write, &["a2"]),
        grant("g12", 1, g, 2, Role::Write, true, None, Some(30), &["a3"]),
        // Veto that has NOT causally seen g12 => UnknownGrant.
        evt(
            "veto_unseen",
            1,
            &["a3"],
            Some(g),
            Some(35),
            Body::Veto { grant: id("g12") },
        ),
        // Non-manager grantee (3) trying to veto 1's grant => NotManager.
        evt(
            "veto_non_mgr",
            3,
            &["g12"],
            Some(g),
            Some(35),
            Body::Veto { grant: id("g12") },
        ),
        // Grantor of record (1) vetoing after g12 => Applied, cutting 2 -> 3 chain.
        evt(
            "veto_ok",
            1,
            &["g12"],
            Some(g),
            Some(40),
            Body::Veto { grant: id("g12") },
        ),
        grant(
            "after_veto",
            2,
            g,
            3,
            Role::Write,
            false,
            None,
            Some(50),
            &["veto_ok"],
        ),
    ];
    let proj = fold(&events).unwrap();
    assert_eq!(
        outcome_of(&proj, "veto_unseen"),
        Outcome::Refused(Refusal::UnknownGrant)
    );
    assert_eq!(
        outcome_of(&proj, "veto_non_mgr"),
        Outcome::Refused(Refusal::NotManager)
    );
    assert_eq!(outcome_of(&proj, "veto_ok"), Outcome::Applied);
    assert_eq!(
        outcome_of(&proj, "after_veto"),
        Outcome::Refused(Refusal::NoChain)
    );
}

#[test]
fn keep_prior_removal_does_not_revive_old_grants_after_re_add() {
    let g = id("g");
    let policy = Policy {
        delegation: Some(Delegation::KeepPrior),
        ..Policy::default()
    };
    let events = vec![
        create_group("g", 1, policy),
        add_member("a2", 1, g, 2, Role::Write, &["g"]),
        add_member("a3", 1, g, 3, Role::Write, &["a2"]),
        grant("g12", 1, g, 2, Role::Write, true, None, Some(30), &["a3"]),
        // Remove 2 with KeepPrior, then re-add 2 cleanly (#169).
        evt(
            "rm2",
            1,
            &["g12"],
            Some(g),
            Some(40),
            Body::Member(MemberOp::Remove {
                member: key(2),
                mode: RemoveMode::KeepPrior,
            }),
        ),
        add_member("readd2", 1, g, 2, Role::Write, &["rm2"]),
        // 2's pre-removal grant g12 must NOT revive after re-add => NoChain.
        grant(
            "post_readd",
            2,
            g,
            3,
            Role::Write,
            false,
            None,
            Some(60),
            &["readd2"],
        ),
    ];
    let proj = fold(&events).unwrap();
    assert_eq!(outcome_of(&proj, "rm2"), Outcome::Applied);
    assert_eq!(outcome_of(&proj, "readd2"), Outcome::Applied);
    assert_eq!(
        outcome_of(&proj, "post_readd"),
        Outcome::Refused(Refusal::NoChain)
    );
}

#[test]
fn delegation_fold_is_order_independent_under_reversed_offline_replay() {
    let g = id("g");
    let forward = vec![
        create_group("g", 1, Policy::default()),
        add_member("a2", 1, g, 2, Role::Write, &["g"]),
        add_member("a3", 1, g, 3, Role::Write, &["a2"]),
        grant(
            "g12",
            1,
            g,
            2,
            Role::Write,
            true,
            Some(500),
            Some(30),
            &["a3"],
        ),
        grant("g23", 2, g, 3, Role::Write, false, None, Some(40), &["g12"]),
    ];
    let mut reversed = forward.clone();
    reversed.reverse();

    let p_fwd = fold(&forward).unwrap();
    let p_rev = fold(&reversed).unwrap();
    for name in ["g", "a2", "a3", "g12", "g23"] {
        assert_eq!(outcome_of(&p_fwd, name), outcome_of(&p_rev, name));
    }
    assert_eq!(p_fwd.group(&g), p_rev.group(&g));
    assert_eq!(
        p_fwd.grants_in_force().collect::<Vec<_>>(),
        p_rev.grants_in_force().collect::<Vec<_>>()
    );
}
