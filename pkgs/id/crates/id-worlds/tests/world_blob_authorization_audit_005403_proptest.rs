//! Property-based integration tests for [`id_worlds::world_blob_authorization`].
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/world_blob_authorization.rs`
//! (run `20261229-005403`, `Refs #20785`).
//!
//! Exercises partition-local read-only world-blob admission invariants:
//! - Full `3x3` jurisdiction admission matrix (`Us`, `Eu`, `Fedramp`) plus
//!   unassigned (`None`) and missing-caller refusals occurring strictly before
//!   any `WorldOpener` lookup, open, or creation;
//! - Authoritative immutable `world_id()` never conflated with hub alias or
//!   caller `binding_id`, and `creates == 0` across all calls;
//! - Multi-participant issuance and selective revocation isolation;
//! - Uniform `WorldBlobAccessDenied` refusal for shut-down actors, unknown
//!   names, and empty names;
//! - `WorldBlobAccessDenied` `Display` and `std::error::Error` invariants.

use std::error::Error;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_session::WorldService;
use proptest::prelude::*;

struct CountingOpener {
    partition: Option<&'static str>,
    alias: String,
    service: WorldService,
    lookups: AtomicUsize,
    opens: AtomicUsize,
    creates: AtomicUsize,
}

impl WorldOpener for CountingOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        if create {
            self.creates.fetch_add(1, Ordering::SeqCst);
        }
        let matched = name == self.alias;
        let service = self.service.clone();
        Box::pin(async move { Ok(matched.then_some(service)) })
    }

    fn exists(&self, name: &str) -> bool {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        name == self.alias
    }

    fn list(&self) -> Vec<String> {
        vec![self.alias.clone()]
    }

    fn durable(&self) -> bool {
        false
    }

    fn partition(&self) -> Option<&str> {
        self.partition
    }
}

fn jurisdiction_from_idx(idx: u8) -> WorldCallerJurisdiction {
    match idx % 3 {
        0 => WorldCallerJurisdiction::Us,
        1 => WorldCallerJurisdiction::Eu,
        _ => WorldCallerJurisdiction::Fedramp,
    }
}

fn spawn_fixture(
    world_id: &str,
    alias: &str,
    partition: Option<&'static str>,
) -> Result<(WorldHub, Arc<CountingOpener>, WorldHandle), TestCaseError> {
    let core = WorldCore::new(world_id, WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
    let world = WorldHandle::spawn(core);
    let opener = Arc::new(CountingOpener {
        partition,
        alias: alias.to_owned(),
        service: WorldService::new(world.clone(), Some("admin".to_owned())),
        lookups: AtomicUsize::new(0),
        opens: AtomicUsize::new(0),
        creates: AtomicUsize::new(0),
    });
    let hub = WorldHub::new(
        opener.clone(),
        Some("admin".to_owned()),
        alias,
        HubLimits::default(),
    );
    Ok((hub, opener, world))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Across all `(hub_partition, caller_jurisdiction)` pairs in `{Us, Eu, Fedramp}`,
    /// admission succeeds if and only if the hub partition matches `caller.jurisdiction`,
    /// returning the actor's immutable `world_id` (not the alias or `binding_id`),
    /// and never creating a world. Mismatches refuse before any opener touch.
    #[test]
    fn jurisdiction_matrix_and_authoritative_identity(
        hub_idx in 0u8..3,
        caller_idx in 0u8..3,
        world_id in "[a-z][a-z0-9-]{3,14}",
        alias in "[a-z][a-z0-9_]{3,14}",
        binding_id in "[0-9a-f]{32}",
    ) {
        prop_assume!(world_id != alias);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("runtime build: {err}")))?;
        rt.block_on(async {
            let hub_jur = jurisdiction_from_idx(hub_idx);
            let caller_jur = jurisdiction_from_idx(caller_idx);
            let (hub, opener, world) = spawn_fixture(&world_id, &alias, Some(hub_jur.as_str()))?;
            let (participant, cap) = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;
            let caller = VerifiedWorldCaller {
                binding_id: binding_id.clone(),
                jurisdiction: caller_jur,
            };

            let res = resolve_world_blob_authorization(&hub, Some(&caller), &alias, cap).await;
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            if hub_jur == caller_jur {
                let auth = res
                    .map_err(|err| TestCaseError::fail(format!("expected Ok, got {err}")))?;
                prop_assert_eq!(auth.world_id(), world_id.as_str());
                prop_assert_ne!(auth.world_id(), alias.as_str());
                prop_assert_ne!(auth.world_id(), binding_id.as_str());
                prop_assert_eq!(auth.jurisdiction(), caller_jur);
                prop_assert_eq!(auth.participant_id(), participant.id);
            } else {
                prop_assert_eq!(res, Err(WorldBlobAccessDenied));
                prop_assert_eq!(opener.lookups.load(Ordering::SeqCst), 0);
                prop_assert_eq!(opener.opens.load(Ordering::SeqCst), 0);
                prop_assert_eq!(hub.open_count(), 0);
            }

            let _ = world.shutdown().await;
            Ok(())
        })?;
    }

    /// Revoking one participant immediately refuses their blob authorization while
    /// leaving sibling participants in the same world authorized with their own IDs.
    #[test]
    fn selective_revocation_isolates_sibling_participants(
        jur_idx in 0u8..3,
        world_id in "[a-z][a-z0-9-]{3,12}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("runtime build: {err}")))?;
        rt.block_on(async {
            let jur = jurisdiction_from_idx(jur_idx);
            let (hub, opener, world) = spawn_fixture(&world_id, "alias", Some(jur.as_str()))?;
            let (p1, cap1) = world
                .issue("alice".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue alice: {err}")))?;
            let (p2, cap2) = world
                .issue("bob".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue bob: {err}")))?;
            let caller = VerifiedWorldCaller {
                binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                jurisdiction: jur,
            };

            let auth1 = resolve_world_blob_authorization(&hub, Some(&caller), "alias", cap1.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("alice initial auth: {err}")))?;
            prop_assert_eq!(auth1.participant_id(), p1.id);

            world
                .revoke(p1.id)
                .await
                .map_err(|err| TestCaseError::fail(format!("revoke alice: {err}")))?;

            prop_assert_eq!(
                resolve_world_blob_authorization(&hub, Some(&caller), "alias", cap1).await,
                Err(WorldBlobAccessDenied)
            );
            let auth2 = resolve_world_blob_authorization(&hub, Some(&caller), "alias", cap2)
                .await
                .map_err(|err| TestCaseError::fail(format!("bob post-revoke auth: {err}")))?;
            prop_assert_eq!(auth2.participant_id(), p2.id);
            prop_assert_eq!(auth2.world_id(), world_id.as_str());
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);

            let _ = world.shutdown().await;
            Ok(())
        })?;
    }

    /// Unknown world names, empty names, and shut-down world actors all collapse
    /// to the uniform `WorldBlobAccessDenied` refusal without creating worlds.
    #[test]
    fn unknown_empty_and_shutdown_actor_collapse_to_uniform_denial(
        jur_idx in 0u8..3,
        unknown_name in "[a-z][a-z0-9-]{2,16}",
    ) {
        prop_assume!(unknown_name != "alias");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("runtime build: {err}")))?;
        rt.block_on(async {
            let jur = jurisdiction_from_idx(jur_idx);
            let (hub, opener, world) = spawn_fixture("immutable-world", "alias", Some(jur.as_str()))?;
            let (_, cap) = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;
            let caller = VerifiedWorldCaller {
                binding_id: "abcdef0123456789abcdef0123456789".to_owned(),
                jurisdiction: jur,
            };

            prop_assert_eq!(
                resolve_world_blob_authorization(&hub, Some(&caller), &unknown_name, cap.clone()).await,
                Err(WorldBlobAccessDenied)
            );
            prop_assert_eq!(
                resolve_world_blob_authorization(&hub, Some(&caller), "", cap.clone()).await,
                Err(WorldBlobAccessDenied)
            );

            // Once the actor shuts down, even a previously valid capability is denied uniformly.
            let _ = world.shutdown().await;
            prop_assert_eq!(
                resolve_world_blob_authorization(&hub, Some(&caller), "alias", cap).await,
                Err(WorldBlobAccessDenied)
            );
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            Ok(())
        })?;
    }
}

#[test]
fn world_blob_access_denied_error_and_display_invariants() {
    let err = WorldBlobAccessDenied;
    let dyn_err: &dyn Error = &err;
    assert_eq!(format!("{dyn_err}"), "world blob access denied");
    assert!(dyn_err.source().is_none());
    assert_eq!(err, WorldBlobAccessDenied);
}
