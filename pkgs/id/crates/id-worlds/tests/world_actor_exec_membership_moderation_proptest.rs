//! Property-based integration tests for `world::actor::execution::membership`
//! and `world::actor::execution::moderation` through the public `WorldHandle`
//! actor API (Refs #20785).
//!
//! Verifies:
//! - Trusted governance bootstrap admin-only gating, attenuation-only delegation,
//!   self-delegation rejection, and duplicate-grant rejection.
//! - Account expulsion/admission governance authority enforcement, unknown-account
//!   expel rejection, and non-expelled admit idempotency.
//! - World isolation, cross-world write forcing, and admin-forced clearing
//!   invariants across `WorldHandle::set_isolation`, `set_cross_world_write`,
//!   `force_cross_world_write`, and `policy`.
//! - File scope truth-table parity (`WorldPolicy::file_allowed`), capability
//!   ceiling persistence, `set_http_fetch_sources` idempotency, and
//!   `set_install_policy` rejection without an installed bundle.

use id_caps::governance::GovernanceScopes;
use id_worlds::world::{
    Authority, FileMode, FileScope, InstallPolicy, Isolation, WorldCore, WorldHandle, WorldLimits,
    WorldScopes,
};
use proptest::prelude::*;

fn build_runtime() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))
}

fn spawn_world(name: &str) -> Result<WorldHandle, TestCaseError> {
    let core = WorldCore::new(name, WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
    Ok(WorldHandle::spawn(core))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn trusted_bootstrap_and_delegate_governance_enforce_admin_and_attenuation_via_handle(
        signed_key in "[0-9a-f]{8,32}",
        root_raw in any::<u16>(),
        child_raw in any::<u16>(),
    ) {
        let mask = GovernanceScopes::all_recognized().bits();
        let root_scopes = GovernanceScopes::from_bits(root_raw & mask)
            .ok_or_else(|| TestCaseError::fail("masked root governance bits must be valid"))?;
        let child_scopes = GovernanceScopes::from_bits(child_raw & mask)
            .ok_or_else(|| TestCaseError::fail("masked child governance bits must be valid"))?;

        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let world = spawn_world("gov-handle-world")?;
            let (root_part, root_token) = world
                .issue("root-gov", WorldScopes::GUEST)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue root failed: {err}")))?;
            let (target_part, target_token) = world
                .issue("target-gov", WorldScopes::GUEST)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue target failed: {err}")))?;

            // Signed authority can never perform trusted governance bootstrap.
            let bad_boot = world
                .trusted_bootstrap_governance(
                    Authority::Signed(signed_key),
                    root_token.clone(),
                    root_scopes,
                )
                .await;
            prop_assert!(bad_boot.is_err());

            // Process admin bootstrap succeeds and returns root's participant id.
            let booted = world
                .trusted_bootstrap_governance(Authority::Admin, root_token.clone(), root_scopes)
                .await
                .map_err(|err| TestCaseError::fail(format!("admin bootstrap failed: {err}")))?;
            prop_assert_eq!(booted, root_part.id);

            // Self-delegation must always fail regardless of scope bits.
            let self_del = world
                .delegate_governance(root_token.clone(), root_token.clone(), child_scopes)
                .await;
            prop_assert!(self_del.is_err());

            // Delegation to target succeeds iff root_scopes can attenuate to child_scopes.
            let delegated = world
                .delegate_governance(root_token.clone(), target_token.clone(), child_scopes)
                .await;
            if root_scopes.attenuate(child_scopes).is_some() {
                let target_id = delegated.map_err(|err| {
                    TestCaseError::fail(format!("expected attenuating delegation to succeed: {err}"))
                })?;
                prop_assert_eq!(target_id, target_part.id);

                // Duplicate governance assignment to the same participant must fail.
                let dup = world
                    .delegate_governance(root_token, target_token, child_scopes)
                    .await;
                prop_assert!(dup.is_err());
            } else {
                prop_assert!(delegated.is_err());
            }
            Ok(())
        });
        outcome?;
    }

    #[test]
    fn expel_and_admit_enforce_authority_unknown_rejection_and_idempotent_noop(
        subject in "[a-z][a-z0-9_-]{0,15}",
        unregistered_key in "[0-9a-f]{16,32}",
    ) {
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let world = spawn_world("membership-handle-world")?;

            // Unregistered signed keys lack EXPEL and ADMIT governance scopes.
            prop_assert!(
                world
                    .expel(Authority::Signed(unregistered_key.clone()), subject.clone())
                    .await
                    .is_err()
            );
            prop_assert!(
                world
                    .admit(Authority::Signed(unregistered_key), subject.clone())
                    .await
                    .is_err()
            );

            // Admin cannot expel an unknown directory account.
            prop_assert!(world.expel(Authority::Admin, subject.clone()).await.is_err());

            // Admin admit of a non-expelled subject is a no-op returning Ok(false).
            let admitted = world
                .admit(Authority::Admin, subject)
                .await
                .map_err(|err| TestCaseError::fail(format!("admit failed: {err}")))?;
            prop_assert!(!admitted);
            Ok(())
        });
        outcome?;
    }

    #[test]
    fn isolation_cross_world_write_and_force_invariants_via_handle(
        unregistered_key in "[0-9a-f]{16,32}",
        start_isolated in any::<bool>(),
        initial_cross_write in any::<bool>(),
    ) {
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let world = spawn_world("moderation-policy-world")?;

            // Unregistered signed keys are forbidden from all moderation mutations.
            let signed = Authority::Signed(unregistered_key);
            prop_assert!(world.set_isolation(signed.clone(), Isolation::Isolated).await.is_err());
            prop_assert!(world.set_cross_world_write(signed.clone(), true).await.is_err());
            prop_assert!(world.force_cross_world_write(signed.clone()).await.is_err());
            prop_assert!(
                world
                    .set_file_scope(signed, FileScope::Unrestricted, Some(true))
                    .await
                    .is_err()
            );

            let iso = if start_isolated {
                Isolation::Isolated
            } else {
                Isolation::Unisolated
            };
            let set_iso = world
                .set_isolation(Authority::Admin, iso)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_isolation failed: {err}")))?;
            prop_assert_eq!(set_iso, iso);

            let pol = world
                .set_cross_world_write(Authority::Admin, initial_cross_write)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_cross_world_write failed: {err}")))?;
            prop_assert_eq!(pol.isolation, iso);
            prop_assert_eq!(pol.cross_world_write, initial_cross_write);
            prop_assert!(!pol.cross_world_forced);

            let forced = world.force_cross_world_write(Authority::Admin).await;
            if start_isolated {
                // An isolated world cannot be forced to accept cross-world writes.
                prop_assert!(forced.is_err());
            } else {
                let forced_pol = forced.map_err(|err| {
                    TestCaseError::fail(format!("expected force_cross_world_write to succeed: {err}"))
                })?;
                prop_assert!(forced_pol.cross_world_write);
                prop_assert!(forced_pol.cross_world_forced);

                // Admin turning cross-world writes off clears cross_world_forced too.
                let cleared = world
                    .set_cross_world_write(Authority::Admin, false)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("clear cross_world_write failed: {err}")))?;
                prop_assert!(!cleared.cross_world_write);
                prop_assert!(!cleared.cross_world_forced);
            }
            Ok(())
        });
        outcome?;
    }

    #[test]
    fn file_scope_caps_ceiling_http_sources_and_install_policy_invariants(
        isolated in any::<bool>(),
        unrestricted in any::<bool>(),
        write_override in prop::option::of(any::<bool>()),
        inside_root in any::<bool>(),
        track_policy in any::<bool>(),
    ) {
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let world = spawn_world("moderation-scope-world")?;

            let iso = if isolated {
                Isolation::Isolated
            } else {
                Isolation::Unisolated
            };
            world
                .set_isolation(Authority::Admin, iso)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_isolation failed: {err}")))?;

            let scope = if unrestricted {
                FileScope::Unrestricted
            } else {
                FileScope::Confined
            };
            let policy = world
                .set_file_scope(Authority::Admin, scope, write_override)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_file_scope failed: {err}")))?;
            prop_assert_eq!(policy.file_scope, scope);
            prop_assert_eq!(policy.file_write_override, write_override.unwrap_or(false));

            // Verify file_allowed matches the isolation + scope + override truth table.
            let expected_in_scope = unrestricted || inside_root;
            let expected_writable = !isolated || policy.file_write_override;
            prop_assert_eq!(policy.file_allowed(FileMode::Read, inside_root), expected_in_scope);
            prop_assert_eq!(
                policy.file_allowed(FileMode::Write, inside_root),
                expected_in_scope && expected_writable
            );

            // Empty capability ceiling is always accepted and persisted.
            let report = world
                .set_caps_ceiling(Vec::new())
                .await
                .map_err(|err| TestCaseError::fail(format!("set_caps_ceiling failed: {err}")))?;
            let queried = world
                .caps_report()
                .await
                .map_err(|err| TestCaseError::fail(format!("caps_report failed: {err}")))?;
            prop_assert_eq!(report.ceiling, queried.ceiling);

            // set_http_fetch_sources(None) when already None is a no-op returning Ok(false).
            let changed = world
                .set_http_fetch_sources(None)
                .await
                .map_err(|err| TestCaseError::fail(format!("set_http_fetch_sources failed: {err}")))?;
            prop_assert!(!changed);

            // set_install_policy without an installed bundle must fail.
            let install_pol = if track_policy {
                InstallPolicy::Tracking
            } else {
                InstallPolicy::Pinned
            };
            prop_assert!(world.set_install_policy(install_pol).await.is_err());
            Ok(())
        });
        outcome?;
    }
}
