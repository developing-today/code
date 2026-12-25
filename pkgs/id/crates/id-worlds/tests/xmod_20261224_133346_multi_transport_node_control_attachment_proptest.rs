//! Cross-module property-based tests for `multi_transport`, `node_control`, and
//! `attachment_dispatch` (`id-worlds` audit run `20261224-133346`, pick #1 `[2027d329a736]`).
//!
//! Covers carrier non-downgrade and store-and-forward receipt verification
//! (`multi_transport`), tick-boundary snapshot isolation and fail-closed live
//! invocation dispatch (`attachment_dispatch`), and live node census / refusal
//! handling (`node_control`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use id_worlds::host::HostLifecycle;
use id_worlds::host_control::ControlRequest;
use id_worlds::host_opener::HostedOpener;
use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, JoinAccess, StoreAndForwardEnvelope, TransportError,
    WorldJoinPolicy, verify_store_and_forward_receipt,
};
use id_worlds::node_control::NodeControl;
use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use proptest::prelude::*;
use tempfile::TempDir;

#[derive(Debug)]
struct EmptyOpener;

impl WorldOpener for EmptyOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    fn exists(&self, _name: &str) -> bool {
        false
    }

    fn list(&self) -> Vec<String> {
        Vec::new()
    }

    fn durable(&self) -> bool {
        false
    }
}

fn arb_carrier() -> impl Strategy<Value = CarrierKind> {
    prop_oneof![
        Just(CarrierKind::Gopher),
        Just(CarrierKind::Telnet),
        Just(CarrierKind::SneakernetBundle),
        Just(CarrierKind::GeminiTls),
        Just(CarrierKind::Https),
        Just(CarrierKind::Ssh),
        Just(CarrierKind::IrohQuic),
    ]
}

fn arb_writable_carrier() -> impl Strategy<Value = CarrierKind> {
    prop_oneof![
        Just(CarrierKind::Telnet),
        Just(CarrierKind::SneakernetBundle),
        Just(CarrierKind::GeminiTls),
        Just(CarrierKind::Https),
        Just(CarrierKind::Ssh),
        Just(CarrierKind::IrohQuic),
    ]
}

fn caps(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `CarrierKind` security tiers stay bounded in `0..=3`, only `Gopher` is
    /// read-only, `AsymmetricRoutePolicy::validate` and `authorize_write`
    /// enforce non-downgrade, and `WorldJoinPolicy::authorize_join` separates
    /// full-session access from read-only fallback and downgrade refusals.
    #[test]
    fn prop_carrier_tiers_route_and_join_policy_non_downgrade(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        proposed_write in arb_carrier(),
        allow_readonly in any::<bool>(),
        join_carrier in arb_carrier(),
    ) {
        prop_assert!(min_carrier.security_tier() <= 3);
        prop_assert!(read_carrier.security_tier() <= 3);
        prop_assert!(write_carrier.security_tier() <= 3);
        prop_assert_eq!(write_carrier.supports_writes(), write_carrier != CarrierKind::Gopher);

        let route = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let route_ok = read_carrier.security_tier() >= min_carrier.security_tier()
            && write_carrier.security_tier() >= min_carrier.security_tier()
            && write_carrier.supports_writes();
        prop_assert_eq!(route.validate().is_ok(), route_ok);

        let write_ok = proposed_write.supports_writes()
            && proposed_write.security_tier() >= min_carrier.security_tier();
        prop_assert_eq!(route.authorize_write(proposed_write).is_ok(), write_ok);

        let join_policy = WorldJoinPolicy {
            min_carrier,
            allow_readonly_fallback: allow_readonly,
        };
        let join_res = join_policy.authorize_join(join_carrier);
        if join_carrier.security_tier() >= min_carrier.security_tier() {
            prop_assert_eq!(join_res, Ok(JoinAccess::FullSession));
        } else if allow_readonly {
            prop_assert_eq!(join_res, Ok(JoinAccess::ReadOnly));
        } else {
            prop_assert!(matches!(
                join_res,
                Err(TransportError::CarrierDowngrade { .. })
            ), "expected Err(TransportError::CarrierDowngrade)");
        }
    }

    /// `verify_store_and_forward_receipt` checks capability revocation first,
    /// then write capability and carrier non-downgrade, independent of payload.
    #[test]
    fn prop_store_and_forward_receipt_precedence(
        min_carrier in arb_writable_carrier(),
        env_carrier in arb_carrier(),
        is_write in any::<bool>(),
        revoked in any::<bool>(),
        cap_id in "[a-z0-9_-]{3,16}",
        payload in "[A-Za-z0-9 _.-]{0,64}",
    ) {
        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: min_carrier,
            write_carrier: CarrierKind::IrohQuic,
        };
        let envelope = StoreAndForwardEnvelope {
            envelope_id: "env-1".to_owned(),
            capability_id: cap_id.clone(),
            carrier: env_carrier,
            is_write,
            payload,
        };
        let mut revoked_set = BTreeSet::new();
        if revoked {
            revoked_set.insert(cap_id.clone());
        }

        let res = verify_store_and_forward_receipt(&envelope, &policy, &revoked_set);
        if revoked {
            prop_assert_eq!(res, Err(TransportError::CapabilityRevoked(cap_id)));
        } else if is_write && !env_carrier.supports_writes() {
            prop_assert!(matches!(
                res,
                Err(TransportError::ReadOnlyCarrierWrite(_))
            ), "expected Err(TransportError::ReadOnlyCarrierWrite)");
        } else if env_carrier.security_tier() < min_carrier.security_tier() {
            prop_assert!(matches!(
                res,
                Err(TransportError::CarrierDowngrade { .. })
            ), "expected Err(TransportError::CarrierDowngrade)");
        } else {
            prop_assert_eq!(res, Ok(()));
        }
    }

    /// `AttachmentDispatch` isolates staged attach/detach behind `begin_tick`,
    /// keeps cloned `TickSnapshot` values stable for in-flight invocations,
    /// refuses capabilities above the world ceiling, and fails closed via
    /// `InvocationRefusal::NotAttached`.
    #[test]
    fn prop_attachment_dispatch_tick_boundary_and_fail_closed(
        entity_suffix in "[a-z0-9]{1,10}",
        lib_suffix in "[a-z0-9]{1,10}",
        major in 1u64..10,
        minor in 0u64..20,
        patch in 0u64..20,
        widen_above_ceiling in any::<bool>(),
    ) {
        let entity_id = format!("entity-{entity_suffix}");
        let lib_id = format!("lib-{lib_suffix}");
        let version_str = format!("{major}.{minor}.{patch}");
        let version = LibraryVersion::parse(&version_str)
            .map_err(|err| TestCaseError::fail(format!("LibraryVersion::parse failed: {err}")))?;

        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("genre".to_owned(), caps(&["author-a"]));
        let mut dispatch =
            AttachmentDispatch::new(caps(&["chat.say", "records.read"]), attach_capable);
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "genre".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: caps(&["chat.say", "records.read", "records.write"]),
        });

        let reqs = if widen_above_ceiling {
            caps(&["records.write"])
        } else {
            caps(&["chat.say"])
        };
        let offer = LibraryOffer {
            library_id: lib_id.clone(),
            version: version.clone(),
            requirements: reqs,
            declares_migration: false,
        };

        let attach_res = dispatch.attach("owner-1", &entity_id, offer);
        if widen_above_ceiling {
            prop_assert!(attach_res.is_err());
            dispatch.begin_tick();
            prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
            prop_assert_eq!(
                dispatch.resolve_invocation(&entity_id, &lib_id),
                Err(InvocationRefusal::NotAttached {
                    entity_id,
                    library_id: lib_id,
                })
            );
            return Ok(());
        }

        prop_assert!(attach_res.is_ok());
        // Staged attach must remain invisible until begin_tick().
        prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &lib_id).is_err());

        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &lib_id));
        let active = dispatch
            .resolve_invocation(&entity_id, &lib_id)
            .map_err(|err| TestCaseError::fail(format!("expected attached after tick: {err}")))?;
        prop_assert_eq!(&active.version, &version);

        // Snapshot taken before detach must keep resolving even after detach lands.
        let in_flight = dispatch.snapshot().clone();
        prop_assert!(dispatch.detach("owner-1", &entity_id, &lib_id).is_ok());
        prop_assert!(dispatch.is_attached(&entity_id, &lib_id));

        dispatch.begin_tick();
        prop_assert!(in_flight.is_attached(&entity_id, &lib_id));
        prop_assert!(!dispatch.is_attached(&entity_id, &lib_id));
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &lib_id),
            Err(InvocationRefusal::NotAttached {
                entity_id,
                library_id: lib_id,
            })
        );
    }

    /// `NodeControl` preserves `HostLifecycle::root()`, answers `List` cleanly
    /// on a fresh root, refuses `Inspect` for absent worlds, and runs
    /// `run_due_snapshots` with zero side effects on an empty host.
    #[test]
    fn prop_node_control_root_census_and_absent_world_refusal(
        world_suffix in "[a-z0-9]{1,10}",
        now_secs in 0u64..10_000_000,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;

        rt.block_on(async {
            let root = TempDir::new()
                .map_err(|err| TestCaseError::fail(format!("TempDir::new failed: {err}")))?;
            let host = Arc::new(
                HostLifecycle::open(root.path())
                    .map_err(|err| TestCaseError::fail(format!("HostLifecycle::open failed: {err}")))?,
            );
            let opener = Arc::new(HostedOpener::new(EmptyOpener, Arc::clone(&host)));
            let hub = WorldHub::new(opener, None, "alpha", HubLimits::default());
            let control = NodeControl::new(hub, host, None);

            prop_assert_eq!(control.root(), root.path());

            let list_resp = control.handle(ControlRequest::List).await;
            prop_assert!(list_resp.ok);
            prop_assert!(list_resp.body.is_some());

            let missing_world = format!("missing-{world_suffix}");
            let inspect_resp = control
                .handle(ControlRequest::Inspect {
                    world: missing_world,
                })
                .await;
            prop_assert!(!inspect_resp.ok);
            prop_assert!(inspect_resp.error.is_some());

            let snap_run = control.run_due_snapshots(now_secs).await;
            prop_assert_eq!(snap_run.taken.len(), 0);
            prop_assert_eq!(snap_run.failed.len(), 0);
            Ok(())
        })?;
    }
}
