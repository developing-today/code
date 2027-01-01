//! Complementary property-based tests for `id_worlds::session_host`
//! exercising `SessionHost` trait calls on `WorldHub` (`Available` vs `Busy`
//! lease handling across arbitrary accounts, cursors, and pinned views) (Refs #20785).

use id_sync::host::{Availability, SessionHost};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn arb_account() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `SessionHost::read_artifacts` returns `Availability::Available` with an
    /// empty page on a fresh single-named `WorldHub` for arbitrary accounts and
    /// `after` cursors, and returns `Availability::Busy` when pinned to an
    /// unknown world whose lease cannot be acquired.
    #[test]
    fn read_artifacts_returns_available_on_live_hub_and_busy_on_unresolvable_pin(
        world_name in arb_world_name(),
        missing_suffix in "[a-z0-9]{1,8}",
        account in arb_account(),
        after in any::<u64>(),
    ) {
        let missing_world = format!("{world_name}-missing-{missing_suffix}");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;

        let outcome: Result<(), TestCaseError> = rt.block_on(async {
            let core = WorldCore::new(&world_name, WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn(core);
            let service = WorldService::new(handle, None);
            let hub = WorldHub::single_named(&world_name, service);

            let live_res = hub
                .read_artifacts(account.clone(), after)
                .await
                .map_err(|err| TestCaseError::fail(format!("live read_artifacts failed: {err}")))?;
            prop_assert!(
                matches!(live_res, Availability::Available(ref items) if items.is_empty()),
                "fresh hub must return Available(empty) for read_artifacts"
            );

            // Pinning to a world name that does not exist makes lease() fail -> Availability::Busy.
            let pinned_missing = hub.pinned_to(&missing_world);
            let busy_res = pinned_missing
                .read_artifacts(account, after)
                .await
                .map_err(|err| TestCaseError::fail(format!("pinned read_artifacts failed: {err}")))?;
            prop_assert!(
                matches!(busy_res, Availability::Busy),
                "unresolvable pinned hub must map lease failure to Availability::Busy"
            );

            if let Some(svc) = hub.open_service(&world_name) {
                let _ = svc.world().shutdown().await;
            }
            Ok(())
        });
        outcome?;
    }

    /// Repeated sequential `SessionHost::read_artifacts` calls on the same
    /// `WorldHub` release their lease cleanly on every call and return
    /// consistent empty pages across arbitrary `(account, after)` queries.
    #[test]
    fn repeated_read_artifacts_calls_do_not_exhaust_hub_leases(
        world_name in arb_world_name(),
        queries in prop::collection::vec((arb_account(), any::<u64>()), 1..=8),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;

        let outcome: Result<(), TestCaseError> = rt.block_on(async {
            let core = WorldCore::new(&world_name, WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let handle = WorldHandle::spawn(core);
            let service = WorldService::new(handle, None);
            let hub = WorldHub::single_named(&world_name, service);

            for (account, after) in queries {
                let res = hub
                    .read_artifacts(account, after)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("read_artifacts failed: {err}")))?;
                prop_assert!(
                    matches!(res, Availability::Available(ref items) if items.is_empty()),
                    "every sequential read_artifacts call on a live hub must remain Available"
                );
            }

            if let Some(svc) = hub.open_service(&world_name) {
                let _ = svc.world().shutdown().await;
            }
            Ok(())
        });
        outcome?;
    }
}
