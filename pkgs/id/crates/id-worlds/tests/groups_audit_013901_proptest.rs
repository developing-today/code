//! Property-based and boundary audit tests for `id_worlds::groups` and `id_worlds::groups::worlds`.
//!
//! Refs #20785.

use std::collections::BTreeMap;

use id_worlds::groups::worlds::{Isolation, Markers, Worlds};
use id_worlds::groups::{
    Body, Create, Delegate, Event, Key, MemberOp, Policy, RemoveMode, Role, Template,
};
use p2panda_core::Hash;
use proptest::prelude::*;

const ALL_SCOPES: [Role; 5] = [
    Role::Pull,
    Role::Read,
    Role::Write,
    Role::Manage,
    Role::Admin,
];

const fn key(n: u8) -> Key {
    [n; 32]
}

fn hid(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

const fn scope_at(idx: u8) -> Role {
    match idx % 5 {
        0 => Role::Pull,
        1 => Role::Read,
        2 => Role::Write,
        3 => Role::Manage,
        _ => Role::Admin,
    }
}

const fn cross_scope_at(idx: u8) -> Role {
    match idx % 3 {
        0 => Role::Pull,
        1 => Role::Read,
        _ => Role::Write,
    }
}

#[derive(Clone, Default)]
struct WorldLedger {
    events: BTreeMap<String, Vec<Event>>,
    last: BTreeMap<String, Hash>,
    groups: BTreeMap<String, Hash>,
    seq: u64,
}

impl WorldLedger {
    fn push(&mut self, world: &str, author: u8, group: Option<Hash>, body: Body) -> Hash {
        self.seq = self.seq.saturating_add(1);
        let seq = self.seq;
        let id = hid(&format!("{world}-ev-{seq}"));
        let event = Event {
            id,
            author: key(author),
            after: self.last.get(world).copied().into_iter().collect(),
            group,
            at: None,
            body,
        };
        self.last.insert(world.to_owned(), id);
        self.events.entry(world.to_owned()).or_default().push(event);
        id
    }

    fn create(&mut self, world: &str, founder: u8) {
        let id = self.push(
            world,
            founder,
            None,
            Body::Create(Create {
                template: Template::Custom,
                policy: Policy::default(),
                members: Vec::new(),
                admins_on_create: false,
            }),
        );
        self.groups.insert(world.to_owned(), id);
    }

    fn add(&mut self, world: &str, by: u8, who: u8, role: Role) {
        let group = self.groups.get(world).copied();
        let _ = self.push(
            world,
            by,
            group,
            Body::Member(MemberOp::Add {
                member: key(who),
                role,
            }),
        );
    }

    fn remove(&mut self, world: &str, by: u8, who: u8) {
        let group = self.groups.get(world).copied();
        let _ = self.push(
            world,
            by,
            group,
            Body::Member(MemberOp::Remove {
                member: key(who),
                mode: RemoveMode::Revoke,
            }),
        );
    }

    fn cross(&mut self, world: &str, by: u8, to: u8, scope: Role, target_world: &str) {
        let group = self.groups.get(world).copied();
        let _ = self.push(
            world,
            by,
            group,
            Body::Cross {
                delegate: Delegate {
                    grantee: key(to),
                    scope,
                    can_redelegate: false,
                    expires_at: None,
                },
                world: target_world.to_owned(),
            },
        );
    }
}

proptest! {
    #[test]
    fn prop_isolation_serde_and_as_str_roundtrip(unisolated in any::<bool>()) {
        let iso = if unisolated {
            Isolation::Unisolated
        } else {
            Isolation::Isolated
        };
        let expected_word = if unisolated { "unisolated" } else { "isolated" };
        prop_assert_eq!(iso.as_str(), expected_word);

        let Ok(json) = serde_json::to_string(&iso) else {
            return Err(TestCaseError::fail("Isolation must serialize to JSON"));
        };
        let expected_json = format!("\"{expected_word}\"");
        prop_assert_eq!(json, expected_json);

        let Ok(decoded) = serde_json::from_str::<Isolation>(&json) else {
            return Err(TestCaseError::fail("Isolation must deserialize from JSON"));
        };
        prop_assert_eq!(decoded, iso);
    }

    #[test]
    fn prop_empty_worlds_fails_closed_and_defaults_markers(
        world in "[a-z0-9_-]{1,24}",
        actor in prop::array::uniform32(any::<u8>()),
        scope_idx in 0_u8..5_u8,
    ) {
        let empty = Worlds::empty();
        let scope = scope_at(scope_idx);
        prop_assert!(empty.projection(&world).is_none());
        prop_assert!(!empty.holds_here(&world, actor, scope));
        prop_assert!(!empty.may_act(&world, actor, scope));
        prop_assert!(empty.authority(&world, &[actor]).is_empty());
        prop_assert_eq!(
            empty.markers(&world),
            Markers {
                isolation: Isolation::Isolated,
                cross_write: false,
            }
        );
    }

    #[test]
    fn prop_cross_world_grant_obeys_isolation_and_cross_write_matrix(
        home_unisolated in any::<bool>(),
        target_unisolated in any::<bool>(),
        home_cross_write in any::<bool>(),
        target_cross_write in any::<bool>(),
        grant_scope_idx in 0_u8..3_u8,
        check_scope_idx in 0_u8..5_u8,
    ) {
        let grant_scope = cross_scope_at(grant_scope_idx);
        let check_scope = scope_at(check_scope_idx);

        let mut ledger = WorldLedger::default();
        ledger.create("home", 1);
        ledger.add("home", 1, 2, Role::Manage);
        ledger.add("home", 1, 3, Role::Write);
        ledger.create("target", 1);
        ledger.cross("home", 2, 3, grant_scope, "target");

        let mut markers = BTreeMap::new();
        markers.insert(
            String::from("home"),
            Markers {
                isolation: if home_unisolated {
                    Isolation::Unisolated
                } else {
                    Isolation::Isolated
                },
                cross_write: home_cross_write,
            },
        );
        markers.insert(
            String::from("target"),
            Markers {
                isolation: if target_unisolated {
                    Isolation::Unisolated
                } else {
                    Isolation::Isolated
                },
                cross_write: target_cross_write,
            },
        );

        let Ok(worlds) = Worlds::fold(&ledger.events, markers) else {
            return Err(TestCaseError::fail("well-formed ledger must fold"));
        };

        prop_assert!(!worlds.holds_here("target", key(3), check_scope));

        let expected = home_unisolated
            && target_unisolated
            && check_scope <= grant_scope
            && (check_scope < Role::Write || target_cross_write);
        prop_assert_eq!(worlds.may_act("target", key(3), check_scope), expected);
    }

    #[test]
    fn prop_authority_map_matches_highest_may_act_scope_and_is_monotonic(
        member_role_idx in 0_u8..5_u8,
        cross_idx in 0_u8..3_u8,
        both_open in any::<bool>(),
    ) {
        let mut ledger = WorldLedger::default();
        ledger.create("home", 1);
        ledger.add("home", 1, 2, Role::Manage);
        ledger.add("home", 1, 3, Role::Write);
        ledger.create("target", 1);
        ledger.add("target", 1, 4, scope_at(member_role_idx));
        ledger.cross("home", 2, 3, cross_scope_at(cross_idx), "target");

        let iso = if both_open {
            Isolation::Unisolated
        } else {
            Isolation::Isolated
        };
        let mut markers = BTreeMap::new();
        markers.insert(
            String::from("home"),
            Markers {
                isolation: iso,
                cross_write: both_open,
            },
        );
        markers.insert(
            String::from("target"),
            Markers {
                isolation: iso,
                cross_write: both_open,
            },
        );

        let Ok(worlds) = Worlds::fold(&ledger.events, markers) else {
            return Err(TestCaseError::fail("ledger fold must succeed"));
        };

        let probe = [key(1), key(3), key(4), key(9)];
        let auth = worlds.authority("target", &probe);
        for actor in probe {
            for scope in ALL_SCOPES {
                let allowed = worlds.may_act("target", actor, scope);
                let by_map = auth.get(&actor).is_some_and(|highest| *highest >= scope);
                prop_assert_eq!(allowed, by_map);
            }
        }
        prop_assert!(!auth.contains_key(&key(9)));
    }
}

#[test]
fn boundary_grantee_or_grantor_removal_at_home_terminates_crossing()
-> Result<(), id_worlds::groups::FoldError> {
    let mut base = WorldLedger::default();
    base.create("home", 1);
    base.add("home", 1, 2, Role::Manage);
    base.add("home", 1, 3, Role::Write);
    base.create("target", 1);
    base.cross("home", 2, 3, Role::Write, "target");

    let open = BTreeMap::from([
        (
            String::from("home"),
            Markers {
                isolation: Isolation::Unisolated,
                cross_write: true,
            },
        ),
        (
            String::from("target"),
            Markers {
                isolation: Isolation::Unisolated,
                cross_write: true,
            },
        ),
    ]);

    let before = Worlds::fold(&base.events, open.clone())?;
    assert!(before.may_act("target", key(3), Role::Write));

    let mut drop_grantee = base.clone();
    drop_grantee.remove("home", 1, 3);
    let after_grantee = Worlds::fold(&drop_grantee.events, open.clone())?;
    assert!(!after_grantee.may_act("target", key(3), Role::Pull));
    assert!(after_grantee.may_act("target", key(1), Role::Admin));

    let mut drop_grantor = base;
    drop_grantor.remove("home", 1, 2);
    let after_grantor = Worlds::fold(&drop_grantor.events, open)?;
    assert!(!after_grantor.may_act("target", key(3), Role::Pull));
    assert!(after_grantor.may_act("target", key(1), Role::Admin));
    Ok(())
}

#[test]
fn boundary_self_targeted_crossing_does_not_grant_local_authority()
-> Result<(), id_worlds::groups::FoldError> {
    let mut ledger = WorldLedger::default();
    ledger.create("alpha", 1);
    ledger.add("alpha", 1, 2, Role::Manage);
    ledger.cross("alpha", 2, 3, Role::Write, "alpha");

    let markers = BTreeMap::from([(
        String::from("alpha"),
        Markers {
            isolation: Isolation::Unisolated,
            cross_write: true,
        },
    )]);

    let worlds = Worlds::fold(&ledger.events, markers)?;
    assert!(!worlds.holds_here("alpha", key(3), Role::Pull));
    assert!(!worlds.may_act("alpha", key(3), Role::Pull));
    Ok(())
}
