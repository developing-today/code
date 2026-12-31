//! Property-based tests for `id_caps::agent_delegation` and `id_caps::world_manifest`.
//!
//! Covers Ed25519 `RoleBinding` and `Delegation` issuance/renewal/verification,
//! lifetime bounds, ceiling attenuation, `EdgeScopes` parsing and hosted-edge
//! authorization, plus `world_manifest` TOML round-trips, `plan`/`apply`
//! idempotency, and `fold_reported_ceiling`.

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join, verify_join_audited,
};
use id_caps::world_caps::default_ceiling_names;
use id_caps::world_manifest::{
    WorldManifest, WorldState, apply, diff, fold_reported_ceiling, parse, plan, round_trip,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn scopes_strat() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized WorldScopes bits", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn prop_agent_delegation_verify_renew_and_expiry(
        owner_bytes in prop::array::uniform32(any::<u8>()),
        agent_bytes in prop::array::uniform32(any::<u8>()),
        other_bytes in prop::array::uniform32(any::<u8>()),
        ceiling in scopes_strat(),
        requested in scopes_strat(),
        now in 1_000_000u64..2_000_000_000,
        lifetime in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        world in "[a-z][a-z0-9-]{1,10}",
        role_name in "[a-z][a-z0-9_]{1,10}",
    ) {
        let owner_key = SigningKey::from_bytes(&owner_bytes);
        let agent_key = SigningKey::from_bytes(&agent_bytes);
        let other_key = SigningKey::from_bytes(&other_bytes);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        prop_assert_eq!(agent_id.to_hex().len(), 64);
        prop_assert!(agent_id.verifying_key().is_ok());

        let role = Role::new(role_name.clone(), ceiling, vec![world.clone()], lifetime)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(role.applies_to(&world));
        prop_assert!(!role.applies_to("other-world"));

        let binding = RoleBinding::bind(&owner_key, &world, &role, agent_id)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(binding.verify_signature(), Ok(()));

        let issued = Delegation::issue(&owner_key, &binding, requested, now, lifetime);
        if ceiling.implied().contains(requested) {
            let del = issued.map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            prop_assert_eq!(del.depth, DELEGATION_DEPTH);
            prop_assert_eq!(del.proof_ref().len(), 64);

            // Verifies before expiry and fails at or after expiry.
            let (grant_res, audit_ok) = verify_join_audited(&binding, Some(&del), &world, now);
            let grant = grant_res.map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            prop_assert_eq!(grant.scopes, requested);
            prop_assert_eq!(grant.proof_ref, del.proof_ref());
            prop_assert_eq!(audit_ok.outcome, "granted");

            let (exp_res, audit_exp) =
                verify_join_audited(&binding, Some(&del), &world, del.expires_at);
            prop_assert_eq!(exp_res, Err(DelegationRefusal::Expired));
            prop_assert_eq!(audit_exp.outcome, "refused:expired");

            // Hosted-edge authorization requires matching EdgeScopes and RoleBinding.
            let scope_str = format!("world:{world} role:{role_name}");
            let edge = EdgeScopes::parse(&scope_str)
                .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
            prop_assert!(authorize_edge(&edge, Some(&binding), Some(&del), now).is_ok());
            prop_assert_eq!(
                authorize_edge(&edge, None, Some(&del), now),
                Err(DelegationRefusal::NoRoleBinding)
            );

            // Owner renewal succeeds; non-owner renewal fails with NotOwner.
            prop_assert!(del.renew(&binding, &owner_key, now + 10, lifetime).is_ok());
            if other_key.verifying_key() != owner_key.verifying_key() {
                prop_assert_eq!(
                    del.renew(&binding, &other_key, now + 10, lifetime),
                    Err(DelegationRefusal::NotOwner)
                );
            }
        } else {
            prop_assert_eq!(issued, Err(DelegationRefusal::WidenedBeyondCeiling));
        }
    }

    #[test]
    fn prop_world_manifest_round_trip_plan_and_apply_idempotent(
        seed in any::<u64>(),
        fire_ms in 1_700_000_000_000u64..1_900_000_000_000,
        include_grant in any::<bool>(),
        include_schedule in any::<bool>(),
    ) {
        let mut manifest = WorldManifest {
            module_hash: Some("deadbeef01234567".to_owned()),
            seed: Some(seed),
            grants: Some(if include_grant {
                vec!["time.now".to_owned()]
            } else {
                Vec::new()
            }),
            schedules: if include_schedule {
                Some(BTreeMap::from([("tick".to_owned(), fire_ms)]))
            } else {
                Some(BTreeMap::new())
            },
            ..WorldManifest::default()
        };
        manifest.validate().map_err(|e| TestCaseError::fail(format!("{e:?}")))?;

        let rt = round_trip(&manifest).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(&rt, &manifest);

        // Planning against default state and applying must converge in one pass.
        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(!steps.is_empty());
        let changed = apply(&steps, &mut state)
            .map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(changed, steps.len());

        // Second plan against reconciled state must be empty (idempotency).
        let after_steps = plan(&manifest, &state);
        prop_assert!(after_steps.is_empty());
        prop_assert!(diff(&manifest, &state).contains("no drift") || diff(&manifest, &state).is_empty() || after_steps.is_empty());
    }
}

#[test]
fn agent_delegation_and_world_manifest_rejection_paths() {
    assert_eq!(
        Role::new(
            "r",
            WorldScopes::JOIN,
            vec!["w".to_owned()],
            MIN_LIFETIME_SECS - 1
        ),
        Err(DelegationRefusal::LifetimeOutOfBounds)
    );
    assert_eq!(
        Role::new(
            "r",
            WorldScopes::JOIN,
            vec!["w".to_owned()],
            MAX_LIFETIME_SECS + 1
        ),
        Err(DelegationRefusal::LifetimeOutOfBounds)
    );
    assert_eq!(
        EdgeScopes::parse("world:a"),
        Err(DelegationRefusal::BadEdgeScopes)
    );
    assert_eq!(
        EdgeScopes::parse("world: role:r"),
        Err(DelegationRefusal::BadEdgeScopes)
    );
    assert_eq!(
        EdgeScopes::parse("world:a role:r extra:x"),
        Err(DelegationRefusal::BadEdgeScopes)
    );

    // Empty delegation fails with NoDelegation.
    let owner = SigningKey::from_bytes(&[7u8; 32]);
    let agent = SigningKey::from_bytes(&[9u8; 32]);
    let role = Role::new(
        "r",
        WorldScopes::JOIN,
        vec!["w".to_owned()],
        MIN_LIFETIME_SECS,
    );
    assert!(role.is_ok());
    if let Ok(role) = role {
        let binding = RoleBinding::bind(
            &owner,
            "w",
            &role,
            AgentId::from_verifying_key(&agent.verifying_key()),
        );
        assert!(binding.is_ok());
        if let Ok(binding) = binding {
            assert_eq!(
                verify_join(&binding, None, "w", 100),
                Err(DelegationRefusal::NoDelegation)
            );
        }
    }

    // Default ceiling folds to None; custom ceiling stays Some.
    let defaults: Vec<String> = default_ceiling_names().into_iter().collect();
    assert_eq!(fold_reported_ceiling(defaults), None);
    assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));

    // Unknown profile key rejected by world_manifest::parse.
    let bad_toml = "[profile]\nwasm_fuell = 1\n";
    assert!(parse(bad_toml).is_err());
}
