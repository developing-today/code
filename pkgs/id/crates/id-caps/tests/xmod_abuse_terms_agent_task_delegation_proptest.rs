//! Cross-module property-based tests spanning `abuse_terms`,
//! `agent_delegation`, and `task_delegation`.
//!
//! Producer batch: `id-caps-audit-20261222-190807z` (Rank #1).
//! Covers rate-term validation & abuse-policy derivation, Ed25519 role-binding
//! & delegation attenuation/renewal/proof-ref invariants, and task-delegation
//! board definitions & assignee invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, Delegation, DelegationRefusal, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS,
    Role, RoleBinding,
};
use id_caps::task_delegation::{Assignee, DELEGATION_STATES, TaskDelegation, delegation_board};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const T0: u64 = 1_800_000_000;

proptest! {
    /// `RateTerms::validate` succeeds iff `1 <= window_secs <= MAX_WINDOW_SECS`,
    /// `window_secs <= burst <= MAX_BURST`, and `AbuseTerms::chat_policy`
    /// mirrors the derived `bucket_limits()` identically for authorized and
    /// pre-authorization traffic.
    #[test]
    fn abuse_terms_validation_and_bucket_limits_boundary(
        burst in 0_u32..=12_000_u32,
        window_secs in 0_u32..=4_000_u32,
    ) {
        let rate = RateTerms::new(burst, window_secs);
        let terms = AbuseTerms { chat: rate };
        let valid = burst >= 1
            && window_secs >= 1
            && burst <= MAX_BURST
            && window_secs <= MAX_WINDOW_SECS
            && burst >= window_secs;

        prop_assert_eq!(rate.validate().is_ok(), valid);
        prop_assert_eq!(terms.validate().is_ok(), valid);

        let limits = rate.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);
        if valid {
            prop_assert!(limits.frames_per_sec >= 1);
            prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window_secs));
        }

        let policy = terms.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }

    /// `Role::new` enforces `[MIN_LIFETIME_SECS, MAX_LIFETIME_SECS]`,
    /// `RoleBinding::bind` rejects worlds outside the role's world list and
    /// verifies signatures deterministically, and `Delegation::issue` + `renew`
    /// enforce owner identity, ceiling attenuation, and depth = `DELEGATION_DEPTH`.
    #[test]
    fn agent_delegation_binding_issue_and_renewal_invariants(
        owner_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        agent_seed in any::<[u8; 32]>(),
        lifetime in 0_u64..=20_000_u64,
        world in "[a-z]{3,12}",
        other_world in "[a-z]{3,12}",
    ) {
        prop_assume!(owner_seed != other_seed);
        prop_assume!(world != other_world);

        let owner_key = SigningKey::from_bytes(&owner_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        prop_assert_eq!(agent_id.to_hex().len(), 64);
        prop_assert_eq!(agent_id.verifying_key(), Ok(agent_key.verifying_key()));

        let in_bounds = (MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&lifetime);
        let role_res = Role::new("worker", WorldScopes::GUEST, vec![world.clone()], lifetime);
        if !in_bounds {
            prop_assert_eq!(role_res, Err(DelegationRefusal::LifetimeOutOfBounds));
            return Ok(());
        }
        let role = role_res.map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert!(role.applies_to(&world));
        prop_assert!(!role.applies_to(&other_world));

        // Binding to a non-listed world fails with RoleNotInWorld.
        prop_assert_eq!(
            RoleBinding::bind(&owner_key, &other_world, &role, agent_id),
            Err(DelegationRefusal::RoleNotInWorld)
        );

        let binding = RoleBinding::bind(&owner_key, &world, &role, agent_id).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(binding.verify_signature(), Ok(()));

        // Issuing with a non-owner key fails with NotOwner.
        prop_assert_eq!(
            Delegation::issue(&other_key, &binding, WorldScopes::GUEST, T0, lifetime),
            Err(DelegationRefusal::NotOwner)
        );

        // Issuing with valid owner & ceiling succeeds and produces a 64-char hex proof_ref.
        let del = Delegation::issue(&owner_key, &binding, WorldScopes::GUEST, T0, lifetime).map_err(|e| TestCaseError::fail(format!("{e:?}")))?;
        prop_assert_eq!(del.depth, DELEGATION_DEPTH);
        prop_assert_eq!(del.expires_at, T0.saturating_add(lifetime));
        prop_assert_eq!(del.proof_ref().len(), 64);

        // Non-owner renewal is rejected; owner renewal advances issued_at/expires_at.
        prop_assert_eq!(
            del.renew(&binding, &other_key, T0 + 10, lifetime),
            Err(DelegationRefusal::NotOwner)
        );
        let renewed = del
            .renew(&binding, &owner_key, T0 + 10, lifetime)
            .map_err(|e| TestCaseError::fail(format!("owner renewal must succeed: {e:?}")))?;
        prop_assert_eq!(renewed.issued_at, T0 + 10);
        prop_assert_eq!(renewed.expires_at, (T0 + 10).saturating_add(lifetime));
        prop_assert_ne!(del.proof_ref(), renewed.proof_ref());
    }

    /// `delegation_board` always carries the canonical 5 `DELEGATION_STATES`,
    /// closes only on `"done"`, grants reviewer permissions, and `Assignee`
    /// preserves `acting_role()` across both `Role` and `Agent` variants.
    #[test]
    fn task_delegation_board_and_assignee_invariants(
        board_name in "[a-z][a-z0-9_-]{1,16}",
        role_name in "[a-z][a-z0-9_-]{1,16}",
        agent_bytes in any::<[u8; 32]>(),
    ) {
        let board = delegation_board(&board_name);
        prop_assert_eq!(board.name, board_name);
        prop_assert_eq!(
            board.states,
            DELEGATION_STATES.map(str::to_owned).to_vec()
        );
        prop_assert_eq!(board.closing_states, vec!["done".to_owned()]);
        prop_assert!(board.roles.contains_key("reviewer"));

        let by_role = Assignee::role(&role_name);
        prop_assert_eq!(by_role.acting_role(), role_name.as_str());

        let by_agent = Assignee::Agent {
            agent: AgentId(agent_bytes).to_hex(),
            role: role_name.clone(),
        };
        prop_assert_eq!(by_agent.acting_role(), role_name.as_str());

        let td = TaskDelegation::new("studio");
        prop_assert!(td.events().is_empty());
        prop_assert!(td.assignment("tasks", 1).is_none());
    }
}
