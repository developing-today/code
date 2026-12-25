//! Cross-module property-based tests for `agent_delegation`, `agent_majority`, and `task_delegation`.
//!
//! Covers:
//! - `agent_delegation`: `Role::new` lifetime bounds (`MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS`),
//!   `RoleBinding::bind` + `Delegation::issue` attenuation and owner-only renewal, `verify_join` /
//!   `verify_join_audited` expiry/tamper/redelegation refusals, and `EdgeScopes::parse` +
//!   `authorize_edge` binding enforcement.
//! - `agent_majority`: `ProfileStore` owner-only mutations & monotonic version bumping,
//!   `Visitors` grant/revoke lifecycle and agent-as-human separation against `RoleRegistry`.
//! - `task_delegation`: `TaskDelegation::create` assignment tracking on `delegation_board`,
//!   `Assignee::acting_role`, and audit event recording on owner-created tasks.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role,
    RoleBinding, authorize_edge, verify_join, verify_join_audited,
};
use id_caps::agent_majority::{
    ProfileStore, VISITOR_ROLE, VisitorError, Visitors, WorldProfile, starter_visitor_role,
};
use id_caps::role_config::{RoleRegistry, starter_roles};
use id_caps::task_delegation::{Assignee, DelegationError, TaskDelegation, delegation_board};
use id_caps::work_surfaces::{ItemDraft, Priority, SurfaceActor, SurfaceError, WorkSurfaces};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_world() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}"
}

fn arb_role_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("valid scopes", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn agent_delegation_role_binding_issue_verify_and_expiry_laws(
        owner_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        world in arb_world(),
        role_name in arb_role_name(),
        ceiling in arb_scopes(),
        requested in arb_scopes(),
        now in 1_000u64..1_000_000,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
    ) {
        prop_assume!(owner_seed != other_seed);
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        // Lifetime out of bounds must fail closed.
        prop_assert_eq!(
            Role::new(&role_name, ceiling, vec![world.clone()], MIN_LIFETIME_SECS - 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );
        prop_assert_eq!(
            Role::new(&role_name, ceiling, vec![world.clone()], MAX_LIFETIME_SECS + 1),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );

        let Ok(role) = Role::new(&role_name, ceiling, vec![world.clone()], lifetime) else {
            prop_assert!(false, "valid role must construct");
            return Ok(());
        };
        let Ok(binding) = RoleBinding::bind(&owner_key, &world, &role, agent_id) else {
            prop_assert!(false, "binding to listed world must succeed");
            return Ok(());
        };
        prop_assert_eq!(binding.verify_signature(), Ok(()));

        // Issuing a delegation succeeds iff requested <= ceiling.implied().
        let issued = Delegation::issue(&owner_key, &binding, requested, now, lifetime);
        if ceiling.implied().contains(requested) {
            let Ok(deleg) = issued else {
                prop_assert!(false, "attenuated delegation should issue");
                return Ok(());
            };
            // Valid before expiry, refused at/after expiry.
            let (res_ok, ev_ok) = verify_join_audited(&binding, Some(&deleg), &world, now);
            prop_assert!(res_ok.is_ok());
            prop_assert_eq!(ev_ok.outcome, "granted");

            let (res_exp, ev_exp) =
                verify_join_audited(&binding, Some(&deleg), &world, deleg.expires_at);
            prop_assert_eq!(res_exp, Err(DelegationRefusal::Expired));
            prop_assert_eq!(ev_exp.outcome, format!("refused:{}", DelegationRefusal::Expired.code()));

            // Non-owner cannot renew.
            prop_assert_eq!(
                deleg.renew(&binding, &other_key, now + 1, lifetime),
                Err(DelegationRefusal::NotOwner)
            );

            // EdgeScopes parsing & authorize_edge requires matching binding.
            let scope_str = format!("world:{world} role:{role_name}");
            let Ok(edge) = EdgeScopes::parse(&scope_str) else {
                prop_assert!(false, "valid edge scope string must parse");
                return Ok(());
            };
            prop_assert_eq!(
                authorize_edge(&edge, None, Some(&deleg), now),
                Err(DelegationRefusal::NoRoleBinding)
            );
            prop_assert!(authorize_edge(&edge, Some(&binding), Some(&deleg), now).is_ok());

            // Redelegation (depth != 1) fails closed.
            let mut bad_depth = deleg;
            bad_depth.depth = 2;
            prop_assert_eq!(
                verify_join(&binding, Some(&bad_depth), &world, now),
                Err(DelegationRefusal::Redelegated)
            );
        } else {
            prop_assert_eq!(issued, Err(DelegationRefusal::WidenedBeyondCeiling));
        }
    }

    #[test]
    fn agent_majority_profile_and_visitors_enforce_owner_and_separation(
        world in arb_world(),
        owner in "[a-z]{3,10}",
        impostor in "[a-z]{3,10}",
        visitor_key in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        now in 1_000u64..100_000,
    ) {
        prop_assume!(owner != impostor);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());
        prop_assume!(visitor_key != agent_id.0);

        let mut registry = RoleRegistry::new(&world);
        for starter in starter_roles() {
            let _ = registry.upsert(starter, &owner, now);
        }
        let _ = registry.upsert(starter_visitor_role(), &owner, now);
        let _ = registry.grant("observer", agent_id, &owner, now);

        // ProfileStore enforces owner-only updates and increments version monotonically.
        let mut store = ProfileStore::new(&world, &owner);
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(
            store.set(&registry, &impostor, WorldProfile::agent_majority(), now),
            Err(VisitorError::NotOwner)
        );
        prop_assert_eq!(store.version(), 0);
        prop_assert_eq!(
            store.set(&registry, &owner, WorldProfile::agent_majority(), now + 1),
            Ok(1)
        );
        prop_assert!(store.profile().agent_majority);

        // Visitors rejects agent key as human visitor, allows fresh human visitor, and revokes cleanly.
        let mut visitors = Visitors::new(&world, &owner);
        prop_assert_eq!(
            visitors.grant(&registry, &owner, agent_id.0, VISITOR_ROLE, now + 2),
            Err(VisitorError::AgentAsHuman)
        );
        prop_assert_eq!(
            visitors.grant(&registry, &impostor, visitor_key, VISITOR_ROLE, now + 3),
            Err(VisitorError::NotOwner)
        );
        prop_assert_eq!(
            visitors.grant(&registry, &owner, visitor_key, VISITOR_ROLE, now + 4),
            Ok(())
        );
        prop_assert!(visitors.is_visitor(&visitor_key));
        prop_assert_eq!(
            visitors.grant(&registry, &owner, visitor_key, VISITOR_ROLE, now + 5),
            Err(VisitorError::AlreadyGranted)
        );
        prop_assert_eq!(visitors.revoke(&owner, &visitor_key, now + 6), Ok(()));
        prop_assert!(!visitors.is_visitor(&visitor_key));
    }

    #[test]
    fn task_delegation_create_records_assignment_and_audit(
        world in arb_world(),
        board_name in "[a-z][a-z0-9-]{1,10}",
        title in prop_oneof![" {2,20}", "[A-Za-z0-9 ]{2,20}"],
        now in 1_000u64..100_000,
    ) {
        let owner_actor = SurfaceActor::Owner {
            label: "owner-1".to_owned(),
        };
        let mut registry = RoleRegistry::new(&world);
        for starter in starter_roles() {
            let _ = registry.upsert(starter, "owner-1", now);
        }
        let mut surfaces = WorkSurfaces::new(&world);
        let board = delegation_board(&board_name);
        prop_assert!(surfaces.define_board(&owner_actor, board, now).is_ok());

        let mut delegation = TaskDelegation::new(&world);
        let assignee = Assignee::role("participant");
        prop_assert_eq!(assignee.acting_role(), "participant");

        let blank = title.trim().is_empty();
        let draft = ItemDraft {
            title,
            description: String::new(),
            priority: Priority::Normal,
            blocked_by: BTreeSet::new(),
            artifacts: Vec::new(),
        };
        let result = delegation.create(
            &mut surfaces,
            &registry,
            &owner_actor,
            None,
            &board_name,
            draft,
            assignee.clone(),
            now + 1,
        );
        prop_assert_eq!(delegation.events().len(), 1);
        let event = &delegation.events()[0];
        if blank {
            prop_assert!(matches!(result, Err(DelegationError::Surface(SurfaceError::BadInput))));
            prop_assert!(event.item.is_none());
            prop_assert!(event.outcome.starts_with("refused:"));
            return Ok(());
        }
        let item_id = result.map_err(|err| TestCaseError::fail(format!("owner task creation failed: {err:?}")))?;
        prop_assert_eq!(event.item, Some(item_id));
        prop_assert_eq!(event.outcome.as_str(), "executed");
        let Some(assigned) = delegation.assignment(&board_name, item_id) else {
            prop_assert!(false, "created task must have an Assignment record");
            return Ok(());
        };
        prop_assert_eq!(&assigned.assignee, &assignee);
        prop_assert!(assigned.claimant.is_none());
    }
}
