//! The phone answers a world's `client.file.read` (#32203): a world
//! program asks for a file when the phone presses Tab, the host routes the
//! request to the phone's session only after the phone offered the
//! provider, the bridge checks it and hands the app the path's names, and
//! the app's bytes reach the guest as its result. A traversal path is
//! refused on the phone before the app sees it, a missing file comes back
//! with the app's stable code, and an empty offer stops requests at the
//! host.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use id_android_remote::file_read::{
    CLIENT_FILE_READ, FileReadProvider, FileReadStep, REFUSAL_NOT_FOUND,
};
use id_android_remote::provider::offer_providers_frame;
use id_android_remote::text_input::{RemoteKey, key_frame};
use id_android_remote::{RemoteSessionUpdate, RemoteWorldSession, join_world_session};
use id_worlds::world::{
    Participant, WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldProgram,
    WorldScopes,
};
use id_worlds::world_net::{WORLD_ALPN, WorldProtocol};
use id_worlds::world_session::WorldService;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct ReaderState {
    paths: Vec<&'static str>,
    pending: Option<(String, &'static str)>,
    asked: usize,
    results: Vec<Value>,
}

/// A world that asks the phone for the next path in its list each time
/// the phone presses Tab. A request is attributed to the session whose
/// input caused it, so the trigger is an `input` frame.
struct Reader {
    state: Arc<Mutex<ReaderState>>,
}

impl WorldProgram for Reader {
    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(Some("reader".to_owned()))
    }

    fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
        let mut state = self.state.lock().unwrap();
        match &event.kind {
            WorldEventKind::Input(bytes) if bytes.as_slice() == b"\t" => {
                let index = state.asked;
                if let Some(path) = state.paths.get(index).copied() {
                    state.asked += 1;
                    state.pending = Some((format!("read-{index}"), path));
                }
            }
            WorldEventKind::System { event } => {
                if let Ok(parsed) = serde_json::from_str::<Value>(event)
                    && parsed["cap"] == "result"
                {
                    if let Some((id, _)) = &state.pending
                        && parsed["id"] == *id
                    {
                        state.pending = None;
                    }
                    state.results.push(parsed);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn wants(&mut self) -> anyhow::Result<Option<String>> {
        let state = self.state.lock().unwrap();
        Ok(state.pending.as_ref().map(|(id, path)| {
            json!({"v": 1, "requests": [{"id": id, "cap": CLIENT_FILE_READ, "args": {"path": path}}]})
                .to_string()
        }))
    }
}

async fn loopback_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .expect("bind loopback Iroh endpoint")
}

/// Answer host requests as the app does, from `folder`, until the guest
/// holds `count` results; returns the paths the app was handed.
async fn answer_until(
    session: &mut RemoteWorldSession,
    provider: &mut FileReadProvider,
    folder: &BTreeMap<&str, &[u8]>,
    state: &Arc<Mutex<ReaderState>>,
    count: usize,
) -> Vec<String> {
    let mut handed = Vec::new();
    tokio::time::timeout(TIMEOUT, async {
        loop {
            if state.lock().unwrap().results.len() >= count {
                return;
            }
            match session.next_update().await.unwrap() {
                RemoteSessionUpdate::ProviderRequest(frame) => {
                    let reply = match provider.request(&frame, 1) {
                        FileReadStep::Reply(reply) => reply,
                        FileReadStep::Read(ask) => {
                            let path = ask.path();
                            let outcome = folder
                                .get(path.as_str())
                                .map(|bytes| bytes.to_vec())
                                .ok_or_else(|| REFUSAL_NOT_FOUND.to_owned());
                            handed.push(path);
                            provider.complete(&ask.nonce, outcome, 2).unwrap()
                        }
                    };
                    session.send_provider_frame(&reply).await.unwrap();
                }
                RemoteSessionUpdate::InputRefused(refusal) => panic!("refused: {refusal}"),
                _ => {}
            }
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "timed out waiting for {count} results; got {:?}",
            state.lock().unwrap().results
        )
    });
    handed
}

async fn press_tab(session: &mut RemoteWorldSession) {
    session
        .send_text_input_frame(&key_frame(RemoteKey::Tab).unwrap())
        .await
        .unwrap();
}

#[tokio::test]
async fn the_phone_answers_a_worlds_file_read_from_its_folder() {
    let state = Arc::new(Mutex::new(ReaderState {
        paths: vec![
            "notes/today.txt",
            "../secret",
            "notes/missing.txt",
            "notes/today.txt",
        ],
        ..ReaderState::default()
    }));
    // The operator's server ceiling must name the provider before any
    // world ceiling or grant can reach it, as in the native shell's e2e.
    let mut server_caps = id_worlds::world_caps::default_ceiling_names();
    server_caps.insert(CLIENT_FILE_READ.to_owned());
    let limits = WorldLimits {
        server_caps,
        ..WorldLimits::default()
    };
    let world = WorldHandle::spawn_with_program(
        WorldCore::new("lobby", limits).unwrap(),
        Box::new(Reader {
            state: state.clone(),
        }),
    );
    world
        .set_caps_ceiling(vec![CLIENT_FILE_READ.to_owned()])
        .await
        .unwrap();
    world
        .update_caps(vec![CLIENT_FILE_READ.to_owned()], Vec::new())
        .await
        .unwrap();
    let service = WorldService::new(world.clone(), Some("admin".to_owned()));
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

    // The folder the user picked, as the app would read it.
    let folder: BTreeMap<&str, &[u8]> = BTreeMap::from([("notes/today.txt", &b"buy milk"[..])]);

    // The user picks the folder: the phone offers the provider, and a
    // request from its own key press is answered with the file's bytes.
    let mut provider = FileReadProvider::default();
    provider.set_allowed(true);
    session
        .send_provider_frame(&offer_providers_frame(false, true).unwrap())
        .await
        .unwrap();
    press_tab(&mut session).await;
    let handed = answer_until(&mut session, &mut provider, &folder, &state, 1).await;
    assert_eq!(handed, ["notes/today.txt"]);
    let results = state.lock().unwrap().results.clone();
    assert_eq!(results[0]["ok"], true, "result: {}", results[0]);
    assert_eq!(
        results[0]["value"]["result_hex"], "627579206d696c6b",
        "result: {}",
        results[0]
    );

    // A traversal path is refused on the phone; the app never sees it.
    press_tab(&mut session).await;
    let handed = answer_until(&mut session, &mut provider, &folder, &state, 2).await;
    assert!(handed.is_empty());
    let results = state.lock().unwrap().results.clone();
    assert_eq!(results[1]["ok"], false, "result: {}", results[1]);
    assert_eq!(results[1]["reason"], "file_read_invalid_path");

    // A file the folder does not hold comes back with the app's code.
    press_tab(&mut session).await;
    let handed = answer_until(&mut session, &mut provider, &folder, &state, 3).await;
    assert_eq!(handed, ["notes/missing.txt"]);
    let results = state.lock().unwrap().results.clone();
    assert_eq!(results[2]["ok"], false, "result: {}", results[2]);
    assert_eq!(results[2]["reason"], "file_read_not_found");

    // The user stops file reads: the empty offer stops requests at the
    // host, which reports the provider unavailable without asking.
    provider.set_allowed(false);
    session
        .send_provider_frame(&offer_providers_frame(false, false).unwrap())
        .await
        .unwrap();
    press_tab(&mut session).await;
    answer_until(&mut session, &mut provider, &folder, &state, 4).await;
    let results = state.lock().unwrap().results.clone();
    assert_eq!(results[3]["ok"], false, "result: {}", results[3]);
    assert_eq!(results[3]["reason"], "provider_unavailable");
    assert_eq!(
        session
            .recorded_frames()
            .iter()
            .filter(|entry| entry["frame"]["type"] == "provider_request")
            .count(),
        3,
        "only the three offered requests reached the phone"
    );
}
