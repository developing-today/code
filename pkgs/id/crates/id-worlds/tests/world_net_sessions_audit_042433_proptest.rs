//! Property-based integration audit tests for `id_worlds::world_net::WorldSessions`
//! and `WorldSessionHandle` (`pkgs/id/crates/id-worlds/src/world_net/sessions.rs`).
//!
//! Focuses on root-connection reuse per endpoint, multi-endpoint isolation,
//! handle uniqueness/Eq/Hash/Copy/Debug contracts, selective single-session
//! closure, and `close_all` teardown invariants over loopback Iroh transports.
//!
//! Refs #20785.

#![allow(missing_docs)]

use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol, WorldSessionHandle, WorldSessions};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use proptest::prelude::*;

fn udp_loopback_available() -> bool {
    UdpSocket::bind("127.0.0.1:0").is_ok()
}

fn current_thread_rt() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("build tokio runtime: {err}")))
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
    fn empty_coordinator_close_all_is_idempotent(repeats in 1_usize..=5_usize) {
        if !udp_loopback_available() {
            return Ok(());
        }
        let rt = current_thread_rt()?;
        rt.block_on(async {
            let ep = loopback_endpoint()
                .await
                .map_err(|err| TestCaseError::fail(format!("loopback_endpoint: {err}")))?;
            let mut sessions = WorldSessions::new(ep);
            prop_assert_eq!(sessions.endpoint_count(), 0);
            prop_assert_eq!(sessions.session_count(), 0);
            for _ in 0..repeats {
                sessions.close_all();
                prop_assert_eq!(sessions.endpoint_count(), 0);
                prop_assert_eq!(sessions.session_count(), 0);
            }
            Ok(())
        })?;
    }

    #[test]
    fn same_endpoint_sessions_reuse_single_root_and_isolate_close(
        session_count in 1_usize..=4_usize,
        close_order in prop::collection::vec(0_usize..4_usize, 1..6),
    ) {
        if !udp_loopback_available() {
            return Ok(());
        }
        let rt = current_thread_rt()?;
        rt.block_on(async {
            let (router, addr) = spawn_loopback_host("audit-single")
                .await
                .map_err(|err| TestCaseError::fail(format!("spawn_loopback_host: {err}")))?;
            let client_ep = loopback_endpoint()
                .await
                .map_err(|err| TestCaseError::fail(format!("client loopback_endpoint: {err}")))?;
            let mut sessions = WorldSessions::new(client_ep);

            let mut handles: Vec<WorldSessionHandle> = Vec::with_capacity(session_count);
            let mut unique: HashSet<WorldSessionHandle> = HashSet::with_capacity(session_count);
            let mut map: HashMap<WorldSessionHandle, usize> = HashMap::with_capacity(session_count);

            for idx in 0..session_count {
                let handle = sessions
                    .open_session(addr.clone(), None)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("open_session: {err}")))?;
                let copy_handle = handle;
                prop_assert_eq!(handle, copy_handle);
                prop_assert!(!format!("{handle:?}").is_empty(), "handle debug empty");
                prop_assert!(unique.insert(handle));
                map.insert(handle, idx);
                handles.push(handle);
            }

            prop_assert_eq!(sessions.endpoint_count(), 1);
            prop_assert_eq!(sessions.session_count(), session_count);
            prop_assert_eq!(map.len(), session_count);

            let mut live: HashSet<WorldSessionHandle> = handles.iter().copied().collect();
            for raw_idx in close_order {
                let target = handles[raw_idx % handles.len()];
                let was_live = live.remove(&target);
                prop_assert_eq!(sessions.close_session(target), was_live);
                prop_assert!(!sessions.has_session(target));
                prop_assert!(sessions.session(target).is_none());
                prop_assert_eq!(sessions.session_count(), live.len());
                // Root remains retained until close_all or dead-root eviction.
                prop_assert_eq!(sessions.endpoint_count(), 1);
                for remaining in &live {
                    prop_assert!(sessions.has_session(*remaining));
                    prop_assert!(sessions.session(*remaining).is_some());
                }
            }

            sessions.close_all();
            prop_assert_eq!(sessions.endpoint_count(), 0);
            prop_assert_eq!(sessions.session_count(), 0);
            let _ = router.shutdown().await;
            Ok(())
        })?;
    }

    #[test]
    fn multi_endpoint_isolation_and_close_all_drains_everything(
        count_a in 1_usize..=2_usize,
        count_b in 1_usize..=2_usize,
    ) {
        if !udp_loopback_available() {
            return Ok(());
        }
        let rt = current_thread_rt()?;
        rt.block_on(async {
            let (router_a, addr_a) = spawn_loopback_host("audit-host-a")
                .await
                .map_err(|err| TestCaseError::fail(format!("spawn host A: {err}")))?;
            let (router_b, addr_b) = spawn_loopback_host("audit-host-b")
                .await
                .map_err(|err| TestCaseError::fail(format!("spawn host B: {err}")))?;
            let client_ep = loopback_endpoint()
                .await
                .map_err(|err| TestCaseError::fail(format!("client ep: {err}")))?;
            let mut sessions = WorldSessions::new(client_ep);

            let mut handles_a = Vec::with_capacity(count_a);
            for _ in 0..count_a {
                let h = sessions
                    .open_session(addr_a.clone(), None)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("open A: {err}")))?;
                handles_a.push(h);
            }
            let mut handles_b = Vec::with_capacity(count_b);
            for _ in 0..count_b {
                let h = sessions
                    .open_session(addr_b.clone(), None)
                    .await
                    .map_err(|err| TestCaseError::fail(format!("open B: {err}")))?;
                handles_b.push(h);
            }

            prop_assert_eq!(sessions.endpoint_count(), 2);
            prop_assert_eq!(sessions.session_count(), count_a + count_b);

            // Closing every session on endpoint A leaves all endpoint B sessions live.
            for h in &handles_a {
                prop_assert!(sessions.close_session(*h));
                prop_assert!(!sessions.has_session(*h));
            }
            prop_assert_eq!(sessions.session_count(), count_b);
            for h in &handles_b {
                prop_assert!(sessions.has_session(*h));
                prop_assert!(sessions.session(*h).is_some());
            }

            sessions.close_all();
            prop_assert_eq!(sessions.endpoint_count(), 0);
            prop_assert_eq!(sessions.session_count(), 0);
            for h in handles_a.iter().chain(handles_b.iter()) {
                prop_assert!(!sessions.has_session(*h));
                prop_assert!(sessions.session(*h).is_none());
            }

            let _ = router_a.shutdown().await;
            let _ = router_b.shutdown().await;
            Ok(())
        })?;
    }
}
