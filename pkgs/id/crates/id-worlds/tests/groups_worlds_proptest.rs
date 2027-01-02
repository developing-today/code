// ABI.md drift audit (2027-01-02T12:28:09Z, base 64f4ac2d7a05): pure-Rust proptest suite
// for id_worlds::groups::worlds (#20785, cross-world CRDT/graph authority projection
// invariants: Worlds::empty(), Isolation, Markers, Policy). Contains zero C/Roc FFI or
// ABI symbols; no ABI.md drift detected. Refs #20792, Refs #20785
//! Property-based tests for `id_worlds::groups::worlds` (`#20785`).
//!
//! Exercises cross-world CRDT/graph authority projection invariants:
//! - `Worlds::empty()` fails closed for all worlds, actors, and scopes
//! - `Isolation` wire-string and JSON round-trip fidelity
//! - Per-world fold isolation (events in world A never alter `holds_here` in world B)
//! - Cross-world read/write gate symmetry across home/target `Markers`
//! - Removal of a grantee in the home world immediately revokes cross-world reach

use std::collections::BTreeMap;

use id_worlds::groups::policy::Policy;
use id_worlds::groups::worlds::{Isolation, Markers, Worlds};
use id_worlds::groups::{Body, Create, Delegate, Event, Key, MemberOp, RemoveMode, Role, Template};
use p2panda_core::Hash;
use proptest::prelude::*;

fn key(n: u8) -> Key {
    [n; 32]
}

fn hid(name: &str) -> Hash {
    Hash::digest(name.as_bytes())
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

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

#[derive(Clone, Default)]
struct TestLedger {
    events: BTreeMap<String, Vec<Event>>,
    last: BTreeMap<String, Hash>,
    groups: BTreeMap<String, Hash>,
    count: usize,
}

impl TestLedger {
    fn push(&mut self, world: &str, author: u8, group: Option<Hash>, body: Body) -> Hash {
        self.count += 1;
        let id = hid(&format!("{world}-{}", self.count));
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

    fn create(&mut self, world: &str, founder: u8) -> Hash {
        let body = Body::Create(Create {
            template: Template::Custom,
            policy: Policy::default(),
            members: Vec::new(),
            admins_on_create: false,
        });
        let id = self.push(world, founder, None, body);
        self.groups.insert(world.to_owned(), id);
        id
    }

    fn add(&mut self, world: &str, by: u8, who: u8, role: Role) {
        if let Some(&g) = self.groups.get(world) {
            let body = Body::Member(MemberOp::Add {
                member: key(who),
                role,
            });
            self.push(world, by, Some(g), body);
        }
    }

    fn remove(&mut self, world: &str, by: u8, who: u8) {
        if let Some(&g) = self.groups.get(world) {
            let body = Body::Member(MemberOp::Remove {
                member: key(who),
                mode: RemoveMode::Revoke,
            });
            self.push(world, by, Some(g), body);
        }
    }

    fn cross(&mut self, world: &str, by: u8, to: u8, scope: Role, target_world: &str) {
        if let Some(&g) = self.groups.get(world) {
            let body = Body::Cross {
                delegate: Delegate {
                    grantee: key(to),
                    scope,
                    can_redelegate: false,
                    expires_at: None,
                },
                world: target_world.to_owned(),
            };
            self.push(world, by, Some(g), body);
        }
    }
}

proptest! {
    /// `Worlds::empty()` fails closed for every world, actor, and scope, and
    /// defaults every world's `Markers` to `Isolation::Isolated` with `cross_write == false`.
    #[test]
    fn empty_worlds_fails_closed_and_defaults_markers(
        world in arb_world_name(),
        actor_byte in 1_u8..=250,
        scope in arb_role(),
    ) {
        let empty = Worlds::empty();
        let actor = key(actor_byte);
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

    /// `Isolation` serializes to its exact `as_str()` wire word and round-trips JSON.
    #[test]
    fn isolation_wire_string_and_json_roundtrip(iso in arb_isolation()) {
        let Ok(json) = serde_json::to_string(&iso) else {
            return Err(TestCaseError::fail("serialize Isolation failed"));
        };
        prop_assert_eq!(json.as_str(), format!("\"{}\"", iso.as_str()));
        let Ok(back) = serde_json::from_str::<Isolation>(&json) else {
            return Err(TestCaseError::fail("deserialize Isolation failed"));
        };
        prop_assert_eq!(back, iso);
    }

    /// A `Body::Cross` grant from `home` to `target` at scope `S` (Read or Write)
    /// NEVER grants `holds_here` in `target`, and grants `may_act(target, grantee, S)`
    /// if and only if:
    /// - `home` is `Unisolated`, AND
    /// - `target` is `Unisolated`, AND
    /// - if `S >= Role::Write`, `target.cross_write == true`.
    /// Removing the grantee in `home` immediately revokes cross-world reach.
    #[test]
    fn cross_world_grant_respects_markers_and_revokes_on_home_removal(
        home in arb_world_name(),
        target in arb_world_name(),
        home_iso in arb_isolation(),
        home_cw in any::<bool>(),
        target_iso in arb_isolation(),
        target_cw in any::<bool>(),
        write_scope in any::<bool>(),
    ) {
        prop_assume!(home != target);
        let scope = if write_scope { Role::Write } else { Role::Read };

        let mut ledger = TestLedger::default();
        ledger.create(&home, 1);
        ledger.create(&target, 2);
        ledger.add(&home, 1, 3, scope);
        ledger.cross(&home, 1, 3, scope, &target);

        let mut markers = BTreeMap::new();
        markers.insert(
            home.clone(),
            Markers {
                isolation: home_iso,
                cross_write: home_cw,
            },
        );
        markers.insert(
            target.clone(),
            Markers {
                isolation: target_iso,
                cross_write: target_cw,
            },
        );

        let Ok(worlds) = Worlds::fold(&ledger.events, markers.clone()) else {
            return Err(TestCaseError::fail("Worlds::fold failed"));
        };

        // Crossings never confer local `holds_here` in target.
        prop_assert!(!worlds.holds_here(&target, key(3), Role::Pull));
        prop_assert!(worlds.holds_here(&home, key(3), scope));

        let expected_cross = home_iso == Isolation::Unisolated
            && target_iso == Isolation::Unisolated
            && (!write_scope || target_cw);
        prop_assert_eq!(worlds.may_act(&target, key(3), scope), expected_cross);

        // Authority map agrees with `may_act` for founder and grantee.
        let auth = worlds.authority(&target, &[key(2), key(3)]);
        prop_assert_eq!(auth.get(&key(2)), Some(&Role::Admin));
        if expected_cross {
            prop_assert_eq!(auth.get(&key(3)), Some(&scope));
        } else if home_iso == Isolation::Unisolated && target_iso == Isolation::Unisolated {
            // Write crossing still reaches Read/Pull when target is unisolated without cross_write.
            prop_assert_eq!(auth.get(&key(3)), Some(&Role::Read));
        } else {
            prop_assert_eq!(auth.get(&key(3)), None);
        }

        // Removing grantee in home revokes cross-world reach into target.
        ledger.remove(&home, 1, 3);
        let Ok(after_remove) = Worlds::fold(&ledger.events, markers) else {
            return Err(TestCaseError::fail("Worlds::fold after removal failed"));
        };
        prop_assert!(!after_remove.may_act(&target, key(3), Role::Pull));
        prop_assert!(!after_remove.may_act(&target, key(3), scope));
    }
}
