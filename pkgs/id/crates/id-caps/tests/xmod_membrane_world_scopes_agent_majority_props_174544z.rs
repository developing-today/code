//! Cross-module property-based tests for `membrane`, `world_scopes`, and
//! `agent_majority` invariants (`Refs #20785`, `Refs #4403`).

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_majority::{
    EVENT_PROFILE_SET, ItemOp, ProfileStore, VISITOR_ROLE, VisitorAct, VisitorError, Visitors,
    WorldProfile, starter_visitor_role,
};
use id_caps::composition_purity::CompositionMode;
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::SurfaceId;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

fn arb_recognized_scopes() -> impl Strategy<Value = WorldScopes> {
    (0_u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized bits", WorldScopes::from_bits)
}

fn build_registry(world: &str, owner: &str, now: u64) -> RoleRegistry {
    let mut registry = RoleRegistry::new(world);
    registry.install_starters(owner, now);
    let _ = registry.upsert(starter_visitor_role(), owner, now);
    let mut contributor = starter_visitor_role();
    contributor.name = "contributor".to_owned();
    contributor.ceiling = WorldScopes::GUEST;
    let _ = registry.upsert(contributor, owner, now);
    let _ = registry.grant("participant", AgentId([1; 32]), owner, now);
    let _ = registry.grant("participant", AgentId([2; 32]), owner, now);
    registry
}

proptest! {
    #[test]
    fn prop_membrane_transitive_revocation_monotonicity_and_idempotence(
        steps in prop::collection::vec((0_usize..=16_usize, arb_boundary()), 1..=16),
        revoke_idx in 0_usize..=16_usize,
    ) {
        let mut membrane = Membrane::new();
        prop_assert!(membrane.is_empty());

        let root = membrane.grant("world.join");
        prop_assert!(membrane.is_root(root));
        prop_assert_eq!(membrane.depth(root), Some(0));
        prop_assert_eq!(membrane.parent(root), None);
        prop_assert_eq!(membrane.boundary(root), None);

        let mut handles = vec![root];
        let mut parents: Vec<Option<usize>> = vec![None];

        for (parent_pick, boundary) in steps {
            let pidx = parent_pick % handles.len();
            let parent_id = handles[pidx];
            let Ok(child) = membrane.derive(parent_id, boundary, "world.chat") else {
                return Err(TestCaseError::fail("deriving from live handle must succeed"));
            };
            prop_assert!(!membrane.is_root(child));
            prop_assert_eq!(membrane.parent(child), Some(parent_id));
            prop_assert_eq!(membrane.boundary(child), Some(boundary));
            let Some(pdepth) = membrane.depth(parent_id) else {
                return Err(TestCaseError::fail("minted parent must have depth"));
            };
            prop_assert_eq!(membrane.depth(child), Some(pdepth + 1));
            prop_assert!(membrane.children(parent_id).contains(&child));
            handles.push(child);
            parents.push(Some(pidx));
        }

        prop_assert_eq!(membrane.len(), handles.len());
        prop_assert_eq!(membrane.live_count(), handles.len());
        prop_assert_eq!(membrane.revoked_count(), 0);

        let target_idx = revoke_idx % handles.len();
        let target_id = handles[target_idx];

        let mut expected_dead: BTreeSet<HandleId> = BTreeSet::new();
        for i in 0..handles.len() {
            let mut cur = Some(i);
            while let Some(node) = cur {
                if node == target_idx {
                    expected_dead.insert(handles[i]);
                    break;
                }
                cur = parents[node];
            }
        }

        let Ok(invalidated) = membrane.revoke(target_id) else {
            return Err(TestCaseError::fail("revoking minted handle must succeed"));
        };
        prop_assert_eq!(invalidated, expected_dead.clone());
        prop_assert_eq!(membrane.live_count() + membrane.revoked_count(), membrane.len());

        for &h in &handles {
            if expected_dead.contains(&h) {
                prop_assert!(!membrane.is_live(h));
                prop_assert!(matches!(membrane.check(h), Err(MembraneError::Revoked(_))));
                prop_assert!(matches!(
                    membrane.derive(h, Boundary::Embed, "world.input"),
                    Err(MembraneError::Revoked(_)),
                ));
            } else {
                prop_assert!(membrane.is_live(h));
                prop_assert_eq!(membrane.check(h), Ok(()));
            }
        }

        // Second revocation is idempotent and returns an empty invalidated set.
        let Ok(second) = membrane.revoke(target_id) else {
            return Err(TestCaseError::fail("repeat revoke on minted handle must return Ok(empty)"));
        };
        prop_assert!(second.is_empty());
    }

    #[test]
    fn prop_membrane_unknown_handles_and_boundary_classification(
        extra in 1_u64..=10_000_u64,
        boundary in arb_boundary(),
    ) {
        let mut membrane = Membrane::new();
        let root = membrane.grant("world.join");
        let unknown = HandleId(root.as_u64().saturating_add(extra));

        prop_assert!(!membrane.is_live(unknown));
        prop_assert!(!membrane.is_root(unknown));
        prop_assert_eq!(membrane.capability(unknown), None);
        prop_assert_eq!(membrane.boundary(unknown), None);
        prop_assert_eq!(membrane.depth(unknown), None);

        let chk = membrane.check(unknown);
        prop_assert_eq!(chk.clone(), Err(MembraneError::UnknownHandle(unknown)));
        if let Err(err) = chk {
            prop_assert_eq!(err.handle_id(), unknown);
            prop_assert_eq!(err.code(), "unknown_handle");
        }

        prop_assert_eq!(
            membrane.revoke(unknown),
            Err(MembraneError::UnknownHandle(unknown)),
        );

        prop_assert_eq!(boundary.is_in_process(), !boundary.is_external());
        prop_assert!(!boundary.as_str().is_empty());
        prop_assert!(Boundary::from(CompositionMode::Embed).is_in_process());
        prop_assert!(Boundary::from(CompositionMode::Integrate).is_in_process());
    }

    #[test]
    fn prop_world_scopes_bits_roundtrip_and_admin_isolation(raw in any::<u8>()) {
        let mask = WorldScopes::all_recognized().bits();
        let parsed = WorldScopes::from_bits(raw);

        if raw & !mask == 0 {
            let Some(scopes) = parsed else {
                return Err(TestCaseError::fail("recognized bits must parse"));
            };
            prop_assert_eq!(scopes.bits(), raw);
            prop_assert_eq!(
                scopes.has_admin_authority(),
                scopes.is_builder() || scopes.is_moderator(),
            );
            prop_assert_eq!(scopes.is_empty(), raw == 0);

            let Ok(json) = serde_json::to_string(&scopes) else {
                return Err(TestCaseError::fail("WorldScopes JSON serialize must succeed"));
            };
            let Ok(decoded) = serde_json::from_str::<WorldScopes>(&json) else {
                return Err(TestCaseError::fail("WorldScopes JSON deserialize must succeed"));
            };
            prop_assert_eq!(decoded, scopes);
        } else {
            prop_assert_eq!(parsed, None);
        }

        prop_assert!(!WorldScopes::ALL.has_admin_authority());
        prop_assert!(!WorldScopes::ALL.is_builder());
        prop_assert!(!WorldScopes::ALL.is_moderator());
    }

    #[test]
    fn prop_world_scopes_lattice_laws_and_names_roundtrip(
        a in arb_recognized_scopes(),
        b in arb_recognized_scopes(),
    ) {
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.difference(b).intersect(b).is_empty());
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);

        let names: Vec<&str> = a.names().collect();
        prop_assert_eq!(WorldScopes::from_names(names.iter().copied()), Some(a));
        prop_assert_eq!(WorldScopes::from_names(["join", "nonexistent_scope"]), None);
    }

    #[test]
    fn prop_world_scopes_attenuation_and_implication(
        parent in arb_recognized_scopes(),
        req in arb_recognized_scopes(),
    ) {
        let implied = parent.implied();
        prop_assert_eq!(implied.implied(), implied);
        prop_assert_eq!(
            parent.reads_chat(),
            parent.contains(WorldScopes::CHAT) || parent.contains(WorldScopes::HISTORY),
        );

        let attenuated = parent.attenuate(req);
        let should_allow = parent.contains(WorldScopes::DELEGATE)
            && req.contains(WorldScopes::JOIN)
            && implied.contains(req);
        prop_assert_eq!(attenuated.is_some(), should_allow);
        if let Some(child) = attenuated {
            prop_assert_eq!(child, req);
            prop_assert!(child.contains(WorldScopes::JOIN));
            prop_assert!(implied.contains(child));
        }
    }

    #[test]
    fn prop_world_scopes_role_presets_consistent(
        idx in 0_usize..WorldScopes::ROLES.len(),
        suffix in "[a-z0-9]{1,8}",
    ) {
        let role = WorldScopes::ROLES[idx];
        let Some(scopes) = WorldScopes::from_role(role) else {
            return Err(TestCaseError::fail("listed role preset must resolve"));
        };
        prop_assert!(!scopes.is_empty());
        prop_assert!(scopes.contains(WorldScopes::JOIN));

        let unknown = format!("unknown_role_{suffix}");
        prop_assert_eq!(WorldScopes::from_role(&unknown), None);
    }

    #[test]
    fn prop_profile_store_owner_only_versioning_and_audit(
        now in 1_000_u64..=2_000_000_000_u64,
        use_agent_majority in any::<bool>(),
    ) {
        let registry = build_registry("studio", "owner", now);
        let mut store = ProfileStore::new("studio", "owner");
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(store.profile(), &WorldProfile::ordinary());

        let target = if use_agent_majority {
            WorldProfile::agent_majority()
        } else {
            WorldProfile::ordinary()
        };

        let non_owner = store.set(&registry, "intruder", target.clone(), now);
        prop_assert_eq!(non_owner.clone(), Err(VisitorError::NotOwner));
        if let Err(err) = non_owner {
            prop_assert_eq!(err.code(), "not_owner");
        }
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(store.events().len(), 1);
        prop_assert_eq!(store.events()[0].kind.as_str(), EVENT_PROFILE_SET);

        let owner_res = store.set(&registry, "owner", target.clone(), now + 1);
        prop_assert_eq!(owner_res, Ok(1));
        prop_assert_eq!(store.version(), 1);
        prop_assert_eq!(store.profile(), &target);
        prop_assert_eq!(&store.to_json()["version"], &serde_json::json!(1));
        prop_assert_eq!(store.events().len(), 2);
    }

    #[test]
    fn prop_visitors_grant_revoke_owner_and_agent_isolation(
        human_byte in 10_u8..=250_u8,
        now in 1_000_u64..=2_000_000_000_u64,
    ) {
        let registry = build_registry("studio", "owner", now);
        let mut visitors = Visitors::new("studio", "owner");
        let human = [human_byte; 32];
        let agent_key = [1_u8; 32];

        prop_assert_eq!(
            visitors.grant(&registry, "intruder", human, VISITOR_ROLE, now),
            Err(VisitorError::NotOwner),
        );
        prop_assert_eq!(
            visitors.grant(&registry, "owner", agent_key, VISITOR_ROLE, now),
            Err(VisitorError::AgentAsHuman),
        );
        prop_assert_eq!(
            visitors.grant(&registry, "owner", human, "missing_role", now),
            Err(VisitorError::UnknownRole),
        );

        prop_assert_eq!(
            visitors.grant(&registry, "owner", human, VISITOR_ROLE, now),
            Ok(()),
        );
        prop_assert!(visitors.is_visitor(&human));
        prop_assert_eq!(visitors.grants().len(), 1);

        prop_assert_eq!(
            visitors.grant(&registry, "owner", human, VISITOR_ROLE, now + 1),
            Err(VisitorError::AlreadyGranted),
        );
        prop_assert_eq!(
            visitors.revoke("intruder", &human, now + 2),
            Err(VisitorError::NotOwner),
        );
        prop_assert_eq!(visitors.revoke("owner", &human, now + 3), Ok(()));
        prop_assert!(!visitors.is_visitor(&human));
        prop_assert_eq!(
            visitors.revoke("owner", &human, now + 4),
            Err(VisitorError::NotAVisitor),
        );
    }

    #[test]
    fn prop_visitor_act_scope_ceiling_and_override_refusal(
        human_byte in 10_u8..=250_u8,
        item_id in 1_u64..=1_000_u64,
        now in 1_000_u64..=2_000_000_000_u64,
    ) {
        let registry = build_registry("studio", "owner", now);
        let mut visitors = Visitors::new("studio", "owner");
        let visitor_key = [human_byte; 32];
        let contrib_key = [human_byte.wrapping_add(1).max(10); 32];

        prop_assert_eq!(
            visitors.grant(&registry, "owner", visitor_key, VISITOR_ROLE, now),
            Ok(()),
        );

        let observe = VisitorAct::Observe {
            surface: SurfaceId::Board("kanban".to_owned()),
        };
        let chat = VisitorAct::PostChat;
        let review = VisitorAct::Review {
            document: "spec".to_owned(),
        };
        let item_act = VisitorAct::Item {
            board: "kanban".to_owned(),
            item: item_id,
            op: ItemOp::Claim,
            holder: None,
        };
        let override_act = VisitorAct::Override {
            board: "kanban".to_owned(),
            item: item_id,
        };

        prop_assert_eq!(observe.needed_scope(), Some(WorldScopes::JOIN));
        prop_assert_eq!(chat.needed_scope(), Some(WorldScopes::CHAT));
        prop_assert_eq!(review.needed_scope(), Some(WorldScopes::INPUT));
        prop_assert_eq!(override_act.needed_scope(), None);

        prop_assert_eq!(visitors.act(&registry, &visitor_key, &observe, now + 1), Ok(()));
        prop_assert_eq!(visitors.act(&registry, &visitor_key, &chat, now + 2), Ok(()));
        prop_assert_eq!(
            visitors.act(&registry, &visitor_key, &review, now + 3),
            Err(VisitorError::OutsideCeiling {
                needed: WorldScopes::INPUT,
            }),
        );
        prop_assert_eq!(
            visitors.act(&registry, &visitor_key, &item_act, now + 4),
            Err(VisitorError::OutsideCeiling {
                needed: WorldScopes::INPUT,
            }),
        );
        prop_assert_eq!(
            visitors.act(&registry, &visitor_key, &override_act, now + 5),
            Err(VisitorError::OwnerOnly),
        );

        if contrib_key != visitor_key {
            prop_assert_eq!(
                visitors.grant(&registry, "owner", contrib_key, "contributor", now + 6),
                Ok(()),
            );
            prop_assert_eq!(
                visitors.act(&registry, &contrib_key, &override_act, now + 7),
                Err(VisitorError::OwnerOnly),
            );
        }
    }

    #[test]
    fn prop_cross_module_membrane_scope_visitor_composition(
        human_byte in 10_u8..=250_u8,
        now in 1_000_u64..=2_000_000_000_u64,
        boundary in arb_boundary(),
    ) {
        let registry = build_registry("studio", "owner", now);
        let mut visitors = Visitors::new("studio", "owner");
        let mut membrane = Membrane::new();
        let human = [human_byte; 32];

        prop_assert_eq!(
            visitors.grant(&registry, "owner", human, VISITOR_ROLE, now),
            Ok(()),
        );
        let root = membrane.grant("world.visitor");
        let Ok(session_handle) = membrane.derive(root, boundary, "world.chat") else {
            return Err(TestCaseError::fail("deriving session handle from live root must succeed"));
        };

        let ceiling = starter_visitor_role().ceiling;
        prop_assert!(ceiling.contains(WorldScopes::JOIN));
        prop_assert!(ceiling.contains(WorldScopes::CHAT));
        prop_assert!(membrane.is_live(session_handle));
        prop_assert_eq!(
            visitors.act(&registry, &human, &VisitorAct::PostChat, now + 1),
            Ok(()),
        );

        // Revoking the root membrane handle atomically kills the derived session handle.
        let Ok(revoked) = membrane.revoke(root) else {
            return Err(TestCaseError::fail("revoking root must succeed"));
        };
        prop_assert!(revoked.contains(&root));
        prop_assert!(revoked.contains(&session_handle));
        prop_assert_eq!(
            membrane.check(session_handle),
            Err(MembraneError::Revoked(session_handle)),
        );
        prop_assert_eq!(
            membrane.derive(session_handle, Boundary::ExternalBridge, "world.join"),
            Err(MembraneError::Revoked(session_handle)),
        );
    }
}
