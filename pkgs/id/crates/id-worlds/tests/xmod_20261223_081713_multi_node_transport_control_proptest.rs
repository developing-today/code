//! Cross-module property-based tests for `multi_transport`, `node_control`, and
//! `multi_node_session::router` (audit run `20261223-081713`, pick #2 `[532876e5c960]`).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_worlds::host::HostLifecycle;
use id_worlds::host_control::ControlRequest;
use id_worlds::host_opener::HostedOpener;
use id_worlds::multi_node_session::{
    CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame, HostAttestation,
    MultiNodeSessionError, MultiNodeSessionRouter,
};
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `CarrierKind` tiers stay within `0..=3`, only `Gopher` is read-only,
    /// and `AsymmetricRoutePolicy` enforces non-downgrade and write capability.
    #[test]
    fn carrier_kind_and_asymmetric_route_policy_invariants(
        min_carrier in arb_carrier(),
        read_carrier in arb_carrier(),
        write_carrier in arb_carrier(),
        proposed_write in arb_carrier(),
    ) {
        prop_assert!(min_carrier.security_tier() <= 3);
        prop_assert!(read_carrier.security_tier() <= 3);
        prop_assert!(write_carrier.security_tier() <= 3);
        prop_assert_eq!(write_carrier.supports_writes(), write_carrier != CarrierKind::Gopher);

        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };

        // validate() checks BOTH carriers against the floor
        // (multi_transport.rs AsymmetricRoutePolicy::validate).
        let expected_valid = write_carrier.supports_writes()
            && write_carrier.security_tier() >= min_carrier.security_tier()
            && read_carrier.security_tier() >= min_carrier.security_tier();
        prop_assert_eq!(policy.validate().is_ok(), expected_valid);

        let write_result = policy.authorize_write(proposed_write);
        if !proposed_write.supports_writes() {
            prop_assert_eq!(write_result, Err(TransportError::ReadOnlyCarrier(proposed_write)));
        } else if proposed_write.security_tier() < min_carrier.security_tier() {
            prop_assert!(matches!(
                write_result,
                Err(TransportError::CarrierDowngrade { .. })
            ), "assertion failed");
        } else {
            prop_assert_eq!(write_result, Ok(()));
        }
    }

    /// `WorldJoinPolicy::authorize_join` and `verify_store_and_forward_receipt`
    /// fail closed on carrier downgrade, read-only write carriers, and revoked caps.
    #[test]
    fn world_join_policy_and_store_and_forward_fail_closed(
        min_carrier in arb_carrier(),
        carrier in arb_carrier(),
        allow_read_only_below_min in any::<bool>(),
        is_write in any::<bool>(),
        is_revoked in any::<bool>(),
    ) {
        let join_policy = WorldJoinPolicy {
            min_join_carrier: min_carrier,
            allow_read_only_below_min,
        };
        let join_res = join_policy.authorize_join(carrier);
        if carrier.security_tier() >= min_carrier.security_tier() {
            prop_assert_eq!(join_res, Ok(JoinAccess::Full));
        } else if allow_read_only_below_min {
            prop_assert_eq!(join_res, Ok(JoinAccess::ReadOnly));
        } else {
            prop_assert!(matches!(
                join_res,
                Err(TransportError::CarrierDowngrade { .. })
            ), "assertion failed");
        }

        let route_policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier: CarrierKind::Gopher,
            write_carrier: CarrierKind::IrohQuic,
        };
        let mut revoked = BTreeSet::new();
        if is_revoked {
            revoked.insert("cap-1".to_owned());
        }
        let envelope = StoreAndForwardEnvelope {
            envelope_id: "env-1".to_owned(),
            capability_id: "cap-1".to_owned(),
            carrier,
            is_write,
            payload: "payload".to_owned(),
        };
        let receipt = verify_store_and_forward_receipt(&envelope, &route_policy, &revoked);
        if is_revoked {
            prop_assert!(receipt.is_err());
        } else if is_write {
            let expected_ok = carrier.supports_writes()
                && carrier.security_tier() >= min_carrier.security_tier();
            prop_assert_eq!(receipt.is_ok(), expected_ok);
        } else if carrier.security_tier() < min_carrier.security_tier() {
            // Reads are also floor-checked at receipt
            // (verify_store_and_forward_receipt's non-write branch).
            prop_assert!(matches!(
                receipt,
                Err(TransportError::CarrierDowngrade { .. })
            ), "assertion failed");
        } else {
            prop_assert_eq!(receipt, Ok(()));
        }
    }

    /// `MultiNodeSessionRouter` enforces strict per-world capability & resume-token
    /// isolation, non-downgrade carrier updates, and sibling-world preservation.
    #[test]
    fn multi_node_session_router_per_world_isolation(
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        new_carrier in arb_carrier(),
    ) {
        prop_assume!(cap_a != cap_b);

        let key_a = SigningKey::from_bytes(&key_seed_a);
        let key_b = SigningKey::from_bytes(&key_seed_b);
        let pub_a = key_a.verifying_key().to_bytes();
        let pub_b = key_b.verifying_key().to_bytes();

        let policy_a = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Https,
            read_carrier: CarrierKind::Https,
            write_carrier: CarrierKind::IrohQuic,
        };
        let policy_b = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::GeminiTls,
            read_carrier: CarrierKind::GeminiTls,
            write_carrier: CarrierKind::Ssh,
        };

        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
            CrossHostTrustPolicy::default(),
        ));
        router
            .register_world_authority("world-a", pub_a, true, policy_a.clone())
            .map_err(|err| TestCaseError::fail(format!("register world-a failed: {err}")))?;
        router
            .register_world_authority("world-b", pub_b, true, policy_b)
            .map_err(|err| TestCaseError::fail(format!("register world-b failed: {err}")))?;

        router
            .mint_world_join_cap("world-a", cap_a)
            .map_err(|err| TestCaseError::fail(format!("mint cap_a failed: {err}")))?;
        router
            .mint_world_join_cap("world-b", cap_b)
            .map_err(|err| TestCaseError::fail(format!("mint cap_b failed: {err}")))?;

        // Presenting world-a's capability to world-b must fail with CrossWorldCapabilityReuse.
        let cross_attach = router.attach_participant(
            "alice",
            "world-b",
            cap_a,
            CarrierKind::IrohQuic,
            "resume-cross",
        );
        prop_assert!(matches!(
            cross_attach,
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse { .. })
        ), "assertion failed");

        // Attach alice independently to both worlds.
        router
            .attach_participant("alice", "world-a", cap_a, CarrierKind::IrohQuic, "resume-a")
            .map_err(|err| TestCaseError::fail(format!("attach world-a failed: {err}")))?;
        router
            .attach_participant("alice", "world-b", cap_b, CarrierKind::Ssh, "resume-b")
            .map_err(|err| TestCaseError::fail(format!("attach world-b failed: {err}")))?;

        // Disconnect world-a: world-b must remain connected.
        router
            .disconnect_world_link("alice", "world-a")
            .map_err(|err| TestCaseError::fail(format!("disconnect world-a failed: {err}")))?;
        let link_b = router
            .link("alice", "world-b")
            .ok_or_else(|| TestCaseError::fail("missing world-b link"))?;
        prop_assert!(link_b.connected);
        prop_assert_eq!(link_b.resume_count, 0);

        // Resuming world-a with world-b's resume token must fail.
        let cross_resume =
            router.resume_world_link("alice", "world-a", "resume-b", CarrierKind::IrohQuic);
        prop_assert!(matches!(
            cross_resume,
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse { .. })
        ), "assertion failed");

        // Resuming world-a with its own token increments only world-a's resume_count.
        let resumed = router
            .resume_world_link("alice", "world-a", "resume-a", CarrierKind::Https)
            .map_err(|err| TestCaseError::fail(format!("resume world-a failed: {err}")))?;
        prop_assert!(resumed.connected);
        prop_assert_eq!(resumed.resume_count, 1);

        let link_b_after = router
            .link("alice", "world-b")
            .ok_or_else(|| TestCaseError::fail("missing world-b link after resume"))?;
        prop_assert!(link_b_after.connected);
        prop_assert_eq!(link_b_after.resume_count, 0);

        // Carrier update on world-a respects AsymmetricRoutePolicy non-downgrade.
        let update_res = router.update_link_carrier("alice", "world-a", new_carrier);
        let expected_update_ok = new_carrier.supports_writes()
            && new_carrier.security_tier() >= policy_a.min_carrier.security_tier();
        prop_assert_eq!(update_res.is_ok(), expected_update_ok);
    }

    /// `MultiNodeSessionRouter::dispatch_cross_world_frame` enforces strict nonce
    /// monotonicity and rejects replays as well as disallowed cross-world writes.
    #[test]
    fn multi_node_session_router_cross_world_frame_monotonicity(
        src_seed in any::<[u8; 32]>(),
        dst_seed in any::<[u8; 32]>(),
        nonce1 in 1u64..1000,
        delta in 1u64..1000,
        target_allows_write in any::<bool>(),
        carrier in arb_writable_carrier(),
    ) {
        let src_key = SigningKey::from_bytes(&src_seed);
        let dst_key = SigningKey::from_bytes(&dst_seed);
        let src_pub = src_key.verifying_key().to_bytes();
        let dst_pub = dst_key.verifying_key().to_bytes();

        let mut trust_policy = CrossHostTrustPolicy {
            min_carrier: CarrierKind::Telnet,
            ..CrossHostTrustPolicy::default()
        };
        trust_policy
            .pin_host(src_pub, "host-src")
            .map_err(|err| TestCaseError::fail(format!("pin_host failed: {err}")))?;

        let route_policy = AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Telnet,
            read_carrier: CarrierKind::Telnet,
            write_carrier: CarrierKind::IrohQuic,
        };

        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(trust_policy));
        router
            .register_world_authority("world-src", src_pub, true, route_policy.clone())
            .map_err(|err| TestCaseError::fail(format!("register world-src failed: {err}")))?;
        router
            .register_world_authority("world-dst", dst_pub, target_allows_write, route_policy)
            .map_err(|err| TestCaseError::fail(format!("register world-dst failed: {err}")))?;

        let now_ms = 1_000_000u64;
        let att = HostAttestation::sign(
            &src_key,
            "world-src",
            1,
            [7u8; 32],
            true,
            now_ms,
            60_000,
        )
        .map_err(|err| TestCaseError::fail(format!("HostAttestation::sign failed: {err}")))?;

        let frame1 = CrossWorldFrame::sign(
            &src_key,
            att.clone(),
            "world-dst",
            "alice",
            nonce1,
            b"msg-1".to_vec(),
        )
        .map_err(|err| TestCaseError::fail(format!("CrossWorldFrame::sign 1 failed: {err}")))?;

        let res1 = router.dispatch_cross_world_frame(&frame1, carrier, now_ms);
        if !target_allows_write {
            prop_assert!(res1.is_err());
            prop_assert!(router.delivered_effects().is_empty());
        } else {
            let eff1 = res1.map_err(|err| {
                TestCaseError::fail(format!("expected first frame delivery: {err}"))
            })?;
            prop_assert_eq!(eff1.nonce, nonce1);

            // Replay of the exact same nonce must be rejected.
            let replay = router.dispatch_cross_world_frame(&frame1, carrier, now_ms);
            prop_assert!(replay.is_err());

            // Strictly higher nonce must succeed.
            let nonce2 = nonce1.saturating_add(delta);
            let frame2 = CrossWorldFrame::sign(
                &src_key,
                att,
                "world-dst",
                "alice",
                nonce2,
                b"msg-2".to_vec(),
            )
            .map_err(|err| TestCaseError::fail(format!("CrossWorldFrame::sign 2 failed: {err}")))?;
            let eff2 = router
                .dispatch_cross_world_frame(&frame2, carrier, now_ms)
                .map_err(|err| {
                    TestCaseError::fail(format!("expected second frame delivery: {err}"))
                })?;
            prop_assert_eq!(eff2.nonce, nonce2);
            prop_assert_eq!(router.delivered_effects().len(), 2);
        }
    }

    /// `NodeControl` refuses `MigrateOut` and `AbortMigration` over the live
    /// serving path while serving `List` census and `run_due_snapshots` cleanly.
    #[test]
    fn node_control_refuses_migration_and_answers_list(
        world_suffix in "[a-z]{1,8}",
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

            let list_resp = control.handle(ControlRequest::List).await;
            prop_assert!(list_resp.ok);
            prop_assert!(list_resp.body.is_some());

            let world_name = format!("world-{world_suffix}");
            let migrate_resp = control
                .handle(ControlRequest::MigrateOut {
                    world: world_name.clone(),
                    path: PathBuf::from("/tmp/unused.export"),
                    actor: "op".to_owned(),
                })
                .await;
            prop_assert!(!migrate_resp.ok);
            prop_assert!(migrate_resp.error.is_some());

            let abort_resp = control
                .handle(ControlRequest::AbortMigration {
                    world: world_name,
                    actor: "op".to_owned(),
                })
                .await;
            prop_assert!(!abort_resp.ok);
            prop_assert!(abort_resp.error.is_some());

            let snap_run = control.run_due_snapshots(now_secs).await;
            prop_assert!(snap_run.taken.is_empty());
            prop_assert!(snap_run.failed.is_empty());
            Ok(())
        })?;
    }
}
