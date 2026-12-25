//! The phone as a capability provider, v1 (#31492): a world program
//! asks for `client.notify`, the host routes the request to the phone's
//! session only after the phone offered the provider, the phone answers
//! with a `provider_reply`, and the guest gets its result. A
//! content-bearing hint is refused on the phone, and a withdrawn offer
//! stops requests at the host.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use id_android_remote::provider::{CLIENT_NOTIFY, NotifyHint, NotifyProvider, offer_frame};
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
struct NudgeState {
    pending: Option<(String, Value)>,
    asked: u32,
    results: Vec<Value>,
}

/// A world that asks the phone for a `client.notify` hint when the phone
/// presses Tab, and for a content-bearing one when it presses Escape. A
/// request is attributed to the session whose input caused it, so the
/// trigger is an `input` frame.
struct Nudger {
    state: Arc<Mutex<NudgeState>>,
}

impl WorldProgram for Nudger {
    fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
        Ok(Some("nudger".to_owned()))
    }

    fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
        let mut state = self.state.lock().unwrap();
        match &event.kind {
            WorldEventKind::Input(bytes) => {
                let args = match bytes.as_slice() {
                    b"\t" => json!({"head": event.sequence}),
                    b"\x1b" => json!({"text": "world content"}),
                    _ => return Ok(()),
                };
                state.asked += 1;
                let id = format!("nudge-{}", state.asked);
                state.pending = Some((id, args));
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
        Ok(state.pending.as_ref().map(|(id, args)| {
            json!({"v": 1, "requests": [{"id": id, "cap": CLIENT_NOTIFY, "args": args}]})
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

/// Answer host requests as the app does until the guest holds `count`
/// results; returns the hints the phone accepted on the way.
async fn answer_until(
    session: &mut RemoteWorldSession,
    provider: &mut NotifyProvider,
    state: &Arc<Mutex<NudgeState>>,
    count: usize,
) -> Vec<NotifyHint> {
    let mut hints = Vec::new();
    tokio::time::timeout(TIMEOUT, async {
        loop {
            if state.lock().unwrap().results.len() >= count {
                return;
            }
            // Each committed result reaches the phone as an event, so the
            // loop wakes to check; reads are never cancelled midway.
            match session.next_update().await.unwrap() {
                RemoteSessionUpdate::ProviderRequest(frame) => {
                    let (reply, hint) = provider.answer(&frame, 1);
                    session.send_provider_frame(&reply).await.unwrap();
                    hints.extend(hint);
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
    hints
}

#[tokio::test]
async fn the_phone_answers_a_worlds_notify_request() {
    let state = Arc::new(Mutex::new(NudgeState::default()));
    // The operator's server ceiling must name the provider before any
    // world ceiling or grant can reach it, as in the native shell's e2e.
    let mut server_caps = id_worlds::world_caps::default_ceiling_names();
    server_caps.insert(CLIENT_NOTIFY.to_owned());
    let limits = WorldLimits {
        server_caps,
        ..WorldLimits::default()
    };
    let world = WorldHandle::spawn_with_program(
        WorldCore::new("lobby", limits).unwrap(),
        Box::new(Nudger {
            state: state.clone(),
        }),
    );
    world
        .set_caps_ceiling(vec![CLIENT_NOTIFY.to_owned()])
        .await
        .unwrap();
    world
        .update_caps(vec![CLIENT_NOTIFY.to_owned()], Vec::new())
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

    // The user allows nudges: the phone offers the provider, then a
    // request from its own key press reaches it and completes the guest's ask.
    let mut provider = NotifyProvider::default();
    provider.set_allowed(true);
    session
        .send_provider_frame(&offer_frame(true).unwrap())
        .await
        .unwrap();
    session
        .send_text_input_frame(&key_frame(RemoteKey::Tab).unwrap())
        .await
        .unwrap();
    let hints = answer_until(&mut session, &mut provider, &state, 1).await;
    let results = state.lock().unwrap().results.clone();
    assert_eq!(results[0]["ok"], true, "result: {}", results[0]);
    assert_eq!(hints.len(), 1);
    assert!(hints[0].head.is_some());

    // A content-bearing hint is refused on the phone, in a stable code.
    session
        .send_text_input_frame(&key_frame(RemoteKey::Escape).unwrap())
        .await
        .unwrap();
    let hints = answer_until(&mut session, &mut provider, &state, 2).await;
    assert!(hints.is_empty());
    let results = state.lock().unwrap().results.clone();
    assert_eq!(results[1]["ok"], false, "result: {}", results[1]);
    assert_eq!(results[1]["error"], "cap_denied");
    assert_eq!(results[1]["reason"], "notify_content_forbidden");

    // The user turns nudges off: the empty offer stops requests at the
    // host, which reports the provider unavailable without asking.
    provider.set_allowed(false);
    session
        .send_provider_frame(&offer_frame(false).unwrap())
        .await
        .unwrap();
    session
        .send_text_input_frame(&key_frame(RemoteKey::Tab).unwrap())
        .await
        .unwrap();
    let hints = answer_until(&mut session, &mut provider, &state, 3).await;
    assert!(hints.is_empty());
    let results = state.lock().unwrap().results.clone();
    assert_eq!(results[2]["ok"], false, "result: {}", results[2]);
    assert_eq!(results[2]["reason"], "provider_unavailable");
    assert!(
        session
            .recorded_frames()
            .iter()
            .filter(|entry| entry["frame"]["type"] == "provider_request")
            .count()
            == 2,
        "only the two offered requests reached the phone"
    );
}
