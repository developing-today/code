//! The Android bridge reads and sends world chat against a live host
//! (#30232): a second participant's message reaches the bridge as an
//! `event`, the chat log names its sender, and the bridge's own line,
//! sent as a contract-checked `chat` frame, comes back the same way.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::time::Duration;

use id_android_remote::chat::{ChatLog, chat_frame};
use id_android_remote::{RemoteSessionUpdate, RemoteWorldSession, join_world_session};
use id_worlds::world::{
    Participant, WorldCore, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use id_worlds::world_net::{WORLD_ALPN, WorldClient, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use serde_json::json;

const TIMEOUT: Duration = Duration::from_secs(30);

/// A world that presents one line of text: a join waits for a view, and
/// the host keeps chat itself, out of the program.
struct Lobby;

impl WorldProgram for Lobby {
    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(Some("lobby".to_owned()))
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

/// Fold session updates into `chat` until it shows `count` lines.
async fn read_chat_until(session: &mut RemoteWorldSession, chat: &mut ChatLog, count: usize) {
    tokio::time::timeout(TIMEOUT, async {
        while chat.lines().len() < count {
            match session.next_update().await.unwrap() {
                RemoteSessionUpdate::Event(frame) => {
                    chat.fold(&frame);
                }
                RemoteSessionUpdate::InputRefused(refusal) => panic!("refused: {refusal}"),
                _ => {}
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {count} chat lines"));
}

#[tokio::test]
async fn the_bridge_reads_and_sends_world_chat() {
    let world = WorldHandle::spawn_with_program(
        WorldCore::new("lobby", WorldLimits::default()).unwrap(),
        Box::new(Lobby),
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

    let (_, phone_cap) = world
        .issue("android-poc", WorldScopes::GUEST)
        .await
        .unwrap();
    let (mut session, _first) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr.clone(), Some("lobby"), phone_cap.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the capability-authorized session succeeds");
    // The join's snapshot seeds the log, as the app does.
    let mut chat = ChatLog::default();
    for entry in session.recorded_frames() {
        if entry["from"] == "server" {
            chat.fold(&entry["frame"]);
        }
    }
    assert!(chat.lines().is_empty());

    // Another participant joins and says hello.
    let (_, ann_cap) = world.issue("ann", WorldScopes::GUEST).await.unwrap();
    let mut ann = WorldClient::connect(&client, addr).await.unwrap();
    ann.send_json(&json!({"type": "join", "capability": ann_cap.expose()}))
        .await
        .unwrap();
    let snapshot = ann.recv_json().await.unwrap().unwrap();
    assert_eq!(snapshot["type"], "snapshot");
    ann.send_json(&json!({"type": "chat", "text": "hello from ann"}))
        .await
        .unwrap();
    read_chat_until(&mut session, &mut chat, 1).await;
    let first = &chat.lines()[0];
    assert_eq!(first.text, "hello from ann");
    // ann joined after the phone's snapshot, so the log names them by id.
    assert!(first.who.starts_with('#'), "{first:?}");

    // The phone answers; its own line comes back named from the snapshot.
    let answer = chat_frame("hi ann").expect("a valid chat line");
    assert_eq!(session.send_queued_frame(&answer).await.unwrap(), "chat");
    read_chat_until(&mut session, &mut chat, 2).await;
    let second = &chat.lines()[1];
    assert_eq!(second.who, "android-poc");
    assert_eq!(second.text, "hi ann");

    // A line the world would refuse never leaves the phone.
    assert!(chat_frame("").is_err());
    assert!(
        session
            .recorded_frames()
            .iter()
            .any(|entry| entry["from"] == "client" && entry["frame"]["type"] == "chat")
    );
}
