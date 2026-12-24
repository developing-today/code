//! The Android bridge lists a live world's records (#30665): a program
//! that projects records answers the bridge's `records` query, a key
//! prefix narrows the page, and the recording redacts the capability.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::time::Duration;

use id_android_remote::records::records_page;
use id_android_remote::{
    RECORDED_CAPABILITY_PLACEHOLDER, RemoteSessionUpdate, RemoteWorldSession, join_world_session,
};
use id_worlds::world::{
    Participant, WorldCore, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(30);

/// A world that presents one line and projects three records.
struct Scoreboard;

impl WorldProgram for Scoreboard {
    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(Some("scoreboard".to_owned()))
    }

    fn records(&mut self) -> anyhow::Result<Option<String>> {
        Ok(Some(
            json!({"score/ada": 3, "score/bo": 5, "round": {"number": 2}}).to_string(),
        ))
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

/// Read session updates until the host answers a records query.
async fn next_records(session: &mut RemoteWorldSession) -> Value {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            match session.next_update().await.unwrap() {
                RemoteSessionUpdate::Records(frame) => return frame,
                RemoteSessionUpdate::InputRefused(refusal) => panic!("refused: {refusal}"),
                _ => {}
            }
        }
    })
    .await
    .expect("the host answers the records query before the deadline")
}

#[tokio::test]
async fn the_bridge_lists_a_live_worlds_records() {
    let world = WorldHandle::spawn_with_program(
        WorldCore::new("lobby", WorldLimits::default()).unwrap(),
        Box::new(Scoreboard),
    );
    let service = WorldService::new(world.clone(), None);
    let host = loopback_endpoint().await;
    let _router = Router::builder(host.clone())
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
    let (_, capability) = world
        .issue("android-poc", WorldScopes::GUEST)
        .await
        .unwrap();
    let (mut session, _first) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr, Some("lobby"), capability.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the capability-authorized session succeeds");

    session
        .send_records_query(capability.expose(), None, None)
        .await
        .unwrap();
    let all = records_page(&next_records(&mut session).await, None).unwrap();
    let keys: Vec<&str> = all.rows.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(keys, vec!["round", "score/ada", "score/bo"]);
    assert_eq!(all.rows[0].value, "{\"number\":2}");

    session
        .send_records_query(capability.expose(), Some("score/"), None)
        .await
        .unwrap();
    let scores = records_page(&next_records(&mut session).await, Some("score/")).unwrap();
    let shown: Vec<(&str, &str)> = scores
        .rows
        .iter()
        .map(|row| (row.key.as_str(), row.value.as_str()))
        .collect();
    assert_eq!(shown, vec![("score/ada", "3"), ("score/bo", "5")]);

    // The recording never holds the capability.
    let queries: Vec<&Value> = session
        .recorded_frames()
        .iter()
        .filter(|entry| entry["frame"]["type"] == "records" && entry["from"] == "client")
        .collect();
    assert_eq!(queries.len(), 2);
    assert!(
        queries
            .iter()
            .all(|entry| entry["frame"]["capability"] == RECORDED_CAPABILITY_PLACEHOLDER)
    );
    assert!(
        !session
            .recorded_session_jsonl()
            .contains(capability.expose())
    );
    // The host's replies are recorded as sent, with no capability added.
    assert!(
        session
            .recorded_frames()
            .iter()
            .filter(|entry| entry["frame"]["type"] == "records" && entry["from"] == "server")
            .all(|entry| entry["frame"].get("capability").is_none())
    );
}
