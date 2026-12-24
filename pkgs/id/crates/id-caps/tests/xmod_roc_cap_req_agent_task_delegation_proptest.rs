//! Cross-module property-based tests for `roc_cap_req`, `agent_delegation`,
//! and `task_delegation` invariants in `id-caps`.

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding,
};
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc};
use id_caps::roc_cap_req::{generate_cap_req, generate_cap_result};
use id_caps::task_delegation::{
    Assignee, DELEGATION_STATES, TaskDelegation, delegation_board,
};
use id_caps::world_caps::PurityLevel;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}".prop_map(String::from)
}

proptest! {
    #[test]
    fn roc_cap_req_determinism_and_unknown_schema_refusal(
        bad_version in 2u32..=100,
    ) {
        let valid_doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![
                CapExpr::atom("time.now"),
                CapExpr::atom("random.u64"),
            ]),
            optional: Vec::new(),
        };
        // The doc requires random.u64, which is not L1-pure; generation
        // is requested at the lattice top so only determinism is tested.
        let req_a = generate_cap_req(&valid_doc, PurityLevel::UnscopedImpure);
        let req_b = generate_cap_req(&valid_doc, PurityLevel::UnscopedImpure);
        prop_assert!(req_a.is_ok());
        if let (Ok(a), Ok(b)) = (req_a, req_b) {
            prop_assert_eq!(a, b);
        }

        let res_a = generate_cap_result(&valid_doc, PurityLevel::UnscopedImpure);
        let res_b = generate_cap_result(&valid_doc, PurityLevel::UnscopedImpure);
        prop_assert!(res_a.is_ok());
        if let (Ok(a), Ok(b)) = (res_a, res_b) {
            prop_assert_eq!(a, b);
        }

        // Unsupported schema version fails closed.
        let bad_doc = CapRequirementsDoc {
            schema_version: bad_version,
            required: CapExpr::AllOf(vec![CapExpr::atom("time.now")]),
            optional: Vec::new(),
        };
        prop_assert!(generate_cap_req(&bad_doc, PurityLevel::UnscopedImpure).is_err());
        prop_assert!(generate_cap_result(&bad_doc, PurityLevel::UnscopedImpure).is_err());
    }

    #[test]
    fn agent_delegation_role_binding_lifetime_and_widening_boundaries(
        owner_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        world_id in ident_strategy(),
        role_name in ident_strategy(),
        now in 1u64..=1_000_000_000,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        too_short in 0u64..MIN_LIFETIME_SECS,
        too_long_delta in 1u64..=10_000,
    ) {
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());
        prop_assert_eq!(agent_id.to_hex().len(), 64);
        prop_assert!(agent_id.verifying_key().is_ok());

        // Lifetime out-of-bounds fails closed.
        prop_assert_eq!(
            Role::new(role_name.clone(), WorldScopes::JOIN, vec![world_id.clone()], too_short),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );
        prop_assert_eq!(
            Role::new(
                role_name.clone(),
                WorldScopes::JOIN,
                vec![world_id.clone()],
                MAX_LIFETIME_SECS.saturating_add(too_long_delta),
            ),
            Err(DelegationRefusal::LifetimeOutOfBounds)
        );

        let role = Role::new(role_name, WorldScopes::JOIN, vec![world_id.clone()], lifetime);
        prop_assert!(role.is_ok());
        if let Ok(role) = role {
            prop_assert!(role.applies_to(&world_id));
            prop_assert!(!role.applies_to("other-unlisted-world"));

            let binding = RoleBinding::bind(&owner_key, &world_id, &role, agent_id);
            prop_assert!(binding.is_ok());
            if let Ok(binding) = binding {
                prop_assert!(binding.verify_signature().is_ok());

                // Issuing within ceiling succeeds.
                let issued = Delegation::issue(&owner_key, &binding, WorldScopes::JOIN, now, DEFAULT_LIFETIME_SECS);
                prop_assert!(issued.is_ok());
                if let Ok(deleg) = issued {
                    prop_assert_eq!(deleg.expires_at, now.saturating_add(DEFAULT_LIFETIME_SECS));
                    prop_assert_eq!(deleg.proof_ref().len(), 64);
                }

                // Widening beyond ceiling (CHAT not in JOIN) fails closed.
                prop_assert_eq!(
                    Delegation::issue(&owner_key, &binding, WorldScopes::CHAT, now, DEFAULT_LIFETIME_SECS),
                    Err(DelegationRefusal::WidenedBeyondCeiling)
                );

                // Non-owner key fails closed.
                if owner_seed != other_seed {
                    prop_assert_eq!(
                        Delegation::issue(&other_key, &binding, WorldScopes::JOIN, now, DEFAULT_LIFETIME_SECS),
                        Err(DelegationRefusal::NotOwner)
                    );
                }
            }
        }

        // EdgeScopes rejects empty/invalid scope strings.
        prop_assert!(EdgeScopes::parse("").is_err());
    }

    #[test]
    fn task_delegation_board_assignee_and_empty_state_invariants(
        world_id in ident_strategy(),
        board_name in ident_strategy(),
        role_name in ident_strategy(),
        item_id in any::<u64>(),
    ) {
        let board = delegation_board(&board_name);
        prop_assert_eq!(board.name.as_str(), board_name.as_str());
        prop_assert_eq!(DELEGATION_STATES.len(), 5);

        let assignee = Assignee::role(&role_name);
        prop_assert_eq!(assignee.acting_role(), role_name.as_str());

        let td = TaskDelegation::new(world_id);
        prop_assert!(td.events().is_empty());
        prop_assert!(td.assignment(&board_name, item_id).is_none());
    }
}
