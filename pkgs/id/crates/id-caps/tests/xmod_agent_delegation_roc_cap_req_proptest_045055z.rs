//! Cross-module property-based tests for `agent_delegation` and `roc_cap_req`.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only generic name `Gemini`)
//! - Timestamp: 2026-12-26T04:50:55Z (UTC) / 2026-12-25T22:50:55-06:00 (America/Chicago)
//! - Seed: `Gemini|2026-12-26T04:50:55Z|2026-12-25T22:50:55-06:00`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, EdgeScopes,
    MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join,
    verify_join_audited,
};
use id_caps::cap_expr::{CapExpr, CapRequirementsDoc, ParamVal};
use id_caps::cap_profile::CapName;
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::PurityLevel;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn doc_from_caps(caps: &[&str]) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(caps.iter().map(|cap| CapExpr::atom(*cap)).collect()),
        optional: vec![],
    }
}

fn arb_non_pure_purity() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

proptest! {
    #[test]
    fn role_new_enforces_exact_lifetime_bounds(
        lifetime in any::<u64>(),
        world in "[a-z][a-z0-9-]{1,15}",
    ) {
        let res = Role::new("worker", WorldScopes::GUEST, vec![world.clone()], lifetime);
        let in_bounds = (MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&lifetime);
        if in_bounds {
            let role = res.unwrap();
            prop_assert!(role.applies_to(&world));
            prop_assert!(!role.applies_to("unrelated-world"));
        } else {
            prop_assert_eq!(res.unwrap_err(), DelegationRefusal::LifetimeOutOfBounds);
        }
    }

    #[test]
    fn delegation_chain_grants_before_expiry_and_refuses_at_or_after_expiry(
        owner_seed in any::<u8>(),
        agent_seed in any::<u8>(),
        now in 0u64..=10_000_000_000u64,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        delta in 0u64..=MAX_LIFETIME_SECS,
    ) {
        let owner = SigningKey::from_bytes(&[owner_seed; 32]);
        let agent = SigningKey::from_bytes(&[agent_seed; 32]);
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());
        prop_assert_eq!(agent_id.to_hex().len(), 64);
        prop_assert!(agent_id.verifying_key().is_ok());

        let role = Role::new(
            "archivist",
            WorldScopes::GUEST,
            vec!["atlas".to_owned()],
            lifetime,
        ).unwrap();
        let binding = RoleBinding::bind(&owner, "atlas", &role, agent_id).unwrap();
        prop_assert!(binding.verify_signature().is_ok());

        let scopes = WorldScopes::JOIN.union(WorldScopes::CHAT);
        let delegation = Delegation::issue(&owner, &binding, scopes, now, lifetime).unwrap();
        prop_assert_eq!(delegation.depth, DELEGATION_DEPTH);
        prop_assert_eq!(delegation.expires_at, now.saturating_add(lifetime));
        prop_assert_eq!(delegation.proof_ref().len(), 64);

        let check_before = now.saturating_add(delta % lifetime);
        let (ok_res, ok_event) = verify_join_audited(&binding, Some(&delegation), "atlas", check_before);
        let grant = ok_res.unwrap();
        prop_assert_eq!(grant.scopes, scopes);
        prop_assert_eq!(grant.proof_ref, delegation.proof_ref());
        prop_assert_eq!(ok_event.outcome, "granted");

        let check_after = delegation.expires_at.saturating_add(delta);
        let (err_res, err_event) = verify_join_audited(&binding, Some(&delegation), "atlas", check_after);
        prop_assert_eq!(err_res.unwrap_err(), DelegationRefusal::Expired);
        prop_assert_eq!(err_event.outcome, "refused:expired");
    }

    #[test]
    fn delegation_refuses_widening_wrong_owner_and_saturates_near_u64_max(
        owner_seed in 1u8..=200u8,
        other_seed in 201u8..=255u8,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
    ) {
        let owner = SigningKey::from_bytes(&[owner_seed; 32]);
        let other = SigningKey::from_bytes(&[other_seed; 32]);
        let agent = SigningKey::from_bytes(&[42u8; 32]);
        let role = Role::new(
            "reader",
            WorldScopes::JOIN,
            vec!["atlas".to_owned()],
            DEFAULT_LIFETIME_SECS,
        ).unwrap();
        let binding = RoleBinding::bind(
            &owner,
            "atlas",
            &role,
            AgentId::from_verifying_key(&agent.verifying_key()),
        ).unwrap();

        prop_assert_eq!(
            Delegation::issue(&other, &binding, WorldScopes::JOIN, 1_000, lifetime).unwrap_err(),
            DelegationRefusal::NotOwner
        );

        prop_assert_eq!(
            Delegation::issue(&owner, &binding, WorldScopes::MODERATOR, 1_000, lifetime).unwrap_err(),
            DelegationRefusal::WidenedBeyondCeiling
        );

        let saturated = Delegation::issue(&owner, &binding, WorldScopes::JOIN, u64::MAX, lifetime).unwrap();
        prop_assert_eq!(saturated.expires_at, u64::MAX);
        prop_assert_eq!(
            verify_join(&binding, Some(&saturated), "atlas", u64::MAX).unwrap_err(),
            DelegationRefusal::Expired
        );
    }

    #[test]
    fn edge_scopes_parse_and_authorize_edge_enforce_world_and_role(
        world in "[a-z][a-z0-9-]{1,12}",
        role_name in "[a-z][a-z0-9-]{1,12}",
        reversed in any::<bool>(),
    ) {
        let wire = if reversed {
            format!("role:{role_name} world:{world}")
        } else {
            format!("world:{world} role:{role_name}")
        };
        let edge = EdgeScopes::parse(&wire).unwrap();
        prop_assert_eq!(edge.world.as_str(), world.as_str());
        prop_assert_eq!(edge.role.as_str(), role_name.as_str());

        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world}")).unwrap_err(),
            DelegationRefusal::BadEdgeScopes
        );
        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world} role:{role_name} extra:1")).unwrap_err(),
            DelegationRefusal::BadEdgeScopes
        );

        let owner = SigningKey::from_bytes(&[7u8; 32]);
        let agent = SigningKey::from_bytes(&[9u8; 32]);
        let role = Role::new(
            role_name.clone(),
            WorldScopes::GUEST,
            vec![world.clone()],
            DEFAULT_LIFETIME_SECS,
        ).unwrap();
        let binding = RoleBinding::bind(
            &owner,
            &world,
            &role,
            AgentId::from_verifying_key(&agent.verifying_key()),
        ).unwrap();
        let del = Delegation::issue(&owner, &binding, WorldScopes::JOIN, 500, DEFAULT_LIFETIME_SECS).unwrap();

        prop_assert!(authorize_edge(&edge, Some(&binding), Some(&del), 600).is_ok());
        prop_assert_eq!(
            authorize_edge(&edge, None, Some(&del), 600).unwrap_err(),
            DelegationRefusal::NoRoleBinding
        );
    }

    #[test]
    fn roc_cap_req_empty_surface_respects_purity_boundary(
        non_pure in arb_non_pure_purity(),
    ) {
        let empty = doc_from_caps(&[]);
        prop_assert_eq!(generate_cap_req(&empty, PurityLevel::L1Pure).unwrap(), "");
        prop_assert_eq!(generate_cap_result(&empty, PurityLevel::L1Pure).unwrap(), "");
        prop_assert_eq!(
            compose_capability_declarations(&empty, PurityLevel::L1Pure).unwrap(),
            None
        );

        prop_assert!(generate_cap_req(&empty, non_pure).is_err());
        prop_assert!(generate_cap_result(&empty, non_pure).is_err());
        prop_assert!(compose_capability_declarations(&empty, non_pure).is_err());
    }

    #[test]
    fn roc_cap_req_tags_are_injective_and_order_independent(
        swap in any::<bool>(),
    ) {
        let cap_a = CapName::parse("time.now").unwrap();
        let cap_b = CapName::parse("random.u64").unwrap();
        prop_assert_ne!(request_tag_name(cap_a), request_tag_name(cap_b));
        prop_assert_ne!(result_tag_name(cap_a), result_tag_name(cap_b));
        prop_assert!(request_tag_name(cap_a).starts_with("Req"));
        prop_assert!(result_tag_name(cap_a).starts_with("Got"));

        let ordered = doc_from_caps(&["time.now", "random.u64"]);
        let perm = if swap {
            doc_from_caps(&["random.u64", "time.now"])
        } else {
            ordered.clone()
        };
        let dec_a = compose_capability_declarations(&ordered, PurityLevel::UnscopedImpure)
            .unwrap()
            .unwrap();
        let dec_b = compose_capability_declarations(&perm, PurityLevel::UnscopedImpure)
            .unwrap()
            .unwrap();
        prop_assert_eq!(&dec_a, &dec_b);
        prop_assert!(dec_a.has_request_tag(cap_a));
        prop_assert!(dec_a.has_request_tag(cap_b));
        prop_assert!(dec_a.has_result_tag(cap_a));
        prop_assert!(dec_a.has_result_tag(cap_b));

        let choice_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AnyOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
            optional: vec![],
        };
        prop_assert!(compose_capability_declarations(&choice_doc, PurityLevel::UnscopedImpure).is_err());

        let scoped_doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::Atom {
                cap: "time.now".to_owned(),
                params: BTreeMap::from([("scope".to_owned(), ParamVal::Str("local".to_owned()))]),
            },
            optional: vec![],
        };
        prop_assert!(generate_cap_req(&scoped_doc, PurityLevel::UnscopedImpure).is_err());
    }
}
