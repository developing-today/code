//! Property-based invariants for `id_worlds::world_net::WorldSessions`
//! and `WorldSessionHandle`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world_net/sessions.rs`.
//! Refs #20785.

#![allow(missing_docs)]

use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol, WorldSessions};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use proptest::prelude::*;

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

async fn spawn_loopback_host(world_id: &str) -> anyhow::Result<(Router, EndpointAddr)> {
    let ep = loopback_endpoint().await?;
    let core = WorldCore::new(world_id, WorldLimits::default())?;
    let world = WorldHandle::spawn(core);
    let service = WorldService::new(world, None);
    let protocol = WorldProtocol::new(service);
    let router = Router::builder(ep.clone())
        .accept(WORLD_ALPN, protocol)
        .spawn();
    let addr = loopback_addr(&ep);
    Ok((router, addr))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn world_sessions_multiplex_close_isolation_and_close_all_invariants(
        world_id in "[a-z][a-z0-9_-]{1,14}",
        session_count in 1_usize..=4,
        close_index in any::<usize>(),
    ) {
        if !udp_loopback_available() {
            return Ok(());
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(rt) = rt {
            rt.block_on(async move {
                let host = spawn_loopback_host(&world_id).await;
                assert!(host.is_ok());
                let Ok((router, addr)) = host else { return };

                let client_ep = loopback_endpoint().await;
                assert!(client_ep.is_ok());
                let Ok(client_ep) = client_ep else {
                    let _ = router.shutdown().await;
                    return;
                };

                let mut sessions = WorldSessions::new(client_ep);
                assert_eq!(sessions.endpoint_count(), 0);
                assert_eq!(sessions.session_count(), 0);
                sessions.close_all();
                assert_eq!(sessions.endpoint_count(), 0);
                assert_eq!(sessions.session_count(), 0);

                let mut handles = Vec::with_capacity(session_count);
                for _ in 0..session_count {
                    let opened = sessions.open_session(addr.clone(), None).await;
                    assert!(opened.is_ok());
                    if let Ok(h) = opened {
                        assert!(sessions.has_session(h));
                        assert!(sessions.session(h).is_some());
                        assert!(!format!("{h:?}").is_empty());
                        handles.push(h);
                    }
                }

                let unique: HashSet<_> = handles.iter().copied().collect();
                assert_eq!(unique.len(), session_count);
                assert_eq!(sessions.endpoint_count(), 1);
                assert_eq!(sessions.session_count(), session_count);

                let victim_idx = close_index % session_count;
                let victim = handles[victim_idx];
                assert!(sessions.close_session(victim));
                assert!(!sessions.close_session(victim));
                assert!(!sessions.has_session(victim));
                assert!(sessions.session(victim).is_none());
                assert_eq!(sessions.session_count(), session_count - 1);
                assert_eq!(sessions.endpoint_count(), 1);

                for (idx, &h) in handles.iter().enumerate() {
                    if idx != victim_idx {
                        assert!(sessions.has_session(h));
                        assert!(sessions.session(h).is_some());
                    }
                }

                sessions.close_all();
                assert_eq!(sessions.endpoint_count(), 0);
                assert_eq!(sessions.session_count(), 0);
                for &h in &handles {
                    assert!(!sessions.has_session(h));
                    assert!(!sessions.close_session(h));
                }

                let _ = router.shutdown().await;
            });
        }
    }
}
