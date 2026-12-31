//! Property-based edge-case tests for [`id_worlds::world_blob_authorization`].

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use id_worlds::world::{JoinCapability, WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id_worlds::world_blob_authorization::{
    WorldBlobAccessDenied, resolve_world_blob_authorization,
};
use id_worlds::world_caller_context::{VerifiedWorldCaller, WorldCallerJurisdiction};
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use id_worlds::world_session::{WorldService, encode_hex};
use proptest::prelude::*;

struct TestOpener {
    partition: Option<&'static str>,
    alias: String,
    service: WorldService,
    creates: AtomicUsize,
}

impl WorldOpener for TestOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        if create {
            self.creates.fetch_add(1, Ordering::SeqCst);
        }
        let hit = name == self.alias;
        let svc = self.service.clone();
        Box::pin(async move { Ok(hit.then_some(svc)) })
    }

    fn exists(&self, name: &str) -> bool {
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

fn jurisdiction_strategy() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
        Just(WorldCallerJurisdiction::Fedramp),
    ]
}

fn slug_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z][a-z0-9_-]{1,14}")
        .map(|strategy| strategy.boxed())
        .unwrap_or_else(|_| Just("world-a".to_owned()).boxed())
}

fn make_fixture(
    partition: Option<&'static str>,
    world_id: &str,
    alias: &str,
) -> Result<(WorldHub, Arc<TestOpener>, WorldHandle), TestCaseError> {
    let core = WorldCore::new(world_id, WorldLimits::default())
        .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
    let world = WorldHandle::spawn(core);
    let opener = Arc::new(TestOpener {
        partition,
        alias: alias.to_owned(),
        service: WorldService::new(world.clone(), Some("admin".to_owned())),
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

fn run_async<F: Future<Output = Result<(), TestCaseError>>>(
    fut: F,
) -> Result<(), TestCaseError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("runtime build failed: {err}")))?;
    rt.block_on(fut)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn missing_caller_or_unassigned_partition_always_denied_without_creating_world(
        world_id in slug_strategy(),
        alias in slug_strategy(),
        jurisdiction in jurisdiction_strategy(),
        cap_raw in any::<[u8; 32]>(),
    ) {
        run_async(async {
            let (hub_assigned, opener_assigned, _w1) =
                make_fixture(Some(jurisdiction.as_str()), &world_id, &alias)?;
            let cap = JoinCapability::from_wire(encode_hex(&cap_raw));
            let res_missing =
                resolve_world_blob_authorization(&hub_assigned, None, &alias, cap.clone()).await;
            prop_assert_eq!(res_missing, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener_assigned.creates.load(Ordering::SeqCst), 0);

            let (hub_legacy, opener_legacy, _w2) = make_fixture(None, &world_id, &alias)?;
            let caller = VerifiedWorldCaller {
                binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                jurisdiction,
            };
            let res_legacy =
                resolve_world_blob_authorization(&hub_legacy, Some(&caller), &alias, cap).await;
            prop_assert_eq!(res_legacy, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener_legacy.creates.load(Ordering::SeqCst), 0);
            Ok(())
        })?;
    }

    #[test]
    fn cross_jurisdiction_caller_is_uniformly_denied(
        world_id in slug_strategy(),
        alias in slug_strategy(),
        hub_jur in jurisdiction_strategy(),
        caller_jur in jurisdiction_strategy(),
    ) {
        prop_assume!(hub_jur != caller_jur);
        run_async(async {
            let (hub, opener, world) = make_fixture(Some(hub_jur.as_str()), &world_id, &alias)?;
            let issued = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;
            let caller = VerifiedWorldCaller {
                binding_id: "abcdef0123456789abcdef0123456789".to_owned(),
                jurisdiction: caller_jur,
            };
            let res = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                &alias,
                issued.1,
            )
            .await;
            prop_assert_eq!(res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            Ok(())
        })?;
    }

    #[test]
    fn matching_jurisdiction_and_join_cap_resolves_immutable_world_id_and_participant(
        world_id in slug_strategy(),
        alias_suffix in "[a-z0-9]{1,5}",
        jurisdiction in jurisdiction_strategy(),
        binding_id in "[0-9a-f]{16,32}",
    ) {
        let alias = format!("{world_id}-alias-{alias_suffix}");
        run_async(async {
            let (hub, opener, world) =
                make_fixture(Some(jurisdiction.as_str()), &world_id, &alias)?;
            let issued = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;
            let caller = VerifiedWorldCaller {
                binding_id,
                jurisdiction,
            };
            let auth = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                &alias,
                issued.1,
            )
            .await
            .map_err(|err| TestCaseError::fail(format!("expected Ok, got {err}")))?;

            prop_assert_eq!(auth.world_id(), world_id.as_str());
            prop_assert_eq!(auth.jurisdiction(), jurisdiction);
            prop_assert_eq!(auth.participant_id(), issued.0.id);
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            Ok(())
        })?;
    }

    #[test]
    fn unknown_world_name_is_denied_without_creating_world(
        world_id in slug_strategy(),
        alias in slug_strategy(),
        suffix in "[a-z0-9]{1,5}",
        jurisdiction in jurisdiction_strategy(),
    ) {
        let missing_name = format!("{alias}-missing-{suffix}");
        run_async(async {
            let (hub, opener, world) =
                make_fixture(Some(jurisdiction.as_str()), &world_id, &alias)?;
            let issued = world
                .issue("member".to_owned(), WorldScopes::JOIN)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;
            let caller = VerifiedWorldCaller {
                binding_id: "0123456789abcdef0123456789abcdef".to_owned(),
                jurisdiction,
            };
            let res = resolve_world_blob_authorization(
                &hub,
                Some(&caller),
                &missing_name,
                issued.1,
            )
            .await;
            prop_assert_eq!(res, Err(WorldBlobAccessDenied));
            prop_assert_eq!(opener.creates.load(Ordering::SeqCst), 0);
            Ok(())
        })?;
    }
}
