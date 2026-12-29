//! Cross-module property-based tests coupling `roc_cap_req` and `lease_policy::bridges`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-25T23:06:28Z
//! - Timestamp (America/Chicago): 2026-12-25T17:06:28-06:00
//! - Seed: `Gemini|2026-12-25T23:06:28Z|2026-12-25T17:06:28-06:00`
//! - Refs #4403, Refs #25105

use id_caps::agent_delegation::{AgentId, Delegation, RoleBinding};
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapRequirementsDoc};
use id_caps::cap_profile::CapName;
use id_caps::lease_policy::{
    AGENT_DELEGATION_LEASE_SCOPE_DOMAIN, LeasePolicyError, OwnershipScope,
    SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN, agent_delegation_scope_digest,
};
use id_caps::roc_cap_req::{
    compose_capability_declarations, generate_cap_req, generate_cap_result, request_tag_name,
    result_tag_name,
};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PurityLevel};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_purity() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn arb_scope_bits() -> impl Strategy<Value = WorldScopes> {
    prop_oneof![
        Just(WorldScopes::JOIN),
        Just(WorldScopes::CHAT),
        Just(WorldScopes::INPUT),
        Just(WorldScopes::JOIN.union(WorldScopes::CHAT)),
    ]
}

proptest! {
    /// Empty requirements omit declarations strictly under `L1Pure` and fail
    /// closed under every higher purity level.
    #[test]
    fn empty_requirements_pure_omission_and_impure_rejection(purity in arb_purity()) {
        let empty = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(Vec::new()),
            optional: Vec::new(),
        };

        let composed = compose_capability_declarations(&empty, purity);
        let req_only = generate_cap_req(&empty, purity);
        let res_only = generate_cap_result(&empty, purity);

        if purity == PurityLevel::L1Pure {
            prop_assert!(matches!(composed, Ok(None)));
            prop_assert_eq!(req_only.ok(), Some(String::new()));
            prop_assert_eq!(res_only.ok(), Some(String::new()));
        } else {
            prop_assert!(composed.is_err());
            prop_assert!(req_only.is_err());
            prop_assert!(res_only.is_err());
        }
    }

    /// `request_tag_name` (`Req<HEX>`) and `result_tag_name` (`Got<HEX>`) are
    /// deterministic, distinct, and share the exact same encoded hex suffix
    /// for every production catalog capability.
    #[test]
    fn roc_tag_names_are_distinct_and_share_hex_suffix(
        idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
    ) {
        let entry = &PRODUCTION_CATALOG_ENTRIES[idx];
        if let Ok(cap) = CapName::parse(entry.name) {
            let req = request_tag_name(cap);
            let res = result_tag_name(cap);
            prop_assert!(req.starts_with("Req"));
            prop_assert!(res.starts_with("Got"));
            prop_assert_ne!(&req, &res);
            prop_assert_eq!(&req[3..], &res[3..]);
            prop_assert!(!req[3..].is_empty());
        }
    }

    /// `agent_delegation_scope_digest` is deterministic, sensitive to world
    /// and expiry changes, and domain-separated from session agreement scopes;
    /// local ownership scopes always fail closed on `require_lease_domain`.
    #[test]
    fn agent_delegation_scope_digest_and_local_ownership_invariants(
        agent_bytes in any::<[u8; 32]>(),
        owner_bytes in any::<[u8; 32]>(),
        world_a in "[a-z][a-z0-9-]{1,12}",
        world_b in "[a-z][a-z0-9-]{1,12}",
        issued_at in 1_000u64..=1_000_000u64,
        ttl in 60u64..=86_400u64,
        scopes in arb_scope_bits(),
    ) {
        prop_assert_ne!(
            AGENT_DELEGATION_LEASE_SCOPE_DOMAIN,
            SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN,
        );

        let local_owner_err = OwnershipScope::LocalOwner.require_lease_domain();
        prop_assert_eq!(
            local_owner_err,
            Err(LeasePolicyError::LocalOwnershipCannotExpire {
                scope: OwnershipScope::LocalOwner,
            })
        );
        let local_petname_err = OwnershipScope::LocalPetname.require_lease_domain();
        prop_assert_eq!(
            local_petname_err,
            Err(LeasePolicyError::LocalOwnershipCannotExpire {
                scope: OwnershipScope::LocalPetname,
            })
        );

        let binding_a = RoleBinding {
            world: world_a.clone(),
            role: "visitor".to_owned(),
            agent: AgentId(agent_bytes),
            owner: owner_bytes,
            ceiling: scopes,
            signature: [0u8; 64],
        };
        let delegation_a = Delegation {
            issuer: owner_bytes,
            agent: AgentId(agent_bytes),
            world: world_a.clone(),
            role: "visitor".to_owned(),
            scopes,
            issued_at,
            expires_at: issued_at + ttl,
            depth: 1,
            signature: [0u8; 64],
        };

        let d1 = agent_delegation_scope_digest(&binding_a, &delegation_a);
        let d2 = agent_delegation_scope_digest(&binding_a, &delegation_a);
        prop_assert_eq!(d1, d2);

        let mut delegation_later = delegation_a.clone();
        delegation_later.expires_at = issued_at + ttl + 1;
        let d_later = agent_delegation_scope_digest(&binding_a, &delegation_later);
        prop_assert_ne!(d1, d_later);

        if world_a != world_b {
            let mut binding_b = binding_a;
            binding_b.world = world_b;
            let d_world = agent_delegation_scope_digest(&binding_b, &delegation_a);
            prop_assert_ne!(d1, d_world);
        }
    }
}
