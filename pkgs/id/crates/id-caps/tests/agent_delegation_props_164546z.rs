//! Property-based tests for `id_caps::agent_delegation` role bindings,
//! UCAN-style attenuated delegations, offline join verification, audit events,
//! and hosted-edge scope authorization (Refs #20785, #4403).

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join, verify_join_audited,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    let byte = if seed == 0 { 1 } else { seed };
    SigningKey::from_bytes(&[byte; 32])
}

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,14}"
}

fn arb_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits()).prop_filter_map(
        "valid recognized WorldScopes bitmask",
        WorldScopes::from_bits,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn role_lifetime_bounds_and_world_membership(
        role_name in arb_id(),
        world in arb_id(),
        other_world in arb_id(),
        ceiling in arb_scopes(),
        lifetime in 0u64..20_000u64,
    ) {
        let res = Role::new(role_name, ceiling, vec![world.clone()], lifetime);
        if (MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&lifetime) {
            let role = res.map_err(|e| TestCaseError::fail(format!("expected Ok: {e:?}")))?;
            prop_assert!(role.applies_to(&world));
            prop_assert_eq!(role.applies_to(&other_world), other_world == world);
        } else {
            prop_assert_eq!(res, Err(DelegationRefusal::LifetimeOutOfBounds));
        }
    }

    #[test]
    fn delegation_issue_renew_verify_join_and_audit_boundaries(
        world in arb_id(),
        role_name in arb_id(),
        ceiling in arb_scopes(),
        requested in arb_scopes(),
        now in 1_000u64..10_000_000u64,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        owner_seed in 1u8..120u8,
        agent_seed in 121u8..250u8,
        flip_idx in 0usize..64usize,
    ) {
        let owner = key_from_seed(owner_seed);
        let non_owner = key_from_seed(owner_seed.wrapping_add(1).max(1));
        let agent = AgentId::from_verifying_key(&key_from_seed(agent_seed).verifying_key());
        let role = Role::new(role_name.clone(), ceiling, vec![world.clone()], lifetime)
            .map_err(|e| TestCaseError::fail(format!("role: {e:?}")))?;
        let binding = RoleBinding::bind(&owner, &world, &role, agent)
            .map_err(|e| TestCaseError::fail(format!("bind: {e:?}")))?;
        prop_assert!(binding.verify_signature().is_ok());

        // Binding signature tamper fails closed.
        let mut bad_binding = binding.clone();
        bad_binding.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            bad_binding.verify_signature(),
            Err(DelegationRefusal::BadBindingSignature)
        );

        // Issuance checks ceiling attenuation.
        let issued = Delegation::issue(&owner, &binding, requested, now, lifetime);
        if !ceiling.implied().contains(requested) {
            prop_assert_eq!(issued, Err(DelegationRefusal::WidenedBeyondCeiling));
            return Ok(());
        }
        let delegation = issued.map_err(|e| TestCaseError::fail(format!("issue: {e:?}")))?;
        prop_assert_eq!(delegation.depth, DELEGATION_DEPTH);
        prop_assert_eq!(delegation.proof_ref().len(), 64);

        // Non-owner cannot issue or renew.
        if owner.verifying_key() != non_owner.verifying_key() {
            prop_assert_eq!(
                Delegation::issue(&non_owner, &binding, requested, now, lifetime),
                Err(DelegationRefusal::NotOwner)
            );
            prop_assert_eq!(
                delegation.renew(&binding, &non_owner, now + 10, lifetime),
                Err(DelegationRefusal::NotOwner)
            );
        }

        // Valid strictly before expires_at; refused at exact expires_at.
        let (ok_res, ok_ev) = verify_join_audited(&binding, Some(&delegation), &world, now);
        let grant = ok_res.map_err(|e| TestCaseError::fail(format!("verify_join: {e:?}")))?;
        prop_assert_eq!(grant.scopes, requested);
        prop_assert_eq!(ok_ev.outcome, "granted");
        prop_assert_eq!(ok_ev.proof_ref, Some(delegation.proof_ref()));

        let (exp_res, exp_ev) =
            verify_join_audited(&binding, Some(&delegation), &world, delegation.expires_at);
        prop_assert_eq!(exp_res, Err(DelegationRefusal::Expired));
        prop_assert_eq!(exp_ev.outcome, "refused:expired");

        // Missing delegation fails closed.
        prop_assert_eq!(
            verify_join(&binding, None, &world, now),
            Err(DelegationRefusal::NoDelegation)
        );

        // Depth != 1 is refused as Redelegated.
        let mut redep = delegation.clone();
        redep.depth = 2;
        prop_assert_eq!(
            verify_join(&binding, Some(&redep), &world, now),
            Err(DelegationRefusal::Redelegated)
        );

        // Owner renewal extends expiry cleanly.
        let renewed = delegation
            .renew(&binding, &owner, now + 60, lifetime)
            .map_err(|e| TestCaseError::fail(format!("renew: {e:?}")))?;
        prop_assert!(verify_join(&binding, Some(&renewed), &world, delegation.expires_at).is_ok());
    }

    #[test]
    fn edge_scopes_parse_and_authorize_edge_isolation(
        world in arb_id(),
        role_name in arb_id(),
        other_world in arb_id(),
        now in 1_000u64..1_000_000u64,
    ) {
        let scope_str = format!("world:{world} role:{role_name}");
        let parsed = EdgeScopes::parse(&scope_str)
            .map_err(|e| TestCaseError::fail(format!("parse: {e:?}")))?;
        prop_assert_eq!(&parsed.world, &world);
        prop_assert_eq!(&parsed.role, &role_name);

        // Order-independent parsing.
        let rev = EdgeScopes::parse(&format!("role:{role_name} world:{world}"))
            .map_err(|e| TestCaseError::fail(format!("parse rev: {e:?}")))?;
        prop_assert_eq!(&rev, &parsed);

        // Missing or unknown scope tokens fail closed.
        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world}")),
            Err(DelegationRefusal::BadEdgeScopes)
        );
        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world} role:{role_name} extra:1")),
            Err(DelegationRefusal::BadEdgeScopes)
        );

        // Valid transport token with no binding grants nothing.
        prop_assert_eq!(
            authorize_edge(&parsed, None, None, now),
            Err(DelegationRefusal::NoRoleBinding)
        );

        let owner = key_from_seed(55);
        let agent = AgentId::from_verifying_key(&key_from_seed(56).verifying_key());
        let role = Role::new(
            role_name.clone(),
            WorldScopes::GUEST,
            vec![world.clone()],
            MIN_LIFETIME_SECS,
        )
        .map_err(|e| TestCaseError::fail(format!("role: {e:?}")))?;
        let binding = RoleBinding::bind(&owner, &world, &role, agent)
            .map_err(|e| TestCaseError::fail(format!("bind: {e:?}")))?;
        let delegation =
            Delegation::issue(&owner, &binding, WorldScopes::JOIN, now, MIN_LIFETIME_SECS)
                .map_err(|e| TestCaseError::fail(format!("issue: {e:?}")))?;

        prop_assert!(authorize_edge(&parsed, Some(&binding), Some(&delegation), now).is_ok());

        if other_world != world {
            let mismatched = EdgeScopes {
                world: other_world,
                role: role_name,
            };
            prop_assert_eq!(
                authorize_edge(&mismatched, Some(&binding), Some(&delegation), now),
                Err(DelegationRefusal::BadEdgeScopes)
            );
        }
    }
}
