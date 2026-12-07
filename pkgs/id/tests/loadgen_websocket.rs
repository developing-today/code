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
//!
//! The `garbage` modifier (step 4) runs #5892 scenario row 2 on this
//! surface with the catalogue's world-session profile: an open-loop
//! [`GarbageStream`] of `info` frames, one in ten invalid (truncated,
//! not JSON, unknown type, one byte over `MAX_FRAME_BYTES`) and the
//! two in-cap boundary sizes, across 64 sessions at 128 frames/s for
//! 30 seconds. It asserts each frame's documented answer, a 5-second
//! canary throughout, no session dropped, nothing journaled, and
//! `healthy_within` the 30-second recovery window.

#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::loadgen::{
    Actor, Corpus, ErrorClass, GarbageCase, GarbageStream, MixTable, OfferedInput,
    OfferedLoadCounts, OpError, OpKind, OpenLoopSchedule, RunSpec, Scale, Surface, Target,
    Workload, healthy_within, pad_json_to, run,
};
use futures_util::stream::SplitStream;
use futures_util::{SinkExt, StreamExt};
use id::frames::MAX_FRAME_BYTES;
use id::web::world_ws::{HeldHttpsSessions, WorldWebState, world_routes};
use id::world::{JoinCapability, WorldCore, WorldHandle, WorldLimits, WorldScopes};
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

/// Issue a guest capability, open `/ws/world`, join, and wait for
/// the snapshot. Returns the joined socket and the capability text the
/// session's later frames carry.
async fn join(
    world: WorldHandle,
    addr: SocketAddr,
    name: String,
) -> Result<(Socket, String), OpError> {
    let (_, capability) = world
        .issue(name, WorldScopes::GUEST)
        .await
        .map_err(|error| OpError::Failed(format!("issue capability: {error}")))?;
    let capability = capability.expose().to_owned();
    let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
        .await
        .map_err(|error| OpError::Rejected {
            class: ErrorClass::Transport,
            message: format!("connect: {error}"),
        })?;
    let join = serde_json::json!({
        "type": "join",
        "capability": capability,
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
    Ok((socket, capability))
}

impl Target<WsSession> for WsFixture {
    fn connect(&mut self, seed: u64, actor: &Actor) -> Result<WsSession, OpError> {
        let world = self.world.clone();
        let addr = self.addr;
        let name = format!("loadgen-{seed:x}-{}", actor.index);
        let (socket, _) = self.runtime.block_on(join(world, addr, name))?;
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

// ---------------------------------------------------------------------
// The `garbage` modifier (record §3, implementation order step 4):
// #5892 scenario row 2 for the world WebSocket.
// ---------------------------------------------------------------------

/// The catalogue's world-session profile (#5892 "Fixed initial
/// fixture profiles", world sessions and world WebSocket row): 64
/// sessions, 128 frames/s offered open-loop, 1 in 10 invalid, frame
/// sizes `M - 1`, `M`, `M + 1` with `M = MAX_FRAME_BYTES`, a 5-second
/// canary deadline, a 30-second attack and a 30-second recovery
/// window. Literal values, recorded here, never inferred per run.
const GARBAGE_SESSIONS: u32 = 64;
const GARBAGE_RATE_PER_SEC: f64 = 128.0;
const GARBAGE_ATTACK: Duration = Duration::from_secs(30);
const GARBAGE_RECOVERY: Duration = Duration::from_secs(30);
const CANARY_DEADLINE: Duration = Duration::from_secs(5);
const CANARY_INTERVAL: Duration = Duration::from_secs(1);

/// The `info` frame: a valid read-only RPC answered to its sender
/// alone (`module_info`), so each session's answers arrive in the
/// order its frames were sent and nothing is journaled.
fn info_frame(capability: &str) -> String {
    serde_json::json!({ "type": "info", "capability": capability }).to_string()
}

/// Render one offered input in the world WebSocket's framing.
fn render(
    input: OfferedInput,
    capability: &str,
    corpus: &Corpus,
    actor: u32,
    index: u64,
) -> String {
    let valid = info_frame(capability);
    match input {
        OfferedInput::Valid => valid,
        OfferedInput::ValidAtSize(len) => pad_json_to(&valid, len).unwrap(),
        OfferedInput::Invalid(GarbageCase::Truncated) => valid[..valid.len() / 2].to_owned(),
        OfferedInput::Invalid(GarbageCase::NotEncoded) => {
            format!("loadgen garbage {}", corpus.text(actor, index, 16))
        }
        OfferedInput::Invalid(GarbageCase::UnknownOperation) => {
            serde_json::json!({ "type": "loadgen_garbage", "capability": capability }).to_string()
        }
        OfferedInput::Invalid(GarbageCase::AboveCap) => {
            pad_json_to(&valid, MAX_FRAME_BYTES + 1).unwrap()
        }
    }
}

/// The refusal the world session documents for each invalid case:
/// over-cap text is "world frame is too large"; text that is not a
/// client frame is "invalid world frame". Both keep the session open.
fn expected_refusal(case: GarbageCase) -> &'static str {
    match case {
        GarbageCase::AboveCap => "world frame is too large",
        GarbageCase::Truncated | GarbageCase::NotEncoded | GarbageCase::UnknownOperation => {
            "invalid world frame"
        }
    }
}

/// Shared by the attackers' writers and readers: per session, the
/// inputs sent and not yet answered in send order (a session answers
/// its own frames in order), plus the run's tallies.
#[derive(Default)]
struct Ledger {
    pending: Vec<VecDeque<OfferedInput>>,
    counts: OfferedLoadCounts,
    answered: u64,
    misjudged_examples: Vec<String>,
    sessions_closed: u32,
}

impl Ledger {
    fn settle(&mut self, slot: usize, answer: Result<(), String>) {
        let Some(input) = self.pending[slot].pop_front() else {
            self.misjudged_examples
                .push(format!("answer with nothing outstanding: {answer:?}"));
            self.counts.misjudged += 1;
            return;
        };
        self.answered += 1;
        match (input, answer) {
            (OfferedInput::Invalid(case), Err(message)) if message == expected_refusal(case) => {
                self.counts.rejected += 1;
                *self.counts.rejected_by_case.entry(case).or_default() += 1;
            }
            (OfferedInput::Valid | OfferedInput::ValidAtSize(_), Ok(())) => {
                self.counts.admitted += 1;
            }
            (input, answer) => {
                self.counts.misjudged += 1;
                if self.misjudged_examples.len() < 8 {
                    self.misjudged_examples
                        .push(format!("{input:?} -> {answer:?}"));
                }
            }
        }
    }
}

/// Read one attacker's socket: every `module_info` or `error` frame
/// settles the oldest outstanding input; anything else (pings, the
/// world's own pushes) is not an answer.
async fn read_answers(mut stream: SplitStream<Socket>, slot: usize, ledger: Arc<Mutex<Ledger>>) {
    while let Some(message) = stream.next().await {
        let text = match message {
            Ok(Message::Text(text)) => text,
            Ok(_) => continue,
            Err(_) => break,
        };
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let answer = match frame.get("type").and_then(serde_json::Value::as_str) {
            Some("module_info") => Ok(()),
            Some("error") => Err(frame
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned()),
            _ => continue,
        };
        ledger.lock().unwrap().settle(slot, answer);
    }
    ledger.lock().unwrap().sessions_closed += 1;
}

/// The canary of scenario row 2: one valid `info` per second on its
/// own session for the whole attack, each answered within the
/// 5-second deadline. Returns the slowest answer.
async fn run_canary(
    mut socket: Socket,
    capability: String,
    until: Instant,
) -> Result<Duration, String> {
    let mut slowest = Duration::ZERO;
    let mut sent = 0_u32;
    while Instant::now() < until {
        let start = Instant::now();
        socket
            .send(Message::Text(info_frame(&capability).into()))
            .await
            .map_err(|error| format!("canary send {sent}: {error}"))?;
        let answered = tokio::time::timeout(
            CANARY_DEADLINE,
            await_frame(&mut socket, "canary module_info", |_, frame| {
                frame.get("type").and_then(serde_json::Value::as_str) == Some("module_info")
            }),
        )
        .await;
        match answered {
            Ok(Ok(())) => slowest = slowest.max(start.elapsed()),
            Ok(Err(error)) => return Err(format!("canary {sent}: {error}")),
            Err(elapsed) => {
                return Err(format!(
                    "canary {sent} missed {CANARY_DEADLINE:?}: {elapsed}"
                ));
            }
        }
        sent += 1;
        tokio::time::sleep_until((start + CANARY_INTERVAL).into()).await;
    }
    if sent == 0 {
        return Err("the canary never ran".to_owned());
    }
    Ok(slowest)
}

async fn current_sequence(world: &WorldHandle, observer: &JoinCapability) -> u64 {
    world
        .snapshot(observer.clone())
        .await
        .unwrap()
        .current_sequence
}

#[test]
fn garbage_frames_are_refused_at_the_boundary_while_the_canary_and_recovery_hold() {
    let mut fixture = WsFixture::start();
    let seed = 0x5892;
    let corpus = Corpus::new(seed);
    let stream = GarbageStream {
        seed,
        invalid_every: 10,
        cap: MAX_FRAME_BYTES,
        // The boundary sizes once each per second of offers.
        boundary_period: 128,
    };
    let schedule = OpenLoopSchedule {
        rate_per_sec: GARBAGE_RATE_PER_SEC,
        duration: GARBAGE_ATTACK,
    };
    let world = fixture.world.clone();
    let addr = fixture.addr;

    let (offered, counts, examples, closed, canary, lateness, sequences) =
        fixture.runtime.block_on(async move {
            let (_, observer) = world
                .issue("loadgen-observer".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            let ledger = Arc::new(Mutex::new(Ledger {
                pending: vec![VecDeque::new(); usize::try_from(GARBAGE_SESSIONS).unwrap()],
                ..Ledger::default()
            }));
            let mut writers = Vec::new();
            let mut readers = Vec::new();
            let mut capabilities = Vec::new();
            for index in 0..GARBAGE_SESSIONS {
                let actor = Actor::derive(seed, index);
                let (socket, capability) =
                    join(world.clone(), addr, format!("loadgen-garbage-{index}"))
                        .await
                        .unwrap();
                let (mut sink, read) = socket.split();
                let slot = usize::try_from(index).unwrap();
                readers.push(tokio::spawn(read_answers(read, slot, ledger.clone())));
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
                writers.push(tx);
                capabilities.push((actor.index, capability));
                tokio::spawn(async move {
                    while let Some(frame) = rx.recv().await {
                        if sink.send(Message::Text(frame.into())).await.is_err() {
                            break;
                        }
                    }
                    let _ = sink.close().await;
                });
            }
            let (canary_socket, canary_capability) =
                join(world.clone(), addr, "loadgen-canary".to_owned())
                    .await
                    .unwrap();
            let before = current_sequence(&world, &observer).await;

            // The attack phase: offers go out on schedule whatever the
            // answers are; a writer per session keeps one slow socket
            // from delaying the schedule.
            let start = Instant::now();
            let canary = tokio::spawn(run_canary(
                canary_socket,
                canary_capability,
                start + GARBAGE_ATTACK,
            ));
            let mut lateness = Duration::ZERO;
            let sessions = u64::from(GARBAGE_SESSIONS);
            for offer in 0..schedule.offers() {
                let due = start + schedule.due_at(offer);
                tokio::time::sleep_until(due.into()).await;
                lateness = lateness.max(due.elapsed());
                let slot = usize::try_from(offer % sessions).unwrap();
                let (actor, capability) = &capabilities[slot];
                let input = stream.input_at(offer);
                let frame = render(input, capability, &corpus, *actor, offer);
                {
                    let mut ledger = ledger.lock().unwrap();
                    ledger.pending[slot].push_back(input);
                    ledger.counts.offered += 1;
                }
                writers[slot].send(frame).unwrap();
            }

            // Drain: every offer is answered, or the deadline says how
            // many were not.
            let drain_until = Instant::now() + FRAME_DEADLINE;
            while ledger.lock().unwrap().answered < schedule.offers()
                && Instant::now() < drain_until
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let canary = canary.await.unwrap();
            let after = current_sequence(&world, &observer).await;

            let (counts, examples, closed) = {
                let mut ledger = ledger.lock().unwrap();
                let unanswered = schedule.offers() - ledger.answered;
                ledger.counts.unanswered = unanswered;
                (
                    ledger.counts.clone(),
                    ledger.misjudged_examples.clone(),
                    ledger.sessions_closed,
                )
            };
            drop(writers);
            for reader in readers {
                reader.abort();
            }
            (
                schedule.offers(),
                counts,
                examples,
                closed,
                canary,
                lateness,
                (before, after),
            )
        });

    println!("{}", counts.summary_line());
    println!(
        "loadgen-garbage sessions={GARBAGE_SESSIONS} rate_per_sec={GARBAGE_RATE_PER_SEC} attack_secs={} max_offer_lateness_us={} canary_slowest_us={}",
        GARBAGE_ATTACK.as_secs(),
        lateness.as_micros(),
        canary.as_ref().map_or(0, Duration::as_micros),
    );

    // Every offer went out and was answered, each the right way.
    assert_eq!(counts.offered, offered);
    assert_eq!(counts.unanswered, 0, "{counts:?}");
    assert_eq!(counts.misjudged, 0, "{counts:?} {examples:?}");
    assert_eq!(counts.admitted + counts.rejected, offered);
    assert_eq!(counts.rejected, offered / 10, "{counts:?}");
    for case in GarbageCase::ALL {
        assert!(
            counts.rejected_by_case.get(&case).copied().unwrap_or(0) > 0,
            "{} was never refused: {counts:?}",
            case.name()
        );
    }
    // Refusal kept the sessions: no attacker was disconnected.
    assert_eq!(closed, 0, "the server closed attacker sessions");
    // Nothing the attack sent was journaled.
    assert_eq!(sequences.0, sequences.1, "garbage mutated the world");
    // The concurrent canary answered within its deadline throughout.
    let slowest = canary.unwrap();
    assert!(slowest < CANARY_DEADLINE, "{slowest:?}");

    // Recovery (record §5 `healthy_within`): a fresh session joins and
    // its valid frame is answered inside the window.
    let world = fixture.world.clone();
    let recovered = healthy_within(GARBAGE_RECOVERY, Duration::from_millis(200), || {
        fixture.runtime.block_on(async {
            let (mut socket, capability) =
                join(world.clone(), addr, "loadgen-recovery".to_owned()).await?;
            socket
                .send(Message::Text(info_frame(&capability).into()))
                .await
                .map_err(|error| OpError::Rejected {
                    class: ErrorClass::Transport,
                    message: format!("send recovery info: {error}"),
                })?;
            await_frame(&mut socket, "recovery module_info", |_, frame| {
                frame.get("type").and_then(serde_json::Value::as_str) == Some("module_info")
            })
            .await?;
            let _ = socket.close(None).await;
            Ok(())
        })
    });
    assert!(recovered.is_ok(), "{recovered:?}");
    fixture.shutdown();
}
