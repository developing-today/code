//! The Android bridge resumes a dropped session from its last event
//! (#31398): the rejoin presents `after` and the last resume token, the
//! host replays only the chat the phone missed instead of a fresh
//! snapshot, and the kept chat log continues without a gap.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::time::Duration;

use id_android_remote::chat::ChatLog;
use id_android_remote::{
    RemoteSessionUpdate, RemoteWorldSession, join_world_session, join_world_session_from,
};
use id_worlds::world::{
    Participant, WorldCore, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use id_worlds::world_net::{WORLD_ALPN, WorldClient, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use serde_json::{Value, json};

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

/// Fold every server frame a session has recorded into `chat`, as the
/// app does when a session starts.
fn seed(chat: &mut ChatLog, session: &RemoteWorldSession) {
    for entry in session.recorded_frames() {
        if entry["from"] == "server" {
            chat.fold(&entry["frame"]);
        }
    }
}

/// Read `ann`'s stream until the host echoes its chat `text` back.
async fn wait_for_echo(ann: &mut WorldClient, text: &str) {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            let frame: Value = ann.recv_json().await.unwrap().unwrap();
            if frame["type"] == "event" && frame["event"]["kind"]["data"] == text {
                return;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for the echo of {text}"));
}

#[tokio::test]
async fn a_dropped_session_resumes_from_its_last_event() {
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
    let mut chat = ChatLog::default();
    seed(&mut chat, &session);

    // Another participant joins and says hello while the phone is there.
    let (_, ann_cap) = world.issue("ann", WorldScopes::GUEST).await.unwrap();
    let mut ann = WorldClient::connect(&client, addr.clone()).await.unwrap();
    ann.send_json(&json!({"type": "join", "capability": ann_cap.expose()}))
        .await
        .unwrap();
    assert_eq!(ann.recv_json().await.unwrap().unwrap()["type"], "snapshot");
    ann.send_json(&json!({"type": "chat", "text": "one"}))
        .await
        .unwrap();
    read_chat_until(&mut session, &mut chat, 1).await;

    // The phone drops; two more lines land while it is away.
    let point = session.resume_point().expect("the session applied history");
    drop(session);
    for text in ["two", "three"] {
        ann.send_json(&json!({"type": "chat", "text": text}))
            .await
            .unwrap();
        wait_for_echo(&mut ann, text).await;
    }

    // The rejoin presents the point and gets the missed lines replayed,
    // with no snapshot.
    let (mut resumed, _view) = tokio::time::timeout(
        TIMEOUT,
        join_world_session_from(
            &client,
            addr.clone(),
            Some("lobby"),
            phone_cap.expose(),
            Some(&point),
        ),
    )
    .await
    .expect("the bridge rejoins before the deadline")
    .expect("the resumed session succeeds");
    assert!(resumed.resumed());
    let join = resumed
        .recorded_frames()
        .iter()
        .find(|entry| entry["from"] == "client" && entry["frame"]["type"] == "join")
        .unwrap();
    assert_eq!(join["frame"]["after"], point.after);
    assert!(
        resumed
            .recorded_frames()
            .iter()
            .all(|entry| entry["frame"]["type"] != "snapshot")
    );
    seed(&mut chat, &resumed);
    read_chat_until(&mut resumed, &mut chat, 3).await;
    let texts: Vec<String> = chat.lines().into_iter().map(|line| line.text).collect();
    assert_eq!(texts, ["one", "two", "three"]);
    let point = resumed.resume_point().unwrap();
    drop(resumed);

    // A join with no point is a fresh start: a snapshot, not a resume.
    let (fresh, _view) = tokio::time::timeout(
        TIMEOUT,
        join_world_session(&client, addr, Some("lobby"), phone_cap.expose()),
    )
    .await
    .expect("the bridge joins before the deadline")
    .expect("the fresh session succeeds");
    assert!(!fresh.resumed());
    assert!(
        fresh
            .recorded_frames()
            .iter()
            .any(|entry| entry["frame"]["type"] == "snapshot")
    );
    assert!(fresh.resume_point().unwrap().after >= point.after);
}
