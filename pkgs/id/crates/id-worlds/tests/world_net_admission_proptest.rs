//! End-to-end loopback property-based invariants for `id_worlds::world_net::WorldClient`
//! admission-lock and tag RPC methods.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world_net/admission.rs`.
//! Refs #20785.

#![allow(missing_docs)]

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_net::{WORLD_ALPN, WorldClient, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use proptest::prelude::*;
use serde_json::json;

fn udp_loopback_available() -> bool {
    UdpSocket::bind("127.0.0.1:0").is_ok()
}

async fn loopback_endpoint() -> anyhow::Result<Endpoint> {
    Ok(Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?)
}

fn loopback_addr(ep: &Endpoint) -> EndpointAddr {
    EndpointAddr::from_parts(
        ep.id(),
        ep.bound_sockets().iter().map(|a| {
            let ip = if a.ip().is_unspecified() {
                Ipv4Addr::LOCALHOST.into()
            } else {
                a.ip()
            };
            TransportAddr::Ip(SocketAddr::new(ip, a.port()))
        }),
    )
}

async fn spawn_loopback_host(
    world_id: &str,
    admin_token: &str,
) -> anyhow::Result<(Router, EndpointAddr)> {
    let ep = loopback_endpoint().await?;
    let core = WorldCore::new(world_id, WorldLimits::default())?;
    let world = WorldHandle::spawn(core);
    let service = WorldService::new(world, Some(admin_token.to_owned()));
    let protocol = WorldProtocol::new(service);
    let router = Router::builder(ep.clone())
        .accept(WORLD_ALPN, protocol)
        .spawn();
    let addr = loopback_addr(&ep);
    Ok((router, addr))
}

fn verb_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("enter"),
        Just("use"),
        Just("speak"),
        Just("build"),
        Just("delegate"),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn world_client_admission_lock_versioning_clear_and_auth_refusal(
        world_id in "[a-z][a-z0-9_-]{1,12}",
        admin_token in "[a-zA-Z0-9_-]{8,20}",
        bad_token in "[a-zA-Z0-9_-]{8,20}",
        verb in verb_strategy(),
        tag in "[a-z][a-z0-9_-]{1,12}",
    ) {
        prop_assume!(admin_token != bad_token);
        if !udp_loopback_available() {
            return Ok(());
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(rt) = rt {
            rt.block_on(async move {
                let host = spawn_loopback_host(&world_id, &admin_token).await;
                assert!(host.is_ok());
                let Ok((router, addr)) = host else { return };

                let client_ep = loopback_endpoint().await;
                assert!(client_ep.is_ok());
                let Ok(client_ep) = client_ep else {
                    let _ = router.shutdown().await;
                    return;
                };

                let conn = WorldClient::connect(&client_ep, addr).await;
                assert!(conn.is_ok());
                let Ok(root) = conn else {
                    let _ = router.shutdown().await;
                    return;
                };

                // Wrong admin token must be refused on set_world_lock and world_locks.
                if let Ok(mut bad_session) = root.open_session(None).await {
                    let refused = bad_session
                        .set_world_lock(&bad_token, verb, &json!({"not": {"tag": tag}}))
                        .await;
                    assert!(refused.is_err());
                }
                if let Ok(mut bad_list) = root.open_session(None).await {
                    assert!(bad_list.world_locks(&bad_token).await.is_err());
                }

                // Initial clear on unlocked verb returns false.
                if let Ok(mut s) = root.open_session(None).await {
                    assert!(matches!(s.clear_world_lock(&admin_token, verb).await, Ok(false)));
                }

                // First set returns version 1, second set returns version 2.
                if let Ok(mut s) = root.open_session(None).await {
                    let v1 = s
                        .set_world_lock(&admin_token, verb, &json!({"not": {"tag": tag}}))
                        .await;
                    assert!(matches!(v1, Ok(1)));
                }
                if let Ok(mut s) = root.open_session(None).await {
                    let v2 = s
                        .set_world_lock(&admin_token, verb, &json!({"const": true}))
                        .await;
                    assert!(matches!(v2, Ok(2)));
                }

                // world_locks surfaces the active lock entry with version 2.
                if let Ok(mut s) = root.open_session(None).await {
                    let locks = s.world_locks(&admin_token).await;
                    assert!(locks.is_ok());
                    if let Ok(locks) = locks {
                        assert_eq!(locks.len(), 1);
                        assert_eq!(locks[0]["verb"].as_str(), Some(verb));
                        assert_eq!(locks[0]["version"].as_u64(), Some(2));
                    }
                }

                // Clearing returns true once, then false on repeat.
                if let Ok(mut s) = root.open_session(None).await {
                    assert!(matches!(s.clear_world_lock(&admin_token, verb).await, Ok(true)));
                }
                if let Ok(mut s) = root.open_session(None).await {
                    assert!(matches!(s.clear_world_lock(&admin_token, verb).await, Ok(false)));
                }

                root.close();
                let _ = router.shutdown().await;
            });
        }
    }
}
