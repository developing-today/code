//! Property-based tests for `world/actor/execution/membership.rs` and
//! `world/actor/execution/moderation.rs` (`id-worlds` Wave 36 audit, Refs #20785).
//!
//! Exercises capability issuance, attenuation, cascading revocation and
//! idempotency, plus admin isolation, cross-world write, and file-scope
//! transitions under default crate features.

use id_worlds::world::{
    Authority, CapabilityBounds, FileScope, Isolation, WorldCore, WorldHandle, WorldLimits,
    WorldScopes,
};
use proptest::prelude::*;

fn display_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Issuing a capability, attenuating a child capability from it, and
    /// revoking the parent cascades revocation to the child and makes repeat
    /// revocation idempotent (`Ok(false)`).
    #[test]
    fn actor_membership_issue_attenuate_and_cascading_revoke(
        parent_name in display_name_strategy(),
        child_name in display_name_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("actor-member-mod", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn(core);

            // Delegation now requires the DELEGATE scope on the parent
            // capability (`WorldScopes::attenuate` returns None without it).
            let (parent, parent_cap) = handle
                .issue(
                    parent_name,
                    WorldScopes::JOIN
                        .union(WorldScopes::CHAT)
                        .union(WorldScopes::DELEGATE),
                )
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;
            let resolved_parent = handle
                .participant_id(parent_cap.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("parent lookup failed: {err}")))?;
            prop_assert_eq!(resolved_parent, parent.id);

            let (child, child_cap) = handle
                .attenuate(
                    parent_cap.clone(),
                    WorldScopes::JOIN,
                    CapabilityBounds::default(),
                    child_name,
                )
                .await
                .map_err(|err| TestCaseError::fail(format!("attenuate failed: {err}")))?;
            let resolved_child = handle
                .participant_id(child_cap.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("child lookup failed: {err}")))?;
            prop_assert_eq!(resolved_child, child.id);

            let first_revoke = handle
                .revoke(parent.id)
                .await
                .map_err(|err| TestCaseError::fail(format!("revoke failed: {err}")))?;
            prop_assert!(first_revoke);

            let repeat_revoke = handle
                .revoke(parent.id)
                .await
                .map_err(|err| TestCaseError::fail(format!("repeat revoke failed: {err}")))?;
            prop_assert!(!repeat_revoke);

            prop_assert!(handle.participant_id(parent_cap).await.is_err());
            prop_assert!(handle.participant_id(child_cap).await.is_err());
            Ok(())
        })?;
    }

    /// Admin isolation, cross-world write, and file-scope updates persist and
    /// round-trip through `WorldHandle::isolation()` and `WorldPolicy`.
    #[test]
    fn actor_moderation_policy_transitions_roundtrip(
        unisolated in any::<bool>(),
        cross_world in any::<bool>(),
        unrestricted_files in any::<bool>(),
        write_override in prop::option::of(any::<bool>()),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("actor-mod-policy", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn(core);

            let target_iso = if unisolated {
                Isolation::Unisolated
            } else {
                Isolation::Isolated
            };
            let applied_iso = handle
                .set_isolation(Authority::Admin, target_iso)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_isolation failed: {err}")))?;
            prop_assert_eq!(applied_iso, target_iso);
            let queried_iso = handle
                .isolation()
                .await
                .map_err(|err| TestCaseError::fail(format!("isolation query failed: {err}")))?;
            prop_assert_eq!(queried_iso, target_iso);

            let policy_cw = handle
                .set_cross_world_write(Authority::Admin, cross_world)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_cross_world_write failed: {err}")))?;
            prop_assert_eq!(policy_cw.cross_world_write, cross_world);

            let scope = if unrestricted_files {
                FileScope::Unrestricted
            } else {
                FileScope::Confined
            };
            let policy_fs = handle
                .set_file_scope(Authority::Admin, scope, write_override)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_file_scope failed: {err}")))?;
            prop_assert_eq!(policy_fs.file_scope, scope);
            if let Some(ov) = write_override {
                prop_assert_eq!(policy_fs.file_write_override, ov);
            }
            Ok(())
        })?;
    }

    /// Revoking any non-existent participant ID on a fresh world returns
    /// `Ok(false)` without mutating or crashing the actor.
    #[test]
    fn actor_membership_revoke_unknown_participant_is_noop(
        unknown_id in 100_u64..100_000,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        rt.block_on(async move {
            let core = WorldCore::new("actor-revoke-noop", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn(core);

            let revoked = handle
                .revoke(unknown_id)
                .await
                .map_err(|err| TestCaseError::fail(format!("revoke unknown failed: {err}")))?;
            prop_assert!(!revoked);
            Ok(())
        })?;
    }
}
