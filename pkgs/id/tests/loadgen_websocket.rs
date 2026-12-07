//! The shared workload generator's `WebSocket` surface (#5891 record
//! §2, implementation order step 3; next slice of #5685 after #20445).
//!
//! [`WsFixture`] is the run-created server the #5894 record names: the
//! real world bridge (`id-web`'s `world_routes()` over a single-world
//! hub) served on an ephemeral loopback port, driven by
//! `tokio-tungstenite` clients, and torn down by the fixture. It
//! implements [`Target`] so the generator's scheduler drives it like
//! any other surface.
//!
//! What the application WebSocket protocol can express:
//!
//! - **`world_sync`** is one chat frame sent and its own `event` frame
//!   received back: WS frame out, session driver, world journal and
//!   broadcast, WS frame back (the `session_roundtrip_ws` bench's
//!   measured interval). Sends are paced below the world's default
//!   per-participant chat abuse bucket, outside the measured interval,
//!   so an honest run measures the carrier rather than the refusal
//!   path.
//! - Every other family (identity, capability checks, journal
//!   append/read/compact, blob put/get) has no frame on this protocol,
//!   so it is refused as [`OpError::Unsupported`] and recorded, never
//!   downgraded to a different operation (record §2).
//!
//! The control-only `host.sock` is not a workload target (#5685
//! decision of 2026-12-05).

#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use common::loadgen::{
    Actor, ErrorClass, MixTable, OpError, OpKind, RunSpec, Scale, Surface, Target, Workload, run,
};
use futures_util::{SinkExt, StreamExt};
use id::web::world_ws::{HeldHttpsSessions, WorldWebState, world_routes};
use id::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id::world_hub::WorldHub;
use id::world_session::WorldService;
use id_caps::abuse_terms::AbuseTerms;
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// How long one frame may take before the operation counts as a
/// timeout. Generous: the loopback round trip is milliseconds.
const FRAME_DEADLINE: Duration = Duration::from_secs(20);

/// The minimum gap between one participant's chat sends: the default
/// chat bucket's refill interval plus 25% headroom (the bench's
/// `chat_pacing` rule).
fn chat_interval() -> Duration {
    let terms = AbuseTerms::default().chat;
    let window_ms = u64::from(terms.window_secs) * 1_000;
    let refill_ms = window_ms.div_ceil(u64::from(terms.burst));
    Duration::from_millis(refill_ms + refill_ms.div_ceil(4))
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// One actor's live session on the WebSocket surface.
struct WsSession {
    actor: u32,
    socket: Socket,
    sent: u64,
    last_send: Option<Instant>,
}

/// The run-created loopback server and the client side of the
/// surface. Owns its runtime, so the synchronous [`Target`] contract
/// holds without the caller running one.
struct WsFixture {
    runtime: Runtime,
    addr: SocketAddr,
    world: WorldHandle,
    server: Option<tokio::task::JoinHandle<()>>,
    pace: Duration,
    /// Sessions connected and not yet disconnected; the teardown
    /// contract says every successful connect is disconnected once.
    open_sessions: u32,
}

impl WsFixture {
    fn start() -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (addr, world, server) = runtime.block_on(async {
            let world =
                WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
            let service = WorldService::new(world.clone(), Some("loadgen-admin".to_owned()));
            let app = world_routes().with_state(WorldWebState {
                hub: Some(WorldHub::single(service)),
                cookie_secure: false,
                https_sessions: HeldHttpsSessions::default(),
            });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let _ = axum::serve(listener, app).await;
            });
            (addr, world, server)
        });
        Self {
            runtime,
            addr,
            world,
            server: Some(server),
            pace: chat_interval(),
            open_sessions: 0,
        }
    }

    /// Stop serving and wait until the port refuses connections, so a
    /// caller can rely on the server being gone, not merely asked to go.
    fn shutdown(&mut self) {
        let Some(server) = self.server.take() else {
            return;
        };
        let addr = self.addr;
        self.runtime.block_on(async move {
            server.abort();
            let _ = server.await;
            let deadline = Instant::now() + FRAME_DEADLINE;
            while TcpStream::connect(addr).await.is_ok() {
                assert!(
                    Instant::now() < deadline,
                    "loopback server at {addr} still accepts connections after teardown"
                );
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
    }
}

impl Drop for WsFixture {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.abort();
        }
    }
}

fn error_frame(frame: &serde_json::Value) -> Option<OpError> {
    if frame.get("type").and_then(serde_json::Value::as_str) != Some("error") {
        return None;
    }
    let code = frame
        .get("code")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("unspecified");
    let message = frame
        .get("message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("error frame omitted its message");
    Some(OpError::Rejected {
        class: ErrorClass::Refused,
        message: format!("{code}: {message}"),
    })
}

/// Read text frames until one satisfies `done`; an `error` frame, a
/// closed socket or the deadline ends the wait with its class.
async fn await_frame(
    socket: &mut Socket,
    what: &str,
    done: impl Fn(&str, &serde_json::Value) -> bool,
) -> Result<(), OpError> {
    let wait = async {
        loop {
            let message = match socket.next().await {
                Some(Ok(message)) => message,
                Some(Err(error)) => {
                    return Err(OpError::Rejected {
                        class: ErrorClass::Transport,
                        message: format!("socket failed awaiting {what}: {error}"),
                    });
                }
                None => {
                    return Err(OpError::Rejected {
                        class: ErrorClass::Transport,
                        message: format!("socket closed awaiting {what}"),
                    });
                }
            };
            let Message::Text(text) = message else {
                continue; // pings, pongs and binary patch frames
            };
            let frame: serde_json::Value =
                serde_json::from_str(&text).map_err(|error| OpError::Rejected {
                    class: ErrorClass::Protocol,
                    message: format!("undecodable frame awaiting {what}: {error}"),
                })?;
            if let Some(error) = error_frame(&frame) {
                return Err(error);
            }
            if done(&text, &frame) {
                return Ok(());
            }
        }
    };
    tokio::time::timeout(FRAME_DEADLINE, wait)
        .await
        .map_err(|elapsed| OpError::Rejected {
            class: ErrorClass::Timeout,
            message: format!("no {what} within {FRAME_DEADLINE:?}: {elapsed}"),
        })?
}

impl Target<WsSession> for WsFixture {
    fn connect(&mut self, seed: u64, actor: &Actor) -> Result<WsSession, OpError> {
        let world = self.world.clone();
        let addr = self.addr;
        let name = format!("loadgen-{seed:x}-{}", actor.index);
        let socket = self.runtime.block_on(async move {
            let (_, capability) = world
                .issue(name, WorldScopes::GUEST)
                .await
                .map_err(|error| OpError::Failed(format!("issue capability: {error}")))?;
            let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
                .await
                .map_err(|error| OpError::Rejected {
                    class: ErrorClass::Transport,
                    message: format!("connect: {error}"),
                })?;
            let join = serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
                "after": null,
            });
            socket
                .send(Message::Text(join.to_string().into()))
                .await
                .map_err(|error| OpError::Rejected {
                    class: ErrorClass::Transport,
                    message: format!("send join: {error}"),
                })?;
            await_frame(&mut socket, "join snapshot", |_, frame| {
                frame.get("type").and_then(serde_json::Value::as_str) == Some("snapshot")
            })
            .await?;
            Ok::<_, OpError>(socket)
        })?;
        self.open_sessions += 1;
        Ok(WsSession {
            actor: actor.index,
            socket,
            sent: 0,
            last_send: None,
        })
    }

    fn execute(
        &mut self,
        session: &mut WsSession,
        op: OpKind,
        payload: &[u8],
    ) -> Result<Duration, OpError> {
        if op != OpKind::WorldSync {
            return Err(OpError::Unsupported(op));
        }
        let tag = payload.iter().take(8).fold(String::new(), |mut tag, byte| {
            let _ = write!(tag, "{byte:02x}");
            tag
        });
        let text = format!("loadgen a{} op{} {tag}", session.actor, session.sent);
        session.sent += 1;
        let pace = self.pace;
        let last_send = session.last_send;
        let socket = &mut session.socket;
        let (latency, sent_at) = self.runtime.block_on(async move {
            if let Some(last) = last_send {
                let ready = last + pace;
                if let Some(wait) = ready.checked_duration_since(Instant::now()) {
                    tokio::time::sleep(wait).await;
                }
            }
            let frame = serde_json::json!({ "type": "chat", "text": text });
            let start = Instant::now();
            socket
                .send(Message::Text(frame.to_string().into()))
                .await
                .map_err(|error| OpError::Rejected {
                    class: ErrorClass::Transport,
                    message: format!("send chat: {error}"),
                })?;
            await_frame(socket, "own chat event", |raw, frame| {
                frame.get("type").and_then(serde_json::Value::as_str) == Some("event")
                    && raw.contains(&text)
            })
            .await?;
            Ok::<_, OpError>((start.elapsed(), start))
        })?;
        session.last_send = Some(sent_at);
        Ok(latency)
    }

    fn disconnect(&mut self, session: WsSession) -> Result<(), OpError> {
        self.open_sessions -= 1;
        let mut socket = session.socket;
        self.runtime.block_on(async move {
            socket
                .close(None)
                .await
                .map_err(|error| OpError::Rejected {
                    class: ErrorClass::Transport,
                    message: format!("close: {error}"),
                })?;
            // Drain until the server's close completes the handshake.
            let drained = tokio::time::timeout(FRAME_DEADLINE, async {
                while let Some(Ok(_)) = socket.next().await {}
            })
            .await;
            drained.map_err(|elapsed| OpError::Rejected {
                class: ErrorClass::Timeout,
                message: format!("server did not complete the close handshake: {elapsed}"),
            })
        })
    }
}

fn workload(mix: MixTable, ops_per_actor: u64, warm_up_ops: u64) -> Workload {
    Workload {
        name: "ws-fixture".to_owned(),
        mix,
        ops_per_actor,
        warm_up_ops,
        payload_bytes: 32,
    }
}

#[test]
fn an_honest_world_sync_run_completes_over_the_loopback_websocket() {
    let mut fixture = WsFixture::start();
    let spec = RunSpec::honest(
        0x5685,
        workload(MixTable::single(OpKind::WorldSync), 4, 1),
        Scale::S0,
        Surface::WebSocket,
    );
    let summary = run(&mut fixture, &spec).unwrap();
    assert!(
        summary.header.contains("surface=websocket"),
        "{}",
        summary.header
    );
    assert!(summary.header.contains("scale=S0"), "{}", summary.header);
    // S0 is one connected client: four measured ops after one warm-up.
    assert_eq!(summary.ops, 4);
    assert_eq!(summary.errors, 0, "{:?}", summary.per_kind);
    let sync = summary.stats(OpKind::WorldSync);
    assert_eq!(sync.count, 4);
    assert!(
        sync.latencies
            .iter()
            .all(|latency| *latency > Duration::ZERO)
    );
    assert_eq!(fixture.open_sessions, 0, "every session was disconnected");
    fixture.shutdown();
}

#[test]
fn several_actors_each_join_with_their_own_capability() {
    let mut fixture = WsFixture::start();
    let mut spec = RunSpec::honest(
        0x5686,
        workload(MixTable::single(OpKind::WorldSync), 2, 0),
        Scale::S1,
        Surface::WebSocket,
    );
    // The S1 scale's 32 clients would make a slow unit test; three
    // actors show distinct per-actor sessions on one server.
    spec.actors = 3;
    let summary = run(&mut fixture, &spec).unwrap();
    assert_eq!(summary.ops, 6);
    assert_eq!(summary.errors, 0, "{:?}", summary.per_kind);
    assert_eq!(fixture.open_sessions, 0);
    fixture.shutdown();
}

#[test]
fn families_the_protocol_cannot_express_are_refused_not_downgraded() {
    let mut fixture = WsFixture::start();
    for kind in OpKind::ALL {
        if kind == OpKind::WorldSync {
            continue;
        }
        let spec = RunSpec::honest(
            7,
            workload(MixTable::single(kind), 1, 0),
            Scale::S0,
            Surface::WebSocket,
        );
        assert_eq!(
            run(&mut fixture, &spec).unwrap_err(),
            OpError::Unsupported(kind),
            "{}",
            kind.name()
        );
        // The refused actor's session was still torn down.
        assert_eq!(fixture.open_sessions, 0, "{}", kind.name());
    }
    fixture.shutdown();
}

#[test]
fn a_mixed_workload_stops_at_the_first_unsupported_family() {
    let mut fixture = WsFixture::start();
    // Op 0 is world_sync and op 1 blob_put, so the session is live
    // (one chat round trip measured) when blob_put is refused.
    let mix = MixTable::new(&[(OpKind::WorldSync, 1), (OpKind::BlobPut, 999)]).unwrap();
    let spec = RunSpec::honest(9, workload(mix, 2, 0), Scale::S0, Surface::WebSocket);
    let error = run(&mut fixture, &spec).unwrap_err();
    assert_eq!(error, OpError::Unsupported(OpKind::BlobPut));
    assert_eq!(fixture.open_sessions, 0);
    fixture.shutdown();
}

#[test]
fn the_fixture_tears_the_loopback_server_down() {
    let mut fixture = WsFixture::start();
    let addr = fixture.addr;
    assert!(
        fixture.runtime.block_on(TcpStream::connect(addr)).is_ok(),
        "the fixture serves on its loopback port"
    );
    fixture.shutdown();
    assert!(
        fixture.runtime.block_on(TcpStream::connect(addr)).is_err(),
        "the port refuses connections after teardown"
    );
    // A second shutdown is a no-op.
    fixture.shutdown();
}
