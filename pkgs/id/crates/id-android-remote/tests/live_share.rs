//! The Android bridge shares a live world with a friend (#32141): a
//! session that may delegate mints a narrower capability that joins, a
//! guest that may not gets a coded refusal while its session goes on, and
//! the recording never holds a capability.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::time::Duration;

use id_android_remote::share::{ShareKind, SharedCapability};
use id_android_remote::{
    RemoteInputRefusal, RemoteSessionUpdate, RemoteWorldSession, join_world_session,
};
use id_worlds::world::{
    Participant, WorldCore, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};

const TIMEOUT: Duration = Duration::from_secs(30);

/// A world that presents one line.
struct Porch;

impl WorldProgram for Porch {
    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(Some("porch".to_owned()))
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

fn now_ms() -> u64 {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

/// The host's answer to a share: the minted capability or a refusal.
async fn next_answer(
    session: &mut RemoteWorldSession,
) -> Result<SharedCapability, RemoteInputRefusal> {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            match session.next_update().await.unwrap() {
                RemoteSessionUpdate::Shared(shared) => return Ok(shared),
                RemoteSessionUpdate::InputRefused(refusal) => return Err(refusal),
                _ => {}
            }
        }
    })
    .await
    .expect("the host answers the share before the deadline")
}

#[tokio::test]
async fn a_delegating_session_shares_a_capability_that_joins() {
    let world = WorldHandle::spawn_with_program(
        WorldCore::new("lobby", WorldLimits::default()).unwrap(),
        Box::new(Porch),
    );
    let service = WorldService::new(world.clone(), None);
    let host = loopback_endpoint().await;
    let router = Router::builder(host.clone())
        .accept(WORLD_ALPN, WorldProtocol::new(service))
        .spawn();
    let addr = EndpointAddr::from_parts(
        host.id(),
        host.bound_sockets().iter().map(|socket| {
            let ip = if socket.ip().is_unspecified() {
                std::net::Ipv4Addr::LOCALHOST.into()
            } else {
                socket.ip()
            };
            TransportAddr::Ip(std::net::SocketAddr::new(ip, socket.port()))
        }),
    );
    let client = loopback_endpoint().await;
    let delegator_scopes = WorldScopes::from_names(["join", "chat", "input", "delegate"]).unwrap();
    let (_, delegator) = world.issue("ada", delegator_scopes).await.unwrap();
    let (_, guest) = world.issue("cy", WorldScopes::GUEST).await.unwrap();

    let (mut session, _first) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr.clone(), Some("lobby"), delegator.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the delegator's session succeeds");
    session
        .send_share(ShareKind::Play, "Bo", 24, now_ms())
        .await
        .unwrap();
    let shared = next_answer(&mut session).await.expect("the world mints it");
    assert_eq!(shared.display_name, "Bo");
    assert_ne!(shared.capability, delegator.expose());

    // The friend joins with what was shared.
    let friend = loopback_endpoint().await;
    tokio::time::timeout(
        TIMEOUT,
        join_world_session(&friend, addr.clone(), Some("lobby"), &shared.capability),
    )
    .await
    .expect("the friend joins before the deadline")
    .expect("the shared capability joins the world");

    // Neither capability is in the recording.
    let recorded = session.recorded_session_jsonl();
    assert!(!recorded.contains(delegator.expose()));
    assert!(!recorded.contains(&shared.capability));

    // A guest may not delegate: a coded refusal, and the session goes on.
    let (mut plain, _first) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr, Some("lobby"), guest.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the guest's session succeeds");
    plain
        .send_share(ShareKind::Watch, "Di", 1, now_ms())
        .await
        .unwrap();
    let refused = next_answer(&mut plain).await.expect_err("refused");
    assert_eq!(refused.event, "share");
    assert_eq!(refused.reason, "delegation denied");
    plain
        .send_share(ShareKind::Watch, "Di", 1, now_ms())
        .await
        .unwrap();
    assert_eq!(
        next_answer(&mut plain).await.expect_err("refused").event,
        "share"
    );
    router.shutdown().await.unwrap();
}
