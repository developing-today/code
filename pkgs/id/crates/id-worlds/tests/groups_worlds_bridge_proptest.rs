//! Property-based tests for cross-world authority folding and marker gates
//! (`groups::worlds`).

use std::collections::BTreeMap;

use id_worlds::groups::worlds::{Isolation, Markers, Worlds};
use id_worlds::groups::{
    Body, Create, Delegate, Event, Key, MemberOp, Policy, RemoveMode, Role, Template,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn key(n: u8) -> Key {
    [n; 32]
}

fn hid(name: &str) -> Hash {
    Hash::digest(name.as_bytes())
}

#[derive(Clone, Default)]
struct TestLedger {
    events: BTreeMap<String, Vec<Event>>,
    last: BTreeMap<String, Hash>,
    groups: BTreeMap<String, String>,
    count: usize,
}

impl TestLedger {
    fn push(&mut self, world: &str, author: u8, group: Option<&str>, body: Body) -> String {
        self.count += 1;
        let name = format!("{world}_{}", self.count);
        let event = Event {
            id: hid(&name),
            author: key(author),
            after: self.last.get(world).copied().into_iter().collect(),
            group: group.map(hid),
            at: None,
            body,
        };
        self.last.insert(world.to_owned(), event.id);
        self.events.entry(world.to_owned()).or_default().push(event);
        name
    }

    fn create(&mut self, world: &str, founder: u8) {
        let body = Body::Create(Create {
            template: Template::Custom,
            policy: Policy::default(),
            members: Vec::new(),
            admins_on_create: false,
        });
        let name = self.push(world, founder, None, body);
        self.groups.insert(world.to_owned(), name);
    }

    fn add(&mut self, world: &str, by: u8, who: u8, role: Role) {
        if let Some(group) = self.groups.get(world).cloned() {
            let body = Body::Member(MemberOp::Add {
                member: key(who),
                role,
            });
            self.push(world, by, Some(&group), body);
        }
    }

    fn remove(&mut self, world: &str, by: u8, who: u8) {
        if let Some(group) = self.groups.get(world).cloned() {
            let body = Body::Member(MemberOp::Remove {
                member: key(who),
                mode: RemoveMode::Revoke,
            });
            self.push(world, by, Some(&group), body);
        }
    }

    fn cross(&mut self, world: &str, by: u8, to: u8, scope: Role, target_world: &str) {
        if let Some(group) = self.groups.get(world).cloned() {
            let body = Body::Cross {
                delegate: Delegate {
                    grantee: key(to),
                    scope,
                    can_redelegate: false,
                    expires_at: None,
                },
                world: target_world.to_owned(),
            };
            self.push(world, by, Some(&group), body);
        }
    }
}

fn arb_isolation() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
}

fn arb_role() -> impl Strategy<Value = Role> {
    prop_oneof![
        Just(Role::Pull),
        Just(Role::Read),
        Just(Role::Write),
        Just(Role::Manage),
        Just(Role::Admin),
    ]
}

fn arb_cross_scope() -> impl Strategy<Value = Role> {
    prop_oneof![Just(Role::Pull), Just(Role::Read), Just(Role::Write)]
}

const ALL_ROLES: [Role; 5] = [
    Role::Pull,
    Role::Read,
    Role::Write,
    Role::Manage,
    Role::Admin,
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_isolation_serde_and_empty_worlds_fail_closed(
        iso in arb_isolation(),
        world_name in "[a-z][a-z0-9_-]{0,15}",
        actor_id in 1_u8..=10_u8,
        scope in arb_role(),
    ) {
        let json = serde_json::to_string(&iso)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let expected_json = format!("\"{}\"", iso.as_str());
        prop_assert_eq!(&json, &expected_json);

        let decoded: Isolation = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, iso);

        let empty = Worlds::empty();
        prop_assert!(empty.projection(&world_name).is_none());
        prop_assert_eq!(empty.markers(&world_name), Markers::default());
        prop_assert!(!empty.holds_here(&world_name, key(actor_id), scope));
        prop_assert!(!empty.may_act(&world_name, key(actor_id), scope));
        prop_assert!(empty.authority(&world_name, &[key(actor_id)]).is_empty());
    }

    #[test]
    fn prop_local_role_monotonicity_ignores_isolation_markers(
        assigned_role in arb_role(),
        isolation in arb_isolation(),
        cross_write in any::<bool>(),
    ) {
        let mut ledger = TestLedger::default();
        ledger.create("w", 1);
        ledger.add("w", 1, 2, assigned_role);

        let markers = BTreeMap::from([(
            "w".to_owned(),
            Markers {
                isolation,
                cross_write,
            },
        )]);
        let worlds = Worlds::fold(&ledger.events, markers)
            .map_err(|e| TestCaseError::fail(format!("fold failed: {e:?}")))?;

        for scope in ALL_ROLES {
            let expected = assigned_role >= scope;
            prop_assert_eq!(worlds.holds_here("w", key(2), scope), expected);
            prop_assert_eq!(worlds.may_act("w", key(2), scope), expected);
            prop_assert!(worlds.may_act("w", key(1), scope));
            prop_assert!(!worlds.may_act("w", key(9), scope));
        }

        let auth = worlds.authority("w", &[key(1), key(2), key(9)]);
        prop_assert_eq!(auth.get(&key(1)), Some(&Role::Admin));
        prop_assert_eq!(auth.get(&key(2)), Some(&assigned_role));
        prop_assert_eq!(auth.get(&key(9)), None);
    }

    #[test]
    fn prop_cross_world_marker_gate_matrix(
        home_iso in arb_isolation(),
        home_cw in any::<bool>(),
        target_iso in arb_isolation(),
        target_cw in any::<bool>(),
        cross_scope in arb_cross_scope(),
        query_scope in arb_role(),
    ) {
        let mut ledger = TestLedger::default();
        ledger.create("home", 1);
        ledger.add("home", 1, 2, Role::Write);
        ledger.cross("home", 1, 2, cross_scope, "target");
        ledger.create("target", 3);

        let markers = BTreeMap::from([
            (
                "home".to_owned(),
                Markers {
                    isolation: home_iso,
                    cross_write: home_cw,
                },
            ),
            (
                "target".to_owned(),
                Markers {
                    isolation: target_iso,
                    cross_write: target_cw,
                },
            ),
        ]);
        let worlds = Worlds::fold(&ledger.events, markers)
            .map_err(|e| TestCaseError::fail(format!("fold failed: {e:?}")))?;

        // Crossings never confer local authority in the target world.
        prop_assert!(!worlds.holds_here("target", key(2), query_scope));

        let both_unisolated =
            home_iso == Isolation::Unisolated && target_iso == Isolation::Unisolated;
        let target_accepts_scope = query_scope < Role::Write || target_cw;
        let expected_may_act =
            both_unisolated && target_accepts_scope && query_scope <= cross_scope;

        prop_assert_eq!(worlds.may_act("target", key(2), query_scope), expected_may_act);

        // Manage and Admin are never reachable via crossing without local authority.
        prop_assert!(!worlds.may_act("target", key(2), Role::Manage));
        prop_assert!(!worlds.may_act("target", key(2), Role::Admin));
    }

    #[test]
    fn prop_removing_grantee_at_home_revokes_crossing_without_affecting_target_founder(
        cross_scope in arb_cross_scope(),
        query_scope in arb_role(),
    ) {
        let mut ledger = TestLedger::default();
        ledger.create("home", 1);
        ledger.add("home", 1, 2, Role::Write);
        ledger.cross("home", 1, 2, cross_scope, "target");
        ledger.remove("home", 1, 2);
        ledger.create("target", 3);

        let markers = BTreeMap::from([
            (
                "home".to_owned(),
                Markers {
                    isolation: Isolation::Unisolated,
                    cross_write: true,
                },
            ),
            (
                "target".to_owned(),
                Markers {
                    isolation: Isolation::Unisolated,
                    cross_write: true,
                },
            ),
        ]);
        let worlds = Worlds::fold(&ledger.events, markers)
            .map_err(|e| TestCaseError::fail(format!("fold failed: {e:?}")))?;

        prop_assert!(!worlds.may_act("home", key(2), Role::Pull));
        prop_assert!(!worlds.may_act("target", key(2), query_scope));
        prop_assert!(worlds.may_act("target", key(3), Role::Admin));
    }

    #[test]
    fn prop_self_targeted_crossing_grants_no_extra_local_authority(
        cross_scope in arb_cross_scope(),
    ) {
        let mut ledger = TestLedger::default();
        ledger.create("home", 1);
        ledger.add("home", 1, 2, Role::Pull);
        // Self-targeted crossing naming "home" itself must neither count as local authority
        // nor match crossings_into("home").
        ledger.cross("home", 1, 2, cross_scope, "home");

        let markers = BTreeMap::from([(
            "home".to_owned(),
            Markers {
                isolation: Isolation::Unisolated,
                cross_write: true,
            },
        )]);
        let worlds = Worlds::fold(&ledger.events, markers)
            .map_err(|e| TestCaseError::fail(format!("fold failed: {e:?}")))?;

        prop_assert!(worlds.may_act("home", key(2), Role::Pull));
        prop_assert!(!worlds.may_act("home", key(2), Role::Read));
        prop_assert!(!worlds.may_act("home", key(2), Role::Write));
    }
}
