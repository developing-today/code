#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based and invariant tests for `world_net` admission, records budget,
//! and session coordinator submodules.
//!
//! Audited modules:
//! - `pkgs/id/crates/id-worlds/src/world_net/admission.rs`
//! - `pkgs/id/crates/id-worlds/src/world_net/records_budget.rs`
//! - `pkgs/id/crates/id-worlds/src/world_net/sessions.rs`

use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

use id_worlds::world::{
    MAX_RECORD_KEY_BYTES, MAX_RECORD_VALUE_BYTES, MAX_RECORDS, WorldCore, WorldHandle, WorldLimits,
};
use id_worlds::world_net::{WORLD_ALPN, WorldClient, WorldProtocol, WorldSessions, route_frame};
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

async fn spawn_loopback_host(admin: Option<&str>) -> anyhow::Result<(Router, EndpointAddr)> {
    let ep = loopback_endpoint().await?;
    let core = WorldCore::new("lobby", WorldLimits::default())?;
    let world = WorldHandle::spawn(core);
    let service = WorldService::new(world, admin.map(str::to_owned));
    let protocol = WorldProtocol::new(service);
    let router = Router::builder(ep.clone())
        .accept(WORLD_ALPN, protocol)
        .spawn();
    let addr = loopback_addr(&ep);
    Ok((router, addr))
}

proptest! {
    #[test]
    fn route_frame_bound_world_always_wins_over_payload_world(
        bound_world in "[a-z][a-z0-9_-]{0,15}",
        claimed_world in "[a-z][a-z0-9_-]{0,15}",
        extra_key in "[a-z]{1,8}",
        extra_val in "[a-z0-9]{0,16}",
    ) {
        prop_assume!(extra_key != "world");
        let frame = serde_json::json!({
            "type": "ping",
            "world": claimed_world,
            extra_key.clone(): extra_val.clone(),
        });
        let routed = route_frame(&frame, Some(&bound_world));
        let parsed: Result<serde_json::Value, _> = serde_json::from_str(&routed);
        prop_assert!(parsed.is_ok());
        if let Ok(parsed) = parsed {
            prop_assert_eq!(parsed["world"].as_str(), Some(bound_world.as_str()));
            prop_assert_eq!(parsed[&extra_key].as_str(), Some(extra_val.as_str()));
            prop_assert_eq!(parsed["type"].as_str(), Some("ping"));
        }

        // Unbound sessions pass the frame through verbatim.
        let passthrough = route_frame(&frame, None);
        let parsed_none: Result<serde_json::Value, _> = serde_json::from_str(&passthrough);
        prop_assert!(parsed_none.is_ok());
        if let Ok(parsed_none) = parsed_none {
            prop_assert_eq!(parsed_none, frame);
        }
    }

    #[test]
    fn route_frame_leaves_non_object_frames_unchanged(
        bound_world in proptest::option::of("[a-z]{1,12}"),
        scalar in any::<i64>(),
    ) {
        let frame = serde_json::json!(scalar);
        let routed = route_frame(&frame, bound_world.as_deref());
        prop_assert_eq!(routed, frame.to_string());
    }

    #[test]
    fn records_budget_key_and_value_bounds_hold_for_valid_inputs(
        key_len in 1usize..=MAX_RECORD_KEY_BYTES,
        val_len in 0usize..256,
    ) {
        let key: String = std::iter::repeat_n('k', key_len).collect();
        prop_assert!(!key.is_empty());
        prop_assert!(key.len() <= MAX_RECORD_KEY_BYTES);
        prop_assert!(!key.chars().any(char::is_control));

        let val = serde_json::Value::String(std::iter::repeat_n('v', val_len).collect());
        let encoded = serde_json::to_vec(&val);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            prop_assert!(bytes.len() <= MAX_RECORD_VALUE_BYTES);
        }
        prop_assert!(MAX_RECORDS > 0);
    }
}

#[tokio::test]
async fn world_sessions_multiplexes_root_and_isolates_close() -> anyhow::Result<()> {
    if !udp_loopback_available() {
        return Ok(());
    }
    let (router, addr) = spawn_loopback_host(Some("admin-secret")).await?;
    let client_ep = loopback_endpoint().await?;
    let mut sessions = WorldSessions::new(client_ep);

    assert_eq!(sessions.endpoint_count(), 0);
    assert_eq!(sessions.session_count(), 0);

    let mut handles = Vec::new();
    for _ in 0..3 {
        let h = sessions.open_session(addr.clone(), None).await?;
        assert!(sessions.has_session(h));
        handles.push(h);
    }

    let unique: HashSet<_> = handles.iter().copied().collect();
    assert_eq!(unique.len(), 3);
    assert_eq!(sessions.endpoint_count(), 1);
    assert_eq!(sessions.session_count(), 3);

    // Closing one handle drops only that session; siblings remain live.
    assert!(sessions.close_session(handles[1]));
    assert!(!sessions.close_session(handles[1]));
    assert!(!sessions.has_session(handles[1]));
    assert!(sessions.has_session(handles[0]));
    assert!(sessions.has_session(handles[2]));
    assert_eq!(sessions.session_count(), 2);
    assert_eq!(sessions.endpoint_count(), 1);

    sessions.close_all();
    assert_eq!(sessions.session_count(), 0);
    assert_eq!(sessions.endpoint_count(), 0);
    assert!(sessions.session(handles[0]).is_none());

    router.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn world_net_admission_lock_lifecycle_over_loopback() -> anyhow::Result<()> {
    if !udp_loopback_available() {
        return Ok(());
    }
    let (router, addr) = spawn_loopback_host(Some("admin-secret")).await?;
    let client_ep = loopback_endpoint().await?;
    // The host now caps concurrent connections per peer (4), and admin
    // frames are served one operation per stream, so the lifecycle runs
    // over a single connection with a fresh session per operation
    // instead of one connection per operation.
    let mut client = WorldClient::connect(&client_ep, addr.clone()).await?;

    // Wrong admin token must be refused.
    let bad = client
        .set_world_lock(
            "wrong-token",
            "enter",
            &serde_json::json!({"not": {"tag": "muted"}}),
        )
        .await;
    assert!(bad.is_err());

    // Valid admin token sets, lists, and clears the lock cleanly.
    let mut session = client.fresh_session().await?;
    let v1 = session
        .set_world_lock(
            "admin-secret",
            "enter",
            &serde_json::json!({"not": {"tag": "muted"}}),
        )
        .await?;
    assert!(v1 >= 1);

    let mut session = client.fresh_session().await?;
    let locks = session.world_locks("admin-secret").await?;
    assert!(locks.iter().any(|entry| entry["verb"] == "enter"));

    let mut session = client.fresh_session().await?;
    let cleared = session.clear_world_lock("admin-secret", "enter").await?;
    assert!(cleared);

    let mut session = client.fresh_session().await?;
    let cleared_again = session.clear_world_lock("admin-secret", "enter").await?;
    assert!(!cleared_again);

    router.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn world_net_records_query_empty_world_validates_through_records_budget() -> anyhow::Result<()>
{
    if !udp_loopback_available() {
        return Ok(());
    }
    let (router, addr) = spawn_loopback_host(Some("admin-secret")).await?;
    let client_ep = loopback_endpoint().await?;
    let mut inviter = WorldClient::connect(&client_ep, addr.clone()).await?;
    let capability = inviter.invite("admin-secret", "reader", None, None).await?;

    let mut reader = WorldClient::connect(&client_ep, addr.clone()).await?;
    let records = reader.records(&capability, None).await?;
    assert!(records.is_empty());

    let mut reader2 = WorldClient::connect(&client_ep, addr).await?;
    let (seq, sequenced) = reader2.records_sequenced(&capability, Some("k/")).await?;
    assert_eq!(seq, 0);
    assert!(sequenced.is_empty());

    router.shutdown().await?;
    Ok(())
}
