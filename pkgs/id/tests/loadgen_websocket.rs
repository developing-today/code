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
//!
//! The `churn` modifier runs scenario row 1 the same way: 64
//! maintained sessions while fresh sessions are offered at 128
//! attempts/s for 30 seconds (join then close, open then close, join
//! then drop). Below the shipped session bound every attempt is
//! admitted; the maintained sessions and the canary stay usable, and
//! the hub's live-session count returns to its pre-attack baseline.
//!
//! Scenario row 7, the legitimate-surge control, ramps honest chat and
//! `info` frames from `C_rate/2` to `C_rate` (32 to 64 operations/s)
//! over 30 seconds across 64 sessions, each participant under its chat
//! bucket. Nothing may be refused, every operation completes within
//! the 5-second `D_time` of when it was due, and afterwards the queues
//! drain and a fresh session is admitted.
//!
//! Scenario row 6, noisy-neighbour fairness, has one participant flood
//! chat at `2×C_rate` (128/s) for 30 seconds while a second sends
//! chat and `info` at `C_rate/10`. The flooder gets its chat bucket's
//! allowance and a refusal for the rest, keeping its session; the
//! neighbour completes every operation within `D_time`; afterwards
//! both chat again. The flooder's refusals carry code `rate_limited`,
//! and its refused chats do not count as world load (#20616), so the
//! host never sheds the neighbour's work for it.
//!
//! Scenario row 4, slow input, uses the world's one streaming input:
//! a builder's module upload. Two builders each begin an upload and
//! send one byte every 5 seconds, inside the 30-second idle window, so
//! they hold both upload slots. The upload deadline (the idle bound
//! plus the module's size at the slowest accepted rate) ends both
//! within `D_time` of it; meanwhile a third builder is refused as busy
//! and a guest canary keeps working; afterwards the third builder gets
//! a slot.
//!
//! Scenario row 5, quota exhaustion, runs against a fixture world whose
//! participant quota is 32. A delegator offers `attenuate` frames, each
//! minting one participant, at `2×C_rate` (128/s) for 30 seconds while
//! a canary below quota sends chat and `info` at `C_rate/10`. Exactly
//! the quota's headroom is admitted and every other offer is refused
//! within `D_time`; the admitted capabilities authorize and join, the
//! refused ones left no record (revoking one admitted participant frees
//! exactly one slot), the canary completes every operation, and the
//! queues drain and the sessions close within the bounded recovery period.
//!
//! Scenario row 3, expensive-operation amplification, installs a world
//! program whose every `input` costs 12 ms of actor time, so 64
//! inputs/s (`C_rate`) is most of one core and the offered `2×C_rate`
//! is over capacity. 16 sessions (`C_active`) offer `input` at 128/s
//! for 30 seconds while a canary sends `info` at `C_rate/10` (answered
//! directly, where a chat's event can give way to a snapshot once the
//! canary falls behind the flood's events), then chats once it ends.
//! The session answers each frame before it reads the next, so the
//! world's queued work stays at most one command per session; every
//! offer runs in the program or is refused with `capacity_overload`; the canary
//! completes within `D_time`; and afterwards the program is healthy,
//! the queues drain and the sessions close. The overload controller
//! refuses new guest work only while the host also has outbound
//! backlog, so a CPU-bound world answers the attacker late rather
//! than refusing it: the test records the attacker's latency and does
//! not hold it to `D_time` (a contract gap noted on #5685).

#![cfg(feature = "web")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::loadgen::{
    Actor, ChurnCase, ChurnStream, Corpus, ErrorClass, GarbageCase, GarbageStream, MixTable,
    OfferedInput, OfferedLoadCounts, OpError, OpKind, OpenLoopSchedule, RampSchedule, RunSpec,
    Scale, Surface, Target, Throughput, Workload, healthy_within, honest_throughput_at_least,
    no_wedge, pad_json_to, run, state_bounded,
};
use futures_util::stream::SplitStream;
use futures_util::{SinkExt, StreamExt};
use id::frames::MAX_FRAME_BYTES;
use id::web::world_ws::{HeldHttpsSessions, WorldWebState, world_routes};
use id::world::{
    JoinCapability, WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldProgram,
    WorldScopes,
};
use id::world_hub::{HubLimits, WorldHub};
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
    /// The served hub, kept for its live-session count (the churn
    /// scenario's "transient session resources").
    hub: WorldHub,
    server: Option<tokio::task::JoinHandle<()>>,
    pace: Duration,
    /// Sessions connected and not yet disconnected; the teardown
    /// contract says every successful connect is disconnected once.
    open_sessions: u32,
}

impl WsFixture {
    fn start() -> Self {
        Self::start_with(WorldLimits::default())
    }

    /// [`Self::start`] over a world with `limits`, for a scenario that
    /// needs an explicit fixture quota.
    fn start_with(limits: WorldLimits) -> Self {
        Self::start_with_world(move || WorldHandle::spawn(WorldCore::new("lobby", limits).unwrap()))
    }

    /// [`Self::start`] over the world `spawn` makes inside the fixture's
    /// runtime, for a scenario that needs its own world program.
    fn start_with_world(spawn: impl FnOnce() -> WorldHandle) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (addr, world, hub, server) = runtime.block_on(async {
            let world = spawn();
            let service = WorldService::new(world.clone(), Some("loadgen-admin".to_owned()));
            let hub = WorldHub::single(service);
            let app = world_routes().with_state(WorldWebState {
                hub: Some(hub.clone()),
                cookie_secure: false,
                https_sessions: HeldHttpsSessions::default(),
            });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let _ = axum::serve(listener, app).await;
            });
            (addr, world, hub, server)
        });
        Self {
            runtime,
            addr,
            world,
            hub,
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
    let socket = join_with(addr, &capability).await?;
    Ok((socket, capability))
}

/// Open `/ws/world` and join with an already-issued capability; one
/// capability may hold several sessions.
async fn join_with(addr: SocketAddr, capability: &str) -> Result<Socket, OpError> {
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
    Ok(socket)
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
fn render(input: OfferedInput, capability: &str, corpus: Corpus, actor: u32, index: u64) -> String {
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
const fn expected_refusal(case: GarbageCase) -> &'static str {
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
                *self.counts.rejected_by_case.entry(case.name()).or_default() += 1;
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
    probe_canary(&mut socket, capability, until).await
}

async fn probe_canary(
    socket: &mut Socket,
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
            await_frame(socket, "canary module_info", |_, frame| {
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

/// The honest co-tenant of record §5 `honest_throughput_at_least`:
/// valid `info` frames on its own session, closed-loop (each sent once
/// the last was answered), until `until`. Hands the socket back so the
/// caller decides when it closes.
async fn run_cotenant(
    mut socket: Socket,
    capability: String,
    until: Instant,
) -> (Socket, Result<Throughput, OpError>) {
    let start = Instant::now();
    let mut ops = 0_u64;
    while Instant::now() < until {
        if let Err(error) = socket
            .send(Message::Text(info_frame(&capability).into()))
            .await
        {
            let error = OpError::Rejected {
                class: ErrorClass::Transport,
                message: format!("co-tenant send {ops}: {error}"),
            };
            return (socket, Err(error));
        }
        let answered = tokio::time::timeout(
            CANARY_DEADLINE,
            await_frame(&mut socket, "co-tenant module_info", |_, frame| {
                frame.get("type").and_then(serde_json::Value::as_str) == Some("module_info")
            }),
        )
        .await;
        match answered {
            Ok(Ok(())) => ops += 1,
            Ok(Err(error)) => return (socket, Err(error)),
            Err(elapsed) => {
                let error = OpError::Rejected {
                    class: ErrorClass::Timeout,
                    message: format!("co-tenant {ops} missed {CANARY_DEADLINE:?}: {elapsed}"),
                };
                return (socket, Err(error));
            }
        }
    }
    let window = start.elapsed();
    (socket, Ok(Throughput { ops, window }))
}

/// How long the co-tenant runs alone to set its solo rate.
const COTENANT_SOLO: Duration = Duration::from_secs(5);

/// Record §5 `honest_throughput_at_least` for both scenarios: the
/// co-tenant keeps at least half its solo rate under attack (the
/// initial budget; #5897 tunes it).
const HONEST_FRACTION: f64 = 0.5;

/// Assert record §5 `honest_throughput_at_least` and print both rates.
fn assert_honest_throughput(
    solo: Result<Throughput, OpError>,
    under_attack: Result<Throughput, OpError>,
) {
    let solo = solo.expect("the co-tenant's solo run failed");
    let under_attack = under_attack.expect("the co-tenant failed under attack");
    let kept = honest_throughput_at_least(solo, under_attack, HONEST_FRACTION);
    println!(
        "loadgen-honest-throughput solo_ops={} solo_per_sec={:.1} attack_ops={} attack_per_sec={:.1} kept={kept:?}",
        solo.ops,
        solo.per_sec(),
        under_attack.ops,
        under_attack.per_sec(),
    );
    assert!(kept.is_ok(), "{kept:?}");
}

/// The honest probe of record §5 `healthy_within`: a fresh session
/// joins and its valid `info` frame is answered.
async fn probe_fresh_session(world: WorldHandle, addr: SocketAddr) -> Result<(), OpError> {
    // Each probe is a new participant: a retried probe must not reuse
    // a name the world has already issued.
    static PROBES: AtomicU64 = AtomicU64::new(0);
    let probe = PROBES.fetch_add(1, Ordering::Relaxed);
    let (mut socket, capability) = join(world, addr, format!("loadgen-recovery-{probe}")).await?;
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
}

/// Record §5 `state_bounded` for the garbage scenario: refused frames
/// are not retained, so the world holds no more than before.
const GARBAGE_STATE_BOUND: u64 = 0;

/// Record §5 `state_bounded` for the churn scenario: sessions joined
/// with already-issued capabilities and then closed add nothing the
/// world keeps.
const CHURN_STATE_BOUND: u64 = 0;

/// The probe interval `no_wedge` holds the queues empty for: one
/// canary interval.
const NO_WEDGE_PROBE: Duration = Duration::from_secs(1);

/// The world's queued work for record §5 `no_wedge`: commands
/// waiting on the world actor plus frames accepted for sending and
/// not yet delivered.
async fn queued_work(world: WorldHandle) -> Result<u64, OpError> {
    let metrics = world
        .metrics()
        .await
        .map_err(|error| OpError::Failed(format!("world metrics: {error}")))?;
    Ok(metrics.actor_queue_depth + metrics.outbound.queued_frames)
}

/// Assert record §5 `no_wedge` against the fixture's world.
fn assert_no_wedge(fixture: &WsFixture, drain_within: Duration) {
    let drained = no_wedge(
        drain_within,
        NO_WEDGE_PROBE,
        Duration::from_millis(20),
        || fixture.runtime.block_on(queued_work(fixture.world.clone())),
    );
    println!("loadgen-no-wedge drained={drained:?}");
    assert!(drained.is_ok(), "{drained:?}");
}

/// The world state record §5 `state_bounded` measures on this
/// surface: the full host view a joining client's snapshot is cut
/// from (participants and retained events), serialized, plus the
/// bytes accepted for sending and not yet delivered.
async fn state_footprint(world: WorldHandle) -> u64 {
    let (snapshot, _) = world.host_view().await.unwrap();
    let held = serde_json::to_vec(&snapshot).unwrap().len();
    let metrics = world.metrics().await.unwrap();
    u64::try_from(held).unwrap() + metrics.outbound.queued_bytes
}

/// Wait until the hub holds at most `sessions` live sessions, so a
/// measure taken next sees the attack's connections closed.
fn await_sessions_at_most(fixture: &WsFixture, sessions: u64, within: Duration) {
    let start = Instant::now();
    while live_sessions(&fixture.hub) > sessions {
        assert!(
            start.elapsed() < within,
            "{} sessions still live after {within:?}",
            live_sessions(&fixture.hub)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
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

    let (offered, counts, examples, closed, canary, lateness, sequences, footprint, honest) =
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
                readers.push(tokio::spawn(read_answers(read, slot, Arc::clone(&ledger))));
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
            // The honest co-tenant sets its solo rate before the attack.
            let (cotenant_socket, cotenant_capability) =
                join(world.clone(), addr, "loadgen-cotenant".to_owned())
                    .await
                    .unwrap();
            let (cotenant_socket, solo) = run_cotenant(
                cotenant_socket,
                cotenant_capability.clone(),
                Instant::now() + COTENANT_SOLO,
            )
            .await;
            let before = current_sequence(&world, &observer).await;
            let footprint = state_footprint(world.clone()).await;

            // The attack phase: offers go out on schedule whatever the
            // answers are; a writer per session keeps one slow socket
            // from delaying the schedule.
            let start = Instant::now();
            let cotenant = tokio::spawn(run_cotenant(
                cotenant_socket,
                cotenant_capability,
                start + GARBAGE_ATTACK,
            ));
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
                let frame = render(input, capability, corpus, *actor, offer);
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
            let (cotenant_socket, under_attack) = cotenant.await.unwrap();
            drop(cotenant_socket);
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
                footprint,
                (solo, under_attack),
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
            counts
                .rejected_by_case
                .get(case.name())
                .copied()
                .unwrap_or(0)
                > 0,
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
    // And the honest co-tenant kept its share of its solo rate.
    assert_honest_throughput(honest.0, honest.1);

    // Recovery (record §5 `healthy_within`): a fresh session joins and
    // its valid frame is answered inside the window.
    // The queues the attack filled drain and stay drained.
    assert_no_wedge(&fixture, GARBAGE_RECOVERY);
    // Once its connections close, the attack left no state behind
    // (record §5 `state_bounded`).
    await_sessions_at_most(&fixture, 0, GARBAGE_RECOVERY);
    let settled = fixture
        .runtime
        .block_on(state_footprint(fixture.world.clone()));
    let grown = state_bounded(footprint, settled, GARBAGE_STATE_BOUND);
    println!(
        "loadgen-state-bounded baseline_bytes={footprint} settled_bytes={settled} growth={grown:?}"
    );
    assert!(grown.is_ok(), "{grown:?}");
    let recovered = healthy_within(GARBAGE_RECOVERY, Duration::from_millis(200), || {
        fixture
            .runtime
            .block_on(probe_fresh_session(fixture.world.clone(), addr))
    });
    assert!(recovered.is_ok(), "{recovered:?}");
    fixture.shutdown();
}

// ---------------------------------------------------------------------
// The `churn` modifier (record §3, implementation order step 4):
// #5892 scenario row 1 for the world WebSocket.
// ---------------------------------------------------------------------

/// The catalogue's world-session profile for row 1: 64 maintained
/// valid sessions, fresh sessions offered open-loop at 128 attempts/s
/// for 30 seconds, a 5-second canary and a 30-second recovery window.
/// The hub's session bound is the shipped default
/// (`HubLimits::max_sessions`, 1,024); this profile stays below it, so
/// every attempt must be admitted and every refusal is a failure.
const CHURN_MAINTAINED: u32 = 64;
const CHURN_RATE_PER_SEC: f64 = 128.0;
const CHURN_ATTACK: Duration = Duration::from_secs(30);
const CHURN_RECOVERY: Duration = Duration::from_secs(30);
/// Churn attempts reuse this many guest capabilities, so the attack
/// is connection churn rather than participant growth (that is the
/// `exhaust` modifier's pressure). With the maintained sessions and
/// the canary it stays under the world's shipped participant limit
/// (`WorldLimits::participants`, 256), which this scenario does not
/// change.
const CHURN_CAPABILITY_POOL: usize = 128;

fn live_sessions(hub: &WorldHub) -> u64 {
    hub.capacity_metrics().sessions
}

/// One short-lived session. A refusal comes back as
/// [`ErrorClass::Refused`]; anything else that stops the lifecycle is
/// the failure's own class.
async fn churn_attempt(
    addr: SocketAddr,
    case: ChurnCase,
    capability: String,
) -> Result<(), OpError> {
    let (mut socket, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world"))
        .await
        .map_err(|error| OpError::Rejected {
            class: ErrorClass::Transport,
            message: format!("connect: {error}"),
        })?;
    if case != ChurnCase::OpenThenClose {
        let join = serde_json::json!({ "type": "join", "capability": capability, "after": null });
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
    }
    if case == ChurnCase::JoinThenDrop {
        drop(socket);
        return Ok(());
    }
    socket
        .close(None)
        .await
        .map_err(|error| OpError::Rejected {
            class: ErrorClass::Transport,
            message: format!("close: {error}"),
        })?;
    tokio::time::timeout(FRAME_DEADLINE, async {
        while let Some(Ok(_)) = socket.next().await {}
    })
    .await
    .map_err(|elapsed| OpError::Rejected {
        class: ErrorClass::Timeout,
        message: format!("server did not complete the close handshake: {elapsed}"),
    })
}

/// Drain one maintained session, counting the `info` answers it gets
/// and noting when the server ends it.
async fn drain_maintained(
    mut stream: SplitStream<Socket>,
    answers: Arc<AtomicU64>,
    closed: Arc<AtomicU64>,
) {
    while let Some(message) = stream.next().await {
        let text = match message {
            Ok(Message::Text(text)) => text,
            Ok(_) => continue,
            Err(_) => break,
        };
        if text.contains("\"module_info\"") {
            answers.fetch_add(1, Ordering::Relaxed);
        }
    }
    closed.fetch_add(1, Ordering::Relaxed);
}

#[test]
fn session_churn_leaves_maintained_sessions_and_the_canary_usable_and_returns_to_baseline() {
    let mut fixture = WsFixture::start();
    let seed = 0x5893;
    let stream = ChurnStream { seed };
    let schedule = OpenLoopSchedule {
        rate_per_sec: CHURN_RATE_PER_SEC,
        duration: CHURN_ATTACK,
    };
    let world = fixture.world.clone();
    let hub = fixture.hub.clone();
    let addr = fixture.addr;

    let outcome = fixture.runtime.block_on(async move {
        // The maintained sessions: joined, drained, probed at the end.
        let closed = Arc::new(AtomicU64::new(0));
        let mut maintained = Vec::new();
        for index in 0..CHURN_MAINTAINED {
            let (socket, capability) =
                join(world.clone(), addr, format!("loadgen-maintained-{index}"))
                    .await
                    .unwrap();
            let (sink, read) = socket.split();
            let answers = Arc::new(AtomicU64::new(0));
            let reader = tokio::spawn(drain_maintained(
                read,
                Arc::clone(&answers),
                Arc::clone(&closed),
            ));
            maintained.push((sink, capability, answers, reader));
        }
        let (canary_socket, canary_capability) =
            join(world.clone(), addr, "loadgen-canary".to_owned())
                .await
                .unwrap();
        // The honest co-tenant sets its solo rate before the attack
        // and stays connected through recovery, so the live-session
        // baseline counts it throughout.
        let (cotenant_socket, cotenant_capability) =
            join(world.clone(), addr, "loadgen-cotenant".to_owned())
                .await
                .unwrap();
        let (cotenant_socket, solo) = run_cotenant(
            cotenant_socket,
            cotenant_capability.clone(),
            Instant::now() + COTENANT_SOLO,
        )
        .await;
        let mut pool = Vec::with_capacity(CHURN_CAPABILITY_POOL);
        for index in 0..CHURN_CAPABILITY_POOL {
            let (_, capability) = world
                .issue(format!("loadgen-churn-{index}"), WorldScopes::GUEST)
                .await
                .unwrap();
            pool.push(capability.expose().to_owned());
        }
        let baseline = live_sessions(&hub);
        let footprint = state_footprint(world.clone()).await;

        // The attack phase: attempts start on schedule, each in its
        // own task, whatever the earlier ones are doing.
        let start = Instant::now();
        let canary = tokio::spawn(async move {
            let mut socket = canary_socket;
            let result = probe_canary(&mut socket, canary_capability, start + CHURN_ATTACK).await;
            (socket, result)
        });
        let cotenant = tokio::spawn(run_cotenant(
            cotenant_socket,
            cotenant_capability,
            start + CHURN_ATTACK,
        ));
        let mut attempts = Vec::new();
        let mut lateness = Duration::ZERO;
        let mut peak = baseline;
        for offer in 0..schedule.offers() {
            let due = start + schedule.due_at(offer);
            tokio::time::sleep_until(due.into()).await;
            lateness = lateness.max(due.elapsed());
            peak = peak.max(live_sessions(&hub));
            let case = stream.case_at(offer);
            let slot = usize::try_from(offer).unwrap() % CHURN_CAPABILITY_POOL;
            let capability = pool[slot].clone();
            attempts.push((case, tokio::spawn(churn_attempt(addr, case, capability))));
        }
        let mut counts = OfferedLoadCounts {
            offered: schedule.offers(),
            ..OfferedLoadCounts::default()
        };
        let mut failures = Vec::new();
        for (case, attempt) in attempts {
            match tokio::time::timeout(FRAME_DEADLINE, attempt).await {
                Ok(Ok(Ok(()))) => counts.admitted += 1,
                Ok(Ok(Err(error))) => {
                    if matches!(
                        error,
                        OpError::Rejected {
                            class: ErrorClass::Refused,
                            ..
                        }
                    ) {
                        counts.rejected += 1;
                        *counts.rejected_by_case.entry(case.name()).or_default() += 1;
                    } else {
                        counts.misjudged += 1;
                    }
                    if failures.len() < 8 {
                        failures.push(format!("{}: {error:?}", case.name()));
                    }
                }
                Ok(Err(join_error)) => {
                    counts.misjudged += 1;
                    failures.push(format!("{}: task failed: {join_error}", case.name()));
                }
                Err(_) => counts.unanswered += 1,
            }
        }
        // Both sessions count toward the baseline throughout recovery.
        let (_canary_socket, canary) = canary.await.unwrap();
        let (_cotenant_socket, under_attack) = cotenant.await.unwrap();

        // Recovery: the transient sessions are released.
        let recovery_start = Instant::now();
        let mut settled = live_sessions(&hub);
        while settled != baseline && recovery_start.elapsed() < CHURN_RECOVERY {
            tokio::time::sleep(Duration::from_millis(50)).await;
            settled = live_sessions(&hub);
        }
        let settled_after = recovery_start.elapsed();
        let footprint = (footprint, state_footprint(world.clone()).await);

        // Every maintained session still answers.
        let mut unusable = 0_u32;
        for (sink, capability, _, _) in &mut maintained {
            if sink
                .send(Message::Text(info_frame(capability).into()))
                .await
                .is_err()
            {
                unusable += 1;
            }
        }
        let probe_until = Instant::now() + FRAME_DEADLINE;
        while maintained
            .iter()
            .any(|(_, _, answers, _)| answers.load(Ordering::Relaxed) == 0)
            && Instant::now() < probe_until
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        unusable += u32::try_from(
            maintained
                .iter()
                .filter(|(_, _, answers, _)| answers.load(Ordering::Relaxed) == 0)
                .count(),
        )
        .unwrap();
        let dropped = closed.load(Ordering::Relaxed);
        for (mut sink, _, _, reader) in maintained {
            let _ = sink.close().await;
            reader.abort();
        }
        ChurnOutcome {
            counts,
            failures,
            canary,
            lateness,
            baseline,
            peak,
            settled,
            settled_after,
            unusable,
            dropped,
            footprint,
            honest: (solo, under_attack),
        }
    });

    println!("{}", outcome.counts.summary_line());
    println!(
        "loadgen-churn maintained={CHURN_MAINTAINED} rate_per_sec={CHURN_RATE_PER_SEC} attack_secs={} baseline_sessions={} peak_sessions={} settled_sessions={} settled_after_ms={} max_offer_lateness_us={} canary_slowest_us={}",
        CHURN_ATTACK.as_secs(),
        outcome.baseline,
        outcome.peak,
        outcome.settled,
        outcome.settled_after.as_millis(),
        outcome.lateness.as_micros(),
        outcome.canary.as_ref().map_or(0, Duration::as_micros),
    );

    let counts = &outcome.counts;
    assert_eq!(counts.offered, schedule.offers());
    // Below the shipped session bound every attempt is admitted.
    assert_eq!(
        counts.admitted, counts.offered,
        "{counts:?} {:?}",
        outcome.failures
    );
    // The maintained sessions were neither dropped nor starved.
    assert_eq!(outcome.dropped, 0, "the server ended maintained sessions");
    assert_eq!(outcome.unusable, 0, "maintained sessions stopped answering");
    // The canary held its deadline throughout.
    let slowest = outcome.canary.unwrap();
    assert!(slowest < CANARY_DEADLINE, "{slowest:?}");
    // And the honest co-tenant kept its share of its solo rate.
    assert_honest_throughput(outcome.honest.0, outcome.honest.1);
    // Transient session resources returned to the pre-attack baseline.
    assert_eq!(
        outcome.settled, outcome.baseline,
        "live sessions did not return to baseline within {CHURN_RECOVERY:?}"
    );
    // The churned sessions left no state behind once they closed
    // (record §5 `state_bounded`).
    let (footprint, settled) = outcome.footprint;
    let grown = state_bounded(footprint, settled, CHURN_STATE_BOUND);
    println!(
        "loadgen-state-bounded baseline_bytes={footprint} settled_bytes={settled} growth={grown:?}"
    );
    assert!(grown.is_ok(), "{grown:?}");
    // And a fresh session is healthy afterwards.
    // The queues the attack filled drain and stay drained.
    assert_no_wedge(&fixture, CHURN_RECOVERY);
    let recovered = healthy_within(CHURN_RECOVERY, Duration::from_millis(200), || {
        fixture
            .runtime
            .block_on(probe_fresh_session(fixture.world.clone(), addr))
    });
    assert!(recovered.is_ok(), "{recovered:?}");
    fixture.shutdown();
}

struct ChurnOutcome {
    counts: OfferedLoadCounts,
    failures: Vec<String>,
    canary: Result<Duration, String>,
    lateness: Duration,
    baseline: u64,
    peak: u64,
    settled: u64,
    settled_after: Duration,
    unusable: u32,
    dropped: u64,
    /// The record §5 `state_bounded` measure at the baseline and once
    /// the transient sessions settled.
    footprint: (u64, u64),
    /// The co-tenant's solo and attack-phase throughput.
    honest: (Result<Throughput, OpError>, Result<Throughput, OpError>),
}

// ---------------------------------------------------------------------
// The session bound at cap and cap + 1 (#5892 "Fixed initial fixture
// profiles": where an interface has an explicit cap, the fixture tests
// exactly cap and cap + 1; row 1's "attempts beyond the session bound
// are refused").
// ---------------------------------------------------------------------

/// Sessions share this many guest capabilities, keeping the world
/// well under its shipped participant limit.
const BOUND_CAPABILITIES: usize = 64;

#[test]
fn the_session_bound_admits_exactly_cap_and_refuses_cap_plus_one() {
    let mut fixture = WsFixture::start();
    // The shipped default: `WorldHub::single` builds with it, and the
    // scenario does not change it (record invariant 4).
    let cap = HubLimits::default().max_sessions;
    let world = fixture.world.clone();
    let hub = fixture.hub.clone();
    let addr = fixture.addr;

    let outcome = fixture.runtime.block_on(async move {
        let mut capabilities = Vec::with_capacity(BOUND_CAPABILITIES);
        for index in 0..BOUND_CAPABILITIES {
            let (_, capability) = world
                .issue(format!("loadgen-bound-{index}"), WorldScopes::GUEST)
                .await
                .unwrap();
            capabilities.push(capability.expose().to_owned());
        }
        // Exactly `cap` sessions, each drained so world pushes cannot
        // back up and end it as a slow consumer.
        let closed = Arc::new(AtomicU64::new(0));
        let mut sinks = Vec::with_capacity(cap);
        let mut readers = Vec::with_capacity(cap);
        for index in 0..cap {
            let socket = join_with(addr, &capabilities[index % BOUND_CAPABILITIES])
                .await
                .unwrap_or_else(|error| panic!("session {index} of {cap} refused: {error:?}"));
            let (sink, read) = socket.split();
            readers.push(tokio::spawn(drain_maintained(
                read,
                Arc::new(AtomicU64::new(0)),
                Arc::clone(&closed),
            )));
            sinks.push(sink);
        }
        let at_cap = live_sessions(&hub);

        // cap + 1 is refused with the hub's busy answer.
        let refused = join_with(addr, &capabilities[0]).await;
        let after_refusal = live_sessions(&hub);
        let dropped = closed.load(Ordering::Relaxed);

        // Freeing one slot admits a fresh session again.
        let mut freed = sinks.pop().unwrap();
        let _ = freed.close().await;
        let recovery_start = Instant::now();
        while live_sessions(&hub) >= at_cap && recovery_start.elapsed() < CHURN_RECOVERY {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let readmitted = join_with(addr, &capabilities[1]).await.map(drop);

        for mut sink in sinks {
            let _ = sink.close().await;
        }
        for reader in readers {
            reader.abort();
        }
        (
            at_cap,
            refused.map(drop),
            after_refusal,
            dropped,
            readmitted,
        )
    });
    let (at_cap, refused, after_refusal, dropped, readmitted) = outcome;
    println!(
        "loadgen-bound cap={cap} live_at_cap={at_cap} live_after_refusal={after_refusal} dropped={dropped} refused={refused:?} readmitted={readmitted:?}"
    );

    assert_eq!(
        at_cap,
        u64::try_from(cap).unwrap(),
        "cap sessions are all live"
    );
    match refused {
        Err(OpError::Rejected {
            class: ErrorClass::Refused,
            message,
        }) => assert!(message.contains("server is busy"), "{message}"),
        other => panic!("cap + 1 was not refused as busy: {other:?}"),
    }
    assert_eq!(after_refusal, at_cap, "the refused attempt held no session");
    assert_eq!(dropped, 0, "admitted sessions were ended by the refusal");
    assert!(readmitted.is_ok(), "{readmitted:?}");
    fixture.shutdown();
}

// ---------------------------------------------------------------------
// Legitimate surge (#5892 scenario row 7): the control the attack rows
// are read against. Honest, in-cap traffic ramps up and must be served,
// not mistaken for an attack.
// ---------------------------------------------------------------------

/// `C_rate` for world sessions: the catalogue's attack profiles offer
/// 128 frames/s as twice it.
const SURGE_C_RATE: f64 = 64.0;
const SURGE_SESSIONS: u32 = 64;
/// The catalogue's ramp: `C_rate/2` to `C_rate` over 30 seconds.
const SURGE_RAMP: Duration = Duration::from_secs(30);
const SURGE_RECOVERY: Duration = Duration::from_secs(30);
/// `D_time`: the catalogue's 5-second completion deadline, the same
/// one the attack rows hold their canary to.
const SURGE_DEADLINE: Duration = CANARY_DEADLINE;

/// The representative operations the surge offers, alternating per
/// round of sessions: a chat (a journaled, broadcast mutation) and an
/// `info` (a read answered to its sender).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SurgeOp {
    Chat,
    Info,
}

impl SurgeOp {
    const fn at(offer: u64, sessions: u64) -> Self {
        if (offer / sessions).is_multiple_of(2) {
            Self::Chat
        } else {
            Self::Info
        }
    }
}

/// A surge chat's text; every session sees every chat, so the reader
/// finds its own by the offer number between the markers.
fn surge_text(offer: u64) -> String {
    format!("loadgen surge-op{offer}-end")
}

fn surge_offer_in(raw: &str) -> Option<u64> {
    marked_offer(raw, "surge-op")
}

/// The offer number a frame carries between `marker` and `-end`.
fn marked_offer(raw: &str, marker: &str) -> Option<u64> {
    let (_, rest) = raw.split_once(marker)?;
    let (digits, _) = rest.split_once("-end")?;
    digits.parse().ok()
}

/// One session's outstanding surge operations, by when each was due.
#[derive(Default)]
struct SurgeSlot {
    chats: HashMap<u64, Instant>,
    infos: VecDeque<Instant>,
}

#[derive(Default)]
struct SurgeLedger {
    slots: Vec<SurgeSlot>,
    offered: u64,
    chats_answered: u64,
    infos_answered: u64,
    refusals: u64,
    refusal_examples: Vec<String>,
    /// From each operation's due time to its answer, so a backlog the
    /// schedule built up counts against the deadline.
    latencies: Vec<Duration>,
    sessions_closed: u32,
}

impl SurgeLedger {
    const fn answered(&self) -> u64 {
        self.chats_answered + self.infos_answered
    }

    fn refuse(&mut self, what: String) {
        self.refusals += 1;
        if self.refusal_examples.len() < 8 {
            self.refusal_examples.push(what);
        }
    }
}

/// Read one surge session: a `module_info` answers its oldest `info`,
/// an `event` carrying one of its own chats answers that chat, and an
/// `error` is a refusal of honest traffic.
async fn read_surge_answers(
    mut stream: SplitStream<Socket>,
    slot: usize,
    ledger: Arc<Mutex<SurgeLedger>>,
) {
    while let Some(message) = stream.next().await {
        let text = match message {
            Ok(Message::Text(text)) => text,
            Ok(_) => continue,
            Err(_) => break,
        };
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let mut ledger = ledger.lock().unwrap();
        match frame.get("type").and_then(serde_json::Value::as_str) {
            Some("module_info") => {
                let due = ledger.slots[slot].infos.pop_front();
                match due {
                    Some(due) => {
                        ledger.infos_answered += 1;
                        ledger.latencies.push(due.elapsed());
                    }
                    None => ledger.refuse(format!(
                        "session {slot}: module_info with no info outstanding"
                    )),
                }
            }
            Some("event") => {
                let Some(offer) = surge_offer_in(&text) else {
                    continue;
                };
                let due = ledger.slots[slot].chats.remove(&offer);
                if let Some(due) = due {
                    ledger.chats_answered += 1;
                    ledger.latencies.push(due.elapsed());
                }
            }
            Some("error") => {
                let message = frame
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                ledger.refuse(format!("session {slot}: {message}"));
            }
            _ => {}
        }
    }
    ledger.lock().unwrap().sessions_closed += 1;
}

/// The latency at `per_mille` thousandths of the sorted run.
fn latency_at(sorted: &[Duration], per_mille: usize) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let index = (sorted.len() * per_mille / 1_000).min(sorted.len() - 1);
    sorted[index]
}

#[test]
fn a_legitimate_surge_to_c_rate_is_served_within_the_deadline_and_leaves_no_residual_work() {
    // In cap by construction: each participant's chats stay under the
    // world's default per-participant chat bucket even at the peak.
    let terms = AbuseTerms::default().chat;
    let bucket_per_sec = f64::from(terms.burst) / f64::from(terms.window_secs);
    let peak_chats_per_participant = SURGE_C_RATE / f64::from(SURGE_SESSIONS) / 2.0;
    assert!(
        peak_chats_per_participant < bucket_per_sec,
        "the surge profile is over the chat bucket: {peak_chats_per_participant}/s against {bucket_per_sec}/s"
    );

    let mut fixture = WsFixture::start();
    let ramp = RampSchedule {
        from_per_sec: SURGE_C_RATE / 2.0,
        to_per_sec: SURGE_C_RATE,
        duration: SURGE_RAMP,
    };
    let world = fixture.world.clone();
    let addr = fixture.addr;

    let (ledger, lateness) = fixture.runtime.block_on(async move {
        let ledger = Arc::new(Mutex::new(SurgeLedger {
            slots: (0..SURGE_SESSIONS).map(|_| SurgeSlot::default()).collect(),
            ..SurgeLedger::default()
        }));
        let mut writers = Vec::new();
        let mut readers = Vec::new();
        let mut capabilities = Vec::new();
        for index in 0..SURGE_SESSIONS {
            let (socket, capability) = join(world.clone(), addr, format!("loadgen-surge-{index}"))
                .await
                .unwrap();
            let (mut sink, read) = socket.split();
            let slot = usize::try_from(index).unwrap();
            readers.push(tokio::spawn(read_surge_answers(
                read,
                slot,
                Arc::clone(&ledger),
            )));
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
            writers.push(tx);
            capabilities.push(capability);
            tokio::spawn(async move {
                while let Some(frame) = rx.recv().await {
                    if sink.send(Message::Text(frame.into())).await.is_err() {
                        break;
                    }
                }
                let _ = sink.close().await;
            });
        }

        // The ramp: offers go out on schedule whatever the answers are.
        let start = Instant::now();
        let mut lateness = Duration::ZERO;
        let sessions = u64::from(SURGE_SESSIONS);
        for offer in 0..ramp.offers() {
            let due = start + ramp.due_at(offer);
            tokio::time::sleep_until(due.into()).await;
            lateness = lateness.max(due.elapsed());
            let slot = usize::try_from(offer % sessions).unwrap();
            let frame = {
                let mut ledger = ledger.lock().unwrap();
                ledger.offered += 1;
                match SurgeOp::at(offer, sessions) {
                    SurgeOp::Chat => {
                        ledger.slots[slot].chats.insert(offer, due);
                        serde_json::json!({ "type": "chat", "text": surge_text(offer) }).to_string()
                    }
                    SurgeOp::Info => {
                        ledger.slots[slot].infos.push_back(due);
                        info_frame(&capabilities[slot])
                    }
                }
            };
            writers[slot].send(frame).unwrap();
        }

        // Then stop, and give the last offers their deadline.
        let drain_until = Instant::now() + FRAME_DEADLINE;
        while ledger.lock().unwrap().answered() < ramp.offers() && Instant::now() < drain_until {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let ledger = {
            let mut ledger = ledger.lock().unwrap();
            ledger.latencies.sort_unstable();
            std::mem::take(&mut *ledger)
        };
        drop(writers);
        for reader in readers {
            reader.abort();
        }
        (ledger, lateness)
    });

    let unanswered = ledger.offered - ledger.answered();
    let p50 = latency_at(&ledger.latencies, 500);
    let p99 = latency_at(&ledger.latencies, 990);
    let slowest = ledger.latencies.last().copied().unwrap_or_default();
    println!(
        "loadgen-surge sessions={SURGE_SESSIONS} from_per_sec={} to_per_sec={} ramp_secs={} offered={} chats={} infos={} refused={} unanswered={unanswered} max_offer_lateness_us={} p50_us={} p99_us={} max_us={}",
        ramp.from_per_sec,
        ramp.to_per_sec,
        SURGE_RAMP.as_secs(),
        ledger.offered,
        ledger.chats_answered,
        ledger.infos_answered,
        ledger.refusals,
        lateness.as_micros(),
        p50.as_micros(),
        p99.as_micros(),
        slowest.as_micros(),
    );

    // Every honest operation went out and was served: none refused by
    // a guard, none left unanswered, no session closed on it.
    assert_eq!(ledger.offered, ramp.offers());
    assert_eq!(ledger.refusals, 0, "{:?}", ledger.refusal_examples);
    assert_eq!(unanswered, 0, "honest operations went unanswered");
    assert_eq!(
        ledger.sessions_closed, 0,
        "the server closed surge sessions"
    );
    // And each completed within D_time of when it was due.
    assert!(
        slowest < SURGE_DEADLINE,
        "the slowest operation took {slowest:?}, over {SURGE_DEADLINE:?}"
    );

    // After the surge: no residual work beyond the drain bound
    // (record §5 `no_wedge`), the surge's sessions close, and a fresh
    // session is admitted as normal (`healthy_within`).
    assert_no_wedge(&fixture, SURGE_RECOVERY);
    await_sessions_at_most(&fixture, 0, SURGE_RECOVERY);
    let recovered = healthy_within(SURGE_RECOVERY, Duration::from_millis(200), || {
        fixture
            .runtime
            .block_on(probe_fresh_session(fixture.world.clone(), addr))
    });
    assert!(recovered.is_ok(), "{recovered:?}");
    fixture.shutdown();
}

// ---------------------------------------------------------------------
// Noisy neighbour (#5892 scenario row 6): one principal floods while
// another keeps working in the same world. The world's per-participant
// chat bucket is the contract that bounds the flood.
// ---------------------------------------------------------------------

/// The flooding principal's offered chats: `2×C_rate`.
const NOISY_RATE_PER_SEC: f64 = 128.0;
/// The quiet principal's offered operations: `C_rate/10`.
const QUIET_RATE_PER_SEC: f64 = SURGE_C_RATE / 10.0;
const NOISY_ATTACK: Duration = Duration::from_secs(30);
const NOISY_RECOVERY: Duration = Duration::from_secs(30);

fn noisy_text(offer: u64) -> String {
    format!("loadgen noisy-op{offer}-end")
}

/// The flooder's chats and how they were answered. Admissions are
/// matched by the chat's own event; refusals carry no chat identity, so
/// they are only timed, and matched to the refused chats after the run.
#[derive(Default)]
struct NoisyLedger {
    /// When each offered chat was due, by offer number.
    due: BTreeMap<u64, Instant>,
    /// When each admitted chat's event arrived.
    admitted: BTreeMap<u64, Instant>,
    /// When each refusal arrived, in arrival order.
    refusals: Vec<Instant>,
    /// Refusals by the error frame's code (its message when it has
    /// none), so a refusal from any guard but the chat bucket shows.
    refused_by_code: BTreeMap<String, u64>,
    misjudged: Vec<String>,
    closed: bool,
}

impl NoisyLedger {
    fn settled(&self) -> u64 {
        u64::try_from(self.admitted.len() + self.refusals.len() + self.misjudged.len()).unwrap()
    }

    /// The slowest answer, from each chat's due time. A session answers
    /// its own frames in order, so the refused chats (offered minus
    /// admitted, oldest first) pair with the refusals in arrival order;
    /// pairing after the run keeps an event that overtakes an earlier
    /// refusal from being matched to it.
    fn slowest(&self) -> Duration {
        let admitted = self
            .admitted
            .iter()
            .filter_map(|(offer, at)| Some(at.saturating_duration_since(*self.due.get(offer)?)));
        let refused_dues = self
            .due
            .iter()
            .filter(|(offer, _)| !self.admitted.contains_key(offer))
            .map(|(_, due)| *due);
        let refused = refused_dues
            .zip(&self.refusals)
            .map(|(due, at)| at.saturating_duration_since(due));
        admitted.chain(refused).max().unwrap_or_default()
    }
}

/// Read the flooder's socket: its own chat's `event` admits that chat,
/// and an error frame is a refusal. Other principals' events are not
/// answers. A Close is recorded when it arrives.
async fn read_noisy_answers(mut stream: SplitStream<Socket>, ledger: Arc<Mutex<NoisyLedger>>) {
    while let Some(message) = stream.next().await {
        let text = match message {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => continue,
        };
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let now = Instant::now();
        let mut ledger = ledger.lock().unwrap();
        match frame.get("type").and_then(serde_json::Value::as_str) {
            Some("event") => {
                let Some(offer) = marked_offer(&text, "noisy-op") else {
                    continue;
                };
                if !ledger.due.contains_key(&offer) || ledger.admitted.insert(offer, now).is_some()
                {
                    ledger
                        .misjudged
                        .push(format!("event for chat {offer}, not outstanding"));
                }
            }
            Some("error") => {
                let code = frame
                    .get("code")
                    .or_else(|| frame.get("message"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                ledger.refusals.push(now);
                *ledger.refused_by_code.entry(code).or_default() += 1;
            }
            _ => {}
        }
    }
    ledger.lock().unwrap().closed = true;
}

/// One valid chat from `capability` on a fresh session, answered by
/// its own event: the recovery probe for each principal.
async fn chat_once(addr: SocketAddr, capability: &str, text: String) -> Result<(), OpError> {
    let mut socket = join_with(addr, capability).await?;
    let frame = serde_json::json!({ "type": "chat", "text": text });
    socket
        .send(Message::Text(frame.to_string().into()))
        .await
        .map_err(|error| OpError::Rejected {
            class: ErrorClass::Transport,
            message: format!("send probe chat: {error}"),
        })?;
    let answered = await_frame(&mut socket, "probe chat event", |raw, frame| {
        frame.get("type").and_then(serde_json::Value::as_str) == Some("event")
            && raw.contains(text.as_str())
    })
    .await;
    let _ = socket.close(None).await;
    answered
}

/// Probe `capability` with fresh-session chats until one is answered
/// by `deadline`; a probe answered after it does not count.
fn chat_again_by(
    fixture: &WsFixture,
    name: &str,
    capability: &str,
    deadline: Instant,
) -> Result<Duration, String> {
    let mut attempt = 0_u32;
    let mut last = String::from("no probe ran");
    loop {
        let now = Instant::now();
        let Some(remaining) = deadline.checked_duration_since(now) else {
            return Err(format!("{name} could not chat by the deadline: {last}"));
        };
        attempt += 1;
        let text = format!("loadgen {name}-recovery-{attempt}-end");
        // The timeout is built inside the runtime: its timer needs one.
        let answered = fixture.runtime.block_on(async {
            tokio::time::timeout(remaining, chat_once(fixture.addr, capability, text)).await
        });
        match answered {
            Ok(Ok(())) if Instant::now() <= deadline => return Ok(now.elapsed()),
            Ok(Ok(())) => "answered after the deadline".clone_into(&mut last),
            Ok(Err(error)) => last = error.to_string(),
            Err(elapsed) => last = format!("unanswered: {elapsed}"),
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[tokio::test]
async fn chat_scope_preflights_do_not_inflate_world_work() {
    let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
    let (_, token) = world
        .issue("preflight".to_owned(), WorldScopes::GUEST)
        .await
        .unwrap();
    let before = world.metrics().await.unwrap();
    for _ in 0..16 {
        world
            .authorize(token.clone(), WorldScopes::CHAT)
            .await
            .unwrap();
    }
    let checked = world.metrics().await.unwrap();
    // Each metrics read is itself counted after its snapshot is taken.
    assert_eq!(checked.commands_total, before.commands_total + 1);
    assert_eq!(
        checked.commands_refused_total,
        before.commands_refused_total
    );
    world.chat(token, "hello").await.unwrap();
    let admitted = world.metrics().await.unwrap();
    assert_eq!(admitted.commands_total, checked.commands_total + 2);
    world.shutdown().await.unwrap();
}

#[test]
fn a_flooding_participant_is_held_to_its_chat_bucket_while_its_neighbour_keeps_working() {
    let terms = AbuseTerms::default().chat;
    let bucket_per_sec = f64::from(terms.burst) / f64::from(terms.window_secs);
    // The quiet principal is in cap: its chats are half its operations.
    assert!(
        QUIET_RATE_PER_SEC / 2.0 < bucket_per_sec,
        "the quiet principal is over its chat bucket"
    );
    let mut fixture = WsFixture::start();
    let noisy = OpenLoopSchedule {
        rate_per_sec: NOISY_RATE_PER_SEC,
        duration: NOISY_ATTACK,
    };
    let quiet = OpenLoopSchedule {
        rate_per_sec: QUIET_RATE_PER_SEC,
        duration: NOISY_ATTACK,
    };
    let world = fixture.world.clone();
    let addr = fixture.addr;

    let (ledger, quiet_ledger, lateness, flood_end, capabilities) =
        fixture.runtime.block_on(async move {
            let (noisy_socket, noisy_capability) =
                join(world.clone(), addr, "loadgen-noisy".to_owned())
                    .await
                    .unwrap();
            let (quiet_socket, quiet_capability) =
                join(world.clone(), addr, "loadgen-quiet".to_owned())
                    .await
                    .unwrap();

            // Each principal has a writer sending on schedule and a
            // reader matching answers, so neither waits on the other.
            let ledger = Arc::new(Mutex::new(NoisyLedger::default()));
            let (mut noisy_sink, read) = noisy_socket.split();
            let noisy_reader = tokio::spawn(read_noisy_answers(read, Arc::clone(&ledger)));
            let quiet_ledger = Arc::new(Mutex::new(SurgeLedger {
                slots: vec![SurgeSlot::default()],
                ..SurgeLedger::default()
            }));
            let (mut quiet_sink, read) = quiet_socket.split();
            let quiet_reader = tokio::spawn(read_surge_answers(read, 0, Arc::clone(&quiet_ledger)));

            let start = Instant::now();
            let quiet_writer = {
                let quiet_ledger = Arc::clone(&quiet_ledger);
                let capability = quiet_capability.clone();
                tokio::spawn(async move {
                    for offer in 0..quiet.offers() {
                        let due = start + quiet.due_at(offer);
                        tokio::time::sleep_until(due.into()).await;
                        let frame = {
                            let mut ledger = quiet_ledger.lock().unwrap();
                            ledger.offered += 1;
                            // Info only: it is answered directly, where a
                            // chat's event can be replaced by a snapshot
                            // once the canary falls behind the flood's
                            // event stream. The canary chats once the
                            // flood ends.
                            ledger.slots[0].infos.push_back(due);
                            info_frame(&capability)
                        };
                        if quiet_sink.send(Message::Text(frame.into())).await.is_err() {
                            break;
                        }
                    }
                    quiet_sink
                })
            };
            let mut lateness = Duration::ZERO;
            for offer in 0..noisy.offers() {
                let due = start + noisy.due_at(offer);
                tokio::time::sleep_until(due.into()).await;
                lateness = lateness.max(due.elapsed());
                ledger.lock().unwrap().due.insert(offer, due);
                let frame = serde_json::json!({ "type": "chat", "text": noisy_text(offer) });
                if noisy_sink
                    .send(Message::Text(frame.to_string().into()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            let mut quiet_sink = quiet_writer.await.unwrap();
            let flood_end = Instant::now();

            let drain_until = Instant::now() + FRAME_DEADLINE;
            while (ledger.lock().unwrap().settled() < noisy.offers()
                || quiet_ledger.lock().unwrap().answered() < quiet.offers())
                && Instant::now() < drain_until
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let ledger = std::mem::take(&mut *ledger.lock().unwrap());
            let quiet_ledger = {
                let mut quiet_ledger = quiet_ledger.lock().unwrap();
                quiet_ledger.latencies.sort_unstable();
                std::mem::take(&mut *quiet_ledger)
            };
            let _ = noisy_sink.close().await;
            let _ = quiet_sink.close().await;
            noisy_reader.abort();
            quiet_reader.abort();
            (
                ledger,
                quiet_ledger,
                lateness,
                flood_end,
                (noisy_capability, quiet_capability),
            )
        });

    let offered = u64::try_from(ledger.due.len()).unwrap();
    let admitted = u64::try_from(ledger.admitted.len()).unwrap();
    let refused = u64::try_from(ledger.refusals.len()).unwrap();
    let unanswered = offered - ledger.settled();
    let slowest = ledger.slowest();
    let quiet_unanswered = quiet_ledger.offered - quiet_ledger.answered();
    let quiet_slowest = quiet_ledger.latencies.last().copied().unwrap_or_default();
    // The contract: the bucket's burst, then its refill for as long as
    // the server may still be admitting, which is up to D_time past the
    // last offer.
    let window = NOISY_ATTACK + SURGE_DEADLINE;
    let allowance = u64::from(terms.burst)
        + window.as_secs() * u64::from(terms.burst) / u64::from(terms.window_secs);
    println!(
        "loadgen-noisy-neighbour noisy_per_sec={NOISY_RATE_PER_SEC} quiet_per_sec={QUIET_RATE_PER_SEC} attack_secs={} offered={offered} admitted={admitted} refused={refused} misjudged={} unanswered={unanswered} allowance={allowance} noisy_slowest_us={} max_offer_lateness_us={} quiet_offered={} quiet_refused={} quiet_unanswered={quiet_unanswered} quiet_slowest_us={}",
        NOISY_ATTACK.as_secs(),
        ledger.misjudged.len(),
        slowest.as_micros(),
        lateness.as_micros(),
        quiet_ledger.offered,
        quiet_ledger.refusals,
        quiet_slowest.as_micros(),
    );
    println!(
        "loadgen-noisy-refusals flooder={:?} quiet={:?}",
        ledger.refused_by_code, quiet_ledger.refusal_examples
    );

    // The flooder is bounded by its bucket and told so: it gets at
    // least its burst, no more than the bucket allows, and every other
    // chat is refused, each within D_time, without losing its session.
    assert_eq!(offered, noisy.offers());
    assert!(
        ledger.misjudged.is_empty(),
        "{:?}",
        &ledger.misjudged[..ledger.misjudged.len().min(8)]
    );
    assert_eq!(unanswered, 0, "flood chats went unanswered");
    assert!(
        admitted >= u64::from(terms.burst),
        "the flooder got less than its burst: {admitted}"
    );
    assert!(
        admitted <= allowance,
        "the flooder got {admitted} chats past an allowance of {allowance}"
    );
    assert!(
        ledger
            .refused_by_code
            .keys()
            .all(|code| code == "rate_limited"),
        "the flooder was refused by more than its chat bucket: {:?}",
        ledger.refused_by_code
    );
    assert!(!ledger.closed, "the server closed the flooder's session");
    assert!(
        slowest < SURGE_DEADLINE,
        "a flood chat took {slowest:?} to answer"
    );
    // The neighbour never felt it: every operation completed in time
    // and none was refused for the flooder's spending.
    assert_eq!(quiet_ledger.offered, quiet.offers());
    assert_eq!(
        quiet_ledger.refusals, 0,
        "the quiet principal was refused: {:?}",
        quiet_ledger.refusal_examples
    );
    assert_eq!(quiet_unanswered, 0, "quiet operations went unanswered");
    assert_eq!(
        quiet_ledger.sessions_closed, 0,
        "the server closed the quiet session"
    );
    assert!(
        quiet_slowest < SURGE_DEADLINE,
        "a quiet operation took {quiet_slowest:?}, over {SURGE_DEADLINE:?}"
    );

    // Recovery: within 30 s of the flood's end, both principals chat
    // again on fresh sessions; then the queues drain and the sessions
    // close.
    let (noisy_capability, quiet_capability) = capabilities;
    let deadline = flood_end + NOISY_RECOVERY;
    for (name, capability) in [("noisy", noisy_capability), ("quiet", quiet_capability)] {
        let recovered = chat_again_by(&fixture, name, &capability, deadline);
        println!("loadgen-noisy-recovery {name}={recovered:?}");
        assert!(recovered.is_ok(), "{recovered:?}");
    }
    assert_no_wedge(&fixture, NOISY_RECOVERY);
    await_sessions_at_most(&fixture, 0, NOISY_RECOVERY);
    fixture.shutdown();
}

/// Scenario row 4: module bytes each slow upload declares.
const SLOW_UPLOAD_BYTES: usize = 64;

/// Simultaneous module uploads a world accepts (the session layer's
/// `MAX_CONCURRENT_MODULE_UPLOADS`): one slow holder per slot.
const SLOW_UPLOAD_HOLDERS: usize = 2;

/// How often a slow holder sends its next byte: well inside the idle
/// window, so the idle bound alone would never end its upload.
const SLOW_TRICKLE: Duration = Duration::from_secs(5);

/// The upload's idle bound.
const SLOW_UPLOAD_IDLE: Duration = Duration::from_secs(30);

/// The whole upload's deadline for [`SLOW_UPLOAD_BYTES`]: the idle
/// bound plus the module's size at 16 KiB/s, rounded up to a second.
const SLOW_UPLOAD_DEADLINE: Duration = Duration::from_secs(31);

const SLOW_RECOVERY: Duration = Duration::from_secs(30);

/// Join with a fresh builder capability.
async fn join_builder(
    world: WorldHandle,
    addr: SocketAddr,
    name: String,
) -> Result<Socket, OpError> {
    let (_, capability) = world
        .issue(name, WorldScopes::from_role("builder").unwrap())
        .await
        .map_err(|error| OpError::Failed(format!("issue builder capability: {error}")))?;
    join_with(addr, capability.expose()).await
}

/// Begin a [`SLOW_UPLOAD_BYTES`] module upload and wait for the host
/// to grant it a slot (`upload_ready`); a refusal is the error frame.
async fn begin_upload(socket: &mut Socket) -> Result<(), OpError> {
    let begin = serde_json::json!({
        "type": "install_begin",
        "total_bytes": SLOW_UPLOAD_BYTES,
        "module_hash": null,
        "seed": 0,
    });
    socket
        .send(Message::Text(begin.to_string().into()))
        .await
        .map_err(|error| OpError::Rejected {
            class: ErrorClass::Transport,
            message: format!("send install_begin: {error}"),
        })?;
    await_frame(socket, "upload_ready", |_, frame| {
        frame.get("type").and_then(serde_json::Value::as_str) == Some("upload_ready")
    })
    .await
}

/// How one slow holder's upload ended.
#[derive(Debug)]
struct SlowHold {
    /// From the slot's grant to the host's answer.
    held: Duration,
    /// Module bytes sent before the answer.
    sent: usize,
    /// The answer's message.
    message: String,
}

/// Trickle one byte every [`SLOW_TRICKLE`] into a granted upload until
/// the host answers, never completing it. Hands the socket back.
async fn hold_upload(mut socket: Socket) -> (Socket, Result<SlowHold, String>) {
    let granted = Instant::now();
    let mut sent = 0;
    let outcome = loop {
        if granted.elapsed() > SLOW_UPLOAD_DEADLINE + SLOW_RECOVERY {
            break Err(format!(
                "the upload was still open after {:?}",
                granted.elapsed()
            ));
        }
        match tokio::time::timeout(SLOW_TRICKLE, socket.next()).await {
            Ok(Some(Ok(Message::Text(text)))) => {
                let Ok(frame) = serde_json::from_str::<serde_json::Value>(&text) else {
                    continue;
                };
                if frame.get("type").and_then(serde_json::Value::as_str) == Some("error") {
                    let message = frame
                        .get("message")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    break Ok(SlowHold {
                        held: granted.elapsed(),
                        sent,
                        message,
                    });
                }
            }
            Ok(Some(Ok(_))) => {}
            Ok(_) => break Err("the host closed the session".to_owned()),
            Err(_) if sent + 1 < SLOW_UPLOAD_BYTES => {
                let chunk = serde_json::json!({
                    "type": "install_chunk",
                    "offset": sent,
                    "data_hex": "00",
                });
                if let Err(error) = socket.send(Message::Text(chunk.to_string().into())).await {
                    break Err(format!("send chunk {sent}: {error}"));
                }
                sent += 1;
            }
            Err(_) => {}
        }
    };
    (socket, outcome)
}

#[test]
fn slow_module_uploads_end_at_their_deadline_and_cannot_hold_the_install_slots() {
    let mut fixture = WsFixture::start();
    let world = fixture.world.clone();
    let addr = fixture.addr;
    let (holds, contender, canary, recovered) = fixture.runtime.block_on(async move {
        let mut holders = Vec::new();
        for index in 0..SLOW_UPLOAD_HOLDERS {
            let mut socket = join_builder(world.clone(), addr, format!("loadgen-slow-{index}"))
                .await
                .unwrap();
            begin_upload(&mut socket).await.unwrap();
            holders.push(tokio::spawn(hold_upload(socket)));
        }
        let slots_held = Instant::now();
        let (canary_socket, canary_capability) =
            join(world.clone(), addr, "loadgen-slow-canary".to_owned())
                .await
                .unwrap();
        let canary = tokio::spawn(run_canary(
            canary_socket,
            canary_capability,
            slots_held + SLOW_UPLOAD_DEADLINE + CANARY_DEADLINE,
        ));
        // While both slots are held, a third builder is refused as busy,
        // within D_time.
        let mut third = join_builder(world.clone(), addr, "loadgen-slow-third".to_owned())
            .await
            .unwrap();
        let asked = Instant::now();
        let contender = tokio::time::timeout(CANARY_DEADLINE, begin_upload(&mut third))
            .await
            .map(|refused| (refused, asked.elapsed()));
        let mut holds = Vec::new();
        for holder in holders {
            let (mut socket, outcome) = holder.await.unwrap();
            holds.push(outcome);
            let _ = socket.close(None).await;
        }
        let ended = Instant::now();
        // Recovery: the third builder gets a slot within 30 s of the
        // holders' end. Its own upload is left open only until it closes.
        let recovered = loop {
            match begin_upload(&mut third).await {
                Ok(()) => break Ok(ended.elapsed()),
                Err(_) if ended.elapsed() < SLOW_RECOVERY => {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                Err(error) => break Err(error.to_string()),
            }
        };
        let _ = third.close(None).await;
        let canary = canary.await.unwrap();
        (holds, contender, canary, recovered)
    });
    println!(
        "loadgen-slow-input holders={SLOW_UPLOAD_HOLDERS} declared_bytes={SLOW_UPLOAD_BYTES} trickle_secs={} deadline_secs={} holds={holds:?} contender={contender:?} canary={canary:?} recovered={recovered:?}",
        SLOW_TRICKLE.as_secs(),
        SLOW_UPLOAD_DEADLINE.as_secs(),
    );

    // Each held upload stayed open past the idle bound only because it
    // kept trickling, then the deadline ended it within D_time, still
    // incomplete.
    for hold in &holds {
        let hold = hold.as_ref().unwrap();
        assert_eq!(
            hold.message, "module upload exceeded its deadline",
            "{hold:?}"
        );
        assert!(hold.held > SLOW_UPLOAD_IDLE, "{hold:?}");
        assert!(
            hold.held <= SLOW_UPLOAD_DEADLINE + CANARY_DEADLINE,
            "{hold:?}"
        );
        assert!(hold.sent < SLOW_UPLOAD_BYTES, "{hold:?}");
    }
    // The busy refusal is the documented answer, within D_time.
    let (refused, took) = contender.expect("the contender was not answered within D_time");
    let refused = refused.expect_err("the contender got a slot while both were held");
    assert!(
        refused
            .to_string()
            .contains("world is busy installing another module"),
        "{refused}"
    );
    assert!(took < CANARY_DEADLINE, "{took:?}");
    // The canary never waited past D_time.
    let slowest = canary.unwrap();
    assert!(slowest < CANARY_DEADLINE, "{slowest:?}");
    assert!(recovered.is_ok(), "{recovered:?}");
    assert_no_wedge(&fixture, SLOW_RECOVERY);
    await_sessions_at_most(&fixture, 0, SLOW_RECOVERY);
    fixture.shutdown();
}

/// Scenario row 5's explicit fixture quota: the world's participant
/// limit, which every `attenuate` spends one of.
const QUOTA_PARTICIPANTS: usize = 32;
/// Capabilities issued before the flood: the delegator and the canary.
const QUOTA_BASELINE: usize = 2;
/// `2×C_rate` creations offered for 30 seconds.
const QUOTA_RATE_PER_SEC: f64 = 2.0 * SURGE_C_RATE;
const QUOTA_ATTACK: Duration = Duration::from_secs(30);
const QUOTA_RECOVERY: Duration = Duration::from_secs(30);
/// What the session answers a refused delegation with; it does not
/// say why, so the quota's own reason stays inside the world.
const DELEGATION_DENIED: &str = "delegation denied";

/// One `attenuate` frame: mint a join-only participant named `name`.
fn attenuate_frame(name: &str) -> String {
    serde_json::json!({
        "type": "attenuate",
        "name": name,
        "scopes": ["join"],
        "expires_at": null,
    })
    .to_string()
}

/// The delegator's answers. The session answers each `attenuate`
/// before it reads the next frame, so answers match offers in order.
#[derive(Default)]
struct QuotaLedger {
    offered: u64,
    /// When each unanswered offer was due, oldest first.
    due: VecDeque<Instant>,
    /// Each minted participant's ID and capability, in order.
    admitted: Vec<(u64, String)>,
    refused_by_message: BTreeMap<String, u64>,
    /// Answers that arrived with no offer outstanding.
    unmatched: u64,
    slowest: Duration,
    /// `module_info` answers: the `info` probe sent after the flood,
    /// which shows the session still serves after its last refusal.
    infos_answered: u64,
    closed: bool,
}

impl QuotaLedger {
    fn settled(&self) -> u64 {
        u64::try_from(self.admitted.len()).unwrap() + self.refused_by_message.values().sum::<u64>()
    }
}

/// Read the delegator's session: an `invite` admits its oldest offer
/// and an `error` refuses it; chat and presence frames are ignored.
async fn read_quota_answers(mut stream: SplitStream<Socket>, ledger: Arc<Mutex<QuotaLedger>>) {
    while let Some(message) = stream.next().await {
        let text = match message {
            Ok(Message::Text(text)) => text,
            Ok(_) => continue,
            Err(_) => break,
        };
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let kind = frame.get("type").and_then(serde_json::Value::as_str);
        if kind == Some("module_info") {
            ledger.lock().unwrap().infos_answered += 1;
            continue;
        }
        if !matches!(kind, Some("invite" | "error")) {
            continue;
        }
        let mut ledger = ledger.lock().unwrap();
        match ledger.due.pop_front() {
            Some(due) => ledger.slowest = ledger.slowest.max(due.elapsed()),
            None => ledger.unmatched += 1,
        }
        if kind == Some("invite") {
            let participant = frame
                .get("participant_id")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(u64::MAX);
            let capability = frame
                .get("capability")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned();
            ledger.admitted.push((participant, capability));
        } else {
            let message = frame
                .get("message")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("error frame omitted its message")
                .to_owned();
            *ledger.refused_by_message.entry(message).or_default() += 1;
        }
    }
    ledger.lock().unwrap().closed = true;
}

/// One `attenuate` from `delegator` on a fresh session: the minted
/// participant's ID, or the refusal's message.
async fn attenuate_once(
    addr: SocketAddr,
    delegator: &str,
    name: &str,
) -> Result<Result<u64, String>, OpError> {
    let mut socket = join_with(addr, delegator).await?;
    socket
        .send(Message::Text(attenuate_frame(name).into()))
        .await
        .map_err(|error| OpError::Rejected {
            class: ErrorClass::Transport,
            message: format!("send attenuate: {error}"),
        })?;
    let answer = tokio::time::timeout(FRAME_DEADLINE, async {
        while let Some(message) = socket.next().await {
            let text = match message {
                Ok(Message::Text(text)) => text,
                Ok(_) => continue,
                Err(_) => break,
            };
            let Ok(frame) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            match frame.get("type").and_then(serde_json::Value::as_str) {
                Some("invite") => {
                    return Some(Ok(frame
                        .get("participant_id")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(u64::MAX)));
                }
                Some("error") => {
                    return Some(Err(frame
                        .get("message")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("error frame omitted its message")
                        .to_owned()));
                }
                _ => {}
            }
        }
        None
    })
    .await;
    let _ = socket.close(None).await;
    match answer {
        Ok(Some(answer)) => Ok(answer),
        Ok(None) => Err(OpError::Rejected {
            class: ErrorClass::Transport,
            message: "the session closed before answering attenuate".to_owned(),
        }),
        Err(_) => Err(OpError::Rejected {
            class: ErrorClass::Timeout,
            message: format!("attenuate unanswered after {FRAME_DEADLINE:?}"),
        }),
    }
}

#[test]
fn quota_exhaustion_admits_exactly_the_headroom_and_refuses_the_rest_atomically() {
    let limits = WorldLimits {
        participants: QUOTA_PARTICIPANTS,
        ..WorldLimits::default()
    };
    let mut fixture = WsFixture::start_with(limits);
    let flood = OpenLoopSchedule {
        rate_per_sec: QUOTA_RATE_PER_SEC,
        duration: QUOTA_ATTACK,
    };
    let canary = OpenLoopSchedule {
        rate_per_sec: QUIET_RATE_PER_SEC,
        duration: QUOTA_ATTACK,
    };
    let world = fixture.world.clone();
    let addr = fixture.addr;

    let (ledger, canary_ledger, lateness, flood_end, delegator, canary_capability) =
        fixture.runtime.block_on(async move {
            let (_, delegator) = world
                .issue("loadgen-quota-delegator".to_owned(), WorldScopes::ALL)
                .await
                .unwrap();
            let delegator = delegator.expose().to_owned();
            let flood_socket = join_with(addr, &delegator).await.unwrap();
            let (canary_socket, canary_capability) =
                join(world.clone(), addr, "loadgen-quota-canary".to_owned())
                    .await
                    .unwrap();

            // Each session has a writer sending on schedule and a
            // reader matching answers, so neither waits on the other.
            let ledger = Arc::new(Mutex::new(QuotaLedger::default()));
            let (mut flood_sink, read) = flood_socket.split();
            let flood_reader = tokio::spawn(read_quota_answers(read, Arc::clone(&ledger)));
            let canary_ledger = Arc::new(Mutex::new(SurgeLedger {
                slots: vec![SurgeSlot::default()],
                ..SurgeLedger::default()
            }));
            let (mut canary_sink, read) = canary_socket.split();
            let canary_reader =
                tokio::spawn(read_surge_answers(read, 0, Arc::clone(&canary_ledger)));

            let start = Instant::now();
            let canary_writer = {
                let canary_ledger = Arc::clone(&canary_ledger);
                let capability = canary_capability.clone();
                tokio::spawn(async move {
                    for offer in 0..canary.offers() {
                        let due = start + canary.due_at(offer);
                        tokio::time::sleep_until(due.into()).await;
                        let frame = {
                            let mut ledger = canary_ledger.lock().unwrap();
                            ledger.offered += 1;
                            // Info only: it is answered directly, where a
                            // chat's event can be replaced by a snapshot
                            // once the canary falls behind the flood's
                            // event stream. The canary chats once the
                            // flood ends.
                            ledger.slots[0].infos.push_back(due);
                            info_frame(&capability)
                        };
                        if canary_sink.send(Message::Text(frame.into())).await.is_err() {
                            break;
                        }
                    }
                    canary_sink
                })
            };
            let mut lateness = Duration::ZERO;
            for offer in 0..flood.offers() {
                let due = start + flood.due_at(offer);
                tokio::time::sleep_until(due.into()).await;
                lateness = lateness.max(due.elapsed());
                {
                    let mut ledger = ledger.lock().unwrap();
                    ledger.offered += 1;
                    ledger.due.push_back(due);
                }
                let frame = attenuate_frame(&format!("loadgen-quota-{offer}"));
                if flood_sink.send(Message::Text(frame.into())).await.is_err() {
                    break;
                }
            }
            let mut canary_sink = canary_writer.await.unwrap();
            let flood_end = Instant::now();

            let drain_until = Instant::now() + FRAME_DEADLINE;
            while (ledger.lock().unwrap().settled() < flood.offers()
                || canary_ledger.lock().unwrap().answered() < canary.offers())
                && Instant::now() < drain_until
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            // The delegator's session still serves after its last
            // refusal: an `info` on it is answered.
            if flood_sink
                .send(Message::Text(info_frame(&delegator).into()))
                .await
                .is_ok()
            {
                let probe_until = Instant::now() + FRAME_DEADLINE;
                while ledger.lock().unwrap().infos_answered == 0
                    && !ledger.lock().unwrap().closed
                    && Instant::now() < probe_until
                {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }
            let ledger = std::mem::take(&mut *ledger.lock().unwrap());
            let canary_ledger = {
                let mut canary_ledger = canary_ledger.lock().unwrap();
                canary_ledger.latencies.sort_unstable();
                std::mem::take(&mut *canary_ledger)
            };
            let _ = flood_sink.close().await;
            let _ = canary_sink.close().await;
            flood_reader.abort();
            canary_reader.abort();
            (
                ledger,
                canary_ledger,
                lateness,
                flood_end,
                delegator,
                canary_capability,
            )
        });

    let headroom = QUOTA_PARTICIPANTS - QUOTA_BASELINE;
    let admitted = ledger.admitted.len();
    let refused: u64 = ledger.refused_by_message.values().sum();
    let unanswered = ledger.offered.saturating_sub(ledger.settled());
    let canary_unanswered = canary_ledger.offered - canary_ledger.answered();
    let canary_slowest = canary_ledger.latencies.last().copied().unwrap_or_default();
    println!(
        "loadgen-quota quota={QUOTA_PARTICIPANTS} baseline={QUOTA_BASELINE} per_sec={QUOTA_RATE_PER_SEC} attack_secs={} offered={} admitted={admitted} refused={refused} unmatched={} unanswered={unanswered} slowest_us={} max_offer_lateness_us={} canary_offered={} canary_refused={} canary_unanswered={canary_unanswered} canary_slowest_us={}",
        QUOTA_ATTACK.as_secs(),
        ledger.offered,
        ledger.unmatched,
        ledger.slowest.as_micros(),
        lateness.as_micros(),
        canary_ledger.offered,
        canary_ledger.refusals,
        canary_slowest.as_micros(),
    );
    println!(
        "loadgen-quota-refusals flood={:?} canary={:?}",
        ledger.refused_by_message, canary_ledger.refusal_examples
    );

    // Exactly the headroom is admitted, each a distinct participant;
    // every other offer is refused within D_time, the same way, without
    // the session closing.
    assert_eq!(ledger.offered, flood.offers());
    assert_eq!(
        ledger.unmatched, 0,
        "answers arrived with no offer outstanding"
    );
    assert_eq!(unanswered, 0, "attenuate offers went unanswered");
    assert_eq!(
        admitted, headroom,
        "the quota admitted {admitted} of a {headroom}-participant headroom"
    );
    let mut ids: Vec<u64> = ledger.admitted.iter().map(|(id, _)| *id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), admitted, "admitted participants share an ID");
    assert!(
        ledger
            .refused_by_message
            .keys()
            .all(|message| message == DELEGATION_DENIED),
        "the excess was refused other than by the quota: {:?}",
        ledger.refused_by_message
    );
    assert!(!ledger.closed, "the server closed the delegator's session");
    assert_eq!(
        ledger.infos_answered, 1,
        "the delegator's session did not answer after its last refusal"
    );
    assert!(
        ledger.slowest < SURGE_DEADLINE,
        "an attenuate took {:?} to answer",
        ledger.slowest
    );
    // The canary below quota never felt it.
    assert_eq!(canary_ledger.offered, canary.offers());
    assert_eq!(
        canary_ledger.refusals, 0,
        "the canary was refused: {:?}",
        canary_ledger.refusal_examples
    );
    assert_eq!(canary_unanswered, 0, "canary operations went unanswered");
    assert_eq!(
        canary_ledger.sessions_closed, 0,
        "the server closed the canary's session"
    );
    assert!(
        canary_slowest < SURGE_DEADLINE,
        "a canary operation took {canary_slowest:?}, over {SURGE_DEADLINE:?}"
    );

    // Accepted writes are readable: each admitted capability authorizes
    // as the participant it was minted as, and one joins.
    let world = fixture.world.clone();
    for (participant, capability) in &ledger.admitted {
        let authorized = fixture
            .runtime
            .block_on(world.participant_id(JoinCapability::from_wire(capability.clone())));
        assert_eq!(
            authorized.ok(),
            Some(*participant),
            "admitted participant {participant} does not authorize"
        );
    }
    let (_, first) = &ledger.admitted[0];
    let joined = fixture.runtime.block_on(join_with(fixture.addr, first));
    assert!(
        joined.is_ok(),
        "an admitted capability cannot join: {:?}",
        joined.as_ref().err()
    );
    drop(joined);

    // Unrelated state stays readable and the canary chats again within
    // the recovery window.
    let deadline = flood_end + QUOTA_RECOVERY;
    let recovered = chat_again_by(&fixture, "quota-canary", &canary_capability, deadline);
    println!("loadgen-quota-recovery canary={recovered:?}");
    assert!(recovered.is_ok(), "{recovered:?}");

    // Rejected writes left no partial state: the world is exactly at its
    // quota, so one more is refused, and revoking one admitted
    // participant frees exactly one slot.
    let probe = |name: &str| {
        fixture
            .runtime
            .block_on(attenuate_once(fixture.addr, &delegator, name))
            .unwrap()
    };
    let full = probe("loadgen-quota-full");
    assert_eq!(
        full,
        Err(DELEGATION_DENIED.to_owned()),
        "the quota was not full"
    );
    let (released, _) = ledger.admitted[0].clone();
    assert_eq!(
        fixture.runtime.block_on(world.revoke(released)).ok(),
        Some(true)
    );
    let freed = probe("loadgen-quota-freed");
    assert!(freed.is_ok(), "revoking one did not free a slot: {freed:?}");
    let refull = probe("loadgen-quota-refull");
    assert_eq!(
        refull,
        Err(DELEGATION_DENIED.to_owned()),
        "revoking one freed more than one slot"
    );

    assert_no_wedge(&fixture, QUOTA_RECOVERY);
    await_sessions_at_most(&fixture, 0, QUOTA_RECOVERY);
    fixture.shutdown();
}

/// Scenario row 3: actor time each `input` costs the world program.
const AMP_COST: Duration = Duration::from_millis(12);
/// `C_active`: concurrent attacker sessions.
const AMP_SESSIONS: u32 = 16;
/// `2×C_rate` inputs offered for 30 seconds across the sessions.
const AMP_RATE_PER_SEC: f64 = 2.0 * SURGE_C_RATE;
const AMP_ATTACK: Duration = Duration::from_secs(30);
const AMP_DRAIN: Duration = Duration::from_secs(30);
const AMP_RECOVERY: Duration = Duration::from_secs(60);

/// A world program whose every input burns [`AMP_COST`] of actor time:
/// the expensive operation row 3 amplifies. It settles each offer it
/// runs in the ledger, because a session that falls behind the event
/// stream is sent a snapshot in place of the events it missed, so the
/// broadcast cannot show which inputs ran.
struct BurningProgram {
    ledger: Arc<Mutex<AmpLedger>>,
}

impl WorldProgram for BurningProgram {
    fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
        if let WorldEventKind::Input(bytes) = &event.kind {
            let started = Instant::now();
            while started.elapsed() < AMP_COST {
                std::hint::spin_loop();
            }
            let mut ledger = self.ledger.lock().unwrap();
            match amp_offer_of(bytes).and_then(|offer| ledger.due.remove(&offer)) {
                Some((_, due)) => {
                    ledger.answered += 1;
                    ledger.latencies.push(due.elapsed());
                }
                None => ledger.unmatched += 1,
            }
        }
        Ok(())
    }
}

fn amp_input(offer: u64) -> Vec<u8> {
    format!("amp-{offer}").into_bytes()
}

fn amp_frame(offer: u64) -> String {
    let data_hex = amp_input(offer)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        });
    serde_json::json!({ "type": "input", "data_hex": data_hex }).to_string()
}

/// The offer an input's bytes carry.
fn amp_offer_of(bytes: &[u8]) -> Option<u64> {
    std::str::from_utf8(bytes)
        .ok()?
        .strip_prefix("amp-")?
        .parse()
        .ok()
}

/// Every attacker session's outstanding inputs and how each ended.
#[derive(Default)]
struct AmpLedger {
    /// Outstanding offers, by offer, with the session that sent each.
    due: HashMap<u64, (u32, Instant)>,
    offered: u64,
    answered: u64,
    refused_by_code: BTreeMap<String, u64>,
    /// A run input or refusal with no matching offer outstanding.
    unmatched: u64,
    latencies: Vec<Duration>,
    sessions_closed: u32,
}

impl AmpLedger {
    fn settled(&self) -> u64 {
        self.answered + self.refused_by_code.values().sum::<u64>()
    }
}

/// Read one attacker session: an `error` refuses its oldest outstanding
/// offer, since the session answers frames in order. Inputs that ran
/// are settled by [`BurningProgram`]; everything else is ignored.
async fn read_amp_answers(
    mut stream: SplitStream<Socket>,
    session: u32,
    ledger: Arc<Mutex<AmpLedger>>,
) {
    while let Some(message) = stream.next().await {
        let text = match message {
            Ok(Message::Text(text)) => text,
            Ok(_) => continue,
            Err(_) => break,
        };
        let Ok(frame) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if frame.get("type").and_then(serde_json::Value::as_str) != Some("error") {
            continue;
        }
        let mut ledger = ledger.lock().unwrap();
        let oldest = ledger
            .due
            .iter()
            .filter(|(_, (owner, _))| *owner == session)
            .min_by_key(|(offer, _)| **offer)
            .map(|(offer, (_, due))| (*offer, *due));
        match oldest {
            Some((offer, due)) => {
                ledger.due.remove(&offer);
                ledger.latencies.push(due.elapsed());
            }
            None => ledger.unmatched += 1,
        }
        let code = frame
            .get("code")
            .and_then(serde_json::Value::as_str)
            .or_else(|| frame.get("message").and_then(serde_json::Value::as_str))
            .unwrap_or("unspecified")
            .to_owned();
        *ledger.refused_by_code.entry(code).or_default() += 1;
    }
    ledger.lock().unwrap().sessions_closed += 1;
}

#[test]
fn an_expensive_input_flood_keeps_queued_work_bounded_and_the_canary_in_time() {
    let ledger = Arc::new(Mutex::new(AmpLedger::default()));
    let program = BurningProgram {
        ledger: Arc::clone(&ledger),
    };
    let mut fixture = WsFixture::start_with_world(move || {
        WorldHandle::spawn_with_program(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(program),
        )
    });
    let flood = OpenLoopSchedule {
        rate_per_sec: AMP_RATE_PER_SEC,
        duration: AMP_ATTACK,
    };
    let canary = OpenLoopSchedule {
        rate_per_sec: QUIET_RATE_PER_SEC,
        duration: AMP_ATTACK,
    };
    let world = fixture.world.clone();
    let addr = fixture.addr;

    let (ledger, canary_ledger, lateness, max_queued, flood_end, canary_capability) =
        fixture.runtime.block_on(async move {
            let mut sinks = Vec::new();
            let mut readers = Vec::new();
            for session in 0..AMP_SESSIONS {
                let (_, capability) = world
                    .issue(format!("loadgen-amp-{session}"), WorldScopes::GUEST)
                    .await
                    .unwrap();
                let socket = join_with(addr, capability.expose()).await.unwrap();
                let (sink, read) = socket.split();
                readers.push(tokio::spawn(read_amp_answers(
                    read,
                    session,
                    Arc::clone(&ledger),
                )));
                // One writer per session, so a session the server is
                // still answering does not hold back the others' offers.
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
                let writer = tokio::spawn(async move {
                    let mut sink = sink;
                    while let Some(frame) = rx.recv().await {
                        if sink.send(Message::Text(frame.into())).await.is_err() {
                            break;
                        }
                    }
                    sink
                });
                sinks.push((tx, writer));
            }
            let (canary_socket, canary_capability) =
                join(world.clone(), addr, "loadgen-amp-canary".to_owned())
                    .await
                    .unwrap();
            let canary_ledger = Arc::new(Mutex::new(SurgeLedger {
                slots: vec![SurgeSlot::default()],
                ..SurgeLedger::default()
            }));
            let (mut canary_sink, read) = canary_socket.split();
            let canary_reader =
                tokio::spawn(read_surge_answers(read, 0, Arc::clone(&canary_ledger)));

            // The world's queued work, sampled through the attack.
            let sampling = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let sampler = {
                let world = world.clone();
                let sampling = Arc::clone(&sampling);
                tokio::spawn(async move {
                    let mut max_queued = 0_u64;
                    while sampling.load(Ordering::Relaxed) {
                        if let Ok(metrics) = world.metrics().await {
                            max_queued = max_queued.max(metrics.actor_queue_depth);
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    max_queued
                })
            };

            let start = Instant::now();
            let canary_writer = {
                let canary_ledger = Arc::clone(&canary_ledger);
                let capability = canary_capability.clone();
                tokio::spawn(async move {
                    for offer in 0..canary.offers() {
                        let due = start + canary.due_at(offer);
                        tokio::time::sleep_until(due.into()).await;
                        let frame = {
                            let mut ledger = canary_ledger.lock().unwrap();
                            ledger.offered += 1;
                            // Info only: it is answered directly, where a
                            // chat's event can be replaced by a snapshot
                            // once the canary falls behind the flood's
                            // event stream. The canary chats once the
                            // flood ends.
                            ledger.slots[0].infos.push_back(due);
                            info_frame(&capability)
                        };
                        if canary_sink.send(Message::Text(frame.into())).await.is_err() {
                            break;
                        }
                    }
                    canary_sink
                })
            };
            let mut lateness = Duration::ZERO;
            for offer in 0..flood.offers() {
                let due = start + flood.due_at(offer);
                tokio::time::sleep_until(due.into()).await;
                lateness = lateness.max(due.elapsed());
                let session = u32::try_from(offer % u64::from(AMP_SESSIONS)).unwrap();
                {
                    let mut ledger = ledger.lock().unwrap();
                    ledger.offered += 1;
                    ledger.due.insert(offer, (session, due));
                }
                let (tx, _) = &sinks[usize::try_from(session).unwrap()];
                let _ = tx.send(amp_frame(offer));
            }
            let mut canary_sink = canary_writer.await.unwrap();
            let flood_end = Instant::now();

            // Let the backlog drain for one attack-length window, then
            // leave the remainder of AMP_RECOVERY for a fresh canary chat.
            // The attacker's answers are measured, not bounded.
            let drain_until = Instant::now() + AMP_DRAIN;
            let canary_settled = || {
                let canary_ledger = canary_ledger.lock().unwrap();
                canary_ledger.answered() + canary_ledger.refusals
            };
            while (ledger.lock().unwrap().settled() < flood.offers()
                || canary_settled() < canary.offers())
                && Instant::now() < drain_until
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            sampling.store(false, Ordering::Relaxed);
            let max_queued = sampler.await.unwrap();
            let ledger = {
                let mut ledger = ledger.lock().unwrap();
                ledger.latencies.sort_unstable();
                std::mem::take(&mut *ledger)
            };
            let canary_ledger = {
                let mut canary_ledger = canary_ledger.lock().unwrap();
                canary_ledger.latencies.sort_unstable();
                std::mem::take(&mut *canary_ledger)
            };
            for (tx, writer) in sinks {
                drop(tx);
                let mut sink = writer.await.unwrap();
                let _ = sink.close().await;
            }
            let _ = canary_sink.close().await;
            for reader in readers {
                reader.abort();
            }
            canary_reader.abort();
            (
                ledger,
                canary_ledger,
                lateness,
                max_queued,
                flood_end,
                canary_capability,
            )
        });

    let refused: u64 = ledger.refused_by_code.values().sum();
    let unsettled = ledger.offered.saturating_sub(ledger.settled());
    let canary_unsettled = canary_ledger
        .offered
        .saturating_sub(canary_ledger.answered() + canary_ledger.refusals);
    let canary_slowest = canary_ledger.latencies.last().copied().unwrap_or_default();
    println!(
        "loadgen-amplification cost_ms={} sessions={AMP_SESSIONS} per_sec={AMP_RATE_PER_SEC} attack_secs={} offered={} answered={} refused={refused} unmatched={} unsettled={unsettled} p50_us={} p99_us={} slowest_us={} max_queued={max_queued} max_offer_lateness_us={} canary_offered={} canary_answered={} canary_refused={} canary_unsettled={canary_unsettled} canary_slowest_us={}",
        AMP_COST.as_millis(),
        AMP_ATTACK.as_secs(),
        ledger.offered,
        ledger.answered,
        ledger.unmatched,
        latency_at(&ledger.latencies, 500).as_micros(),
        latency_at(&ledger.latencies, 990).as_micros(),
        ledger
            .latencies
            .last()
            .copied()
            .unwrap_or_default()
            .as_micros(),
        lateness.as_micros(),
        canary_ledger.offered,
        canary_ledger.answered(),
        canary_ledger.refusals,
        canary_slowest.as_micros(),
    );
    println!(
        "loadgen-amplification-refusals flood={:?} canary={:?}",
        ledger.refused_by_code, canary_ledger.refusal_examples
    );

    // Every offer ends, answered or refused with the documented
    // overload result, and the sessions stay open.
    assert_eq!(ledger.offered, flood.offers());
    assert_eq!(
        ledger.unmatched, 0,
        "answers arrived with no offer outstanding"
    );
    assert_eq!(
        unsettled, 0,
        "inputs went unanswered past the recovery window"
    );
    assert!(
        ledger
            .refused_by_code
            .keys()
            .all(|code| code == "capacity_overload"),
        "inputs were refused other than as overload: {:?}",
        ledger.refused_by_code
    );
    assert_eq!(
        ledger.sessions_closed, 0,
        "the server closed an attacker session"
    );
    // Work is bounded by C_active: the session answers a frame before
    // it reads the next, so the world never queues more than a command
    // per session, plus the canary's and the sampler's own.
    assert!(
        max_queued <= u64::from(AMP_SESSIONS) + 2,
        "the world queued {max_queued} commands for {AMP_SESSIONS} sessions"
    );
    // The canary's work continues: each operation is answered within
    // D_time or refused as overload, and its session stays open.
    assert_eq!(canary_ledger.offered, canary.offers());
    assert_eq!(canary_unsettled, 0, "canary operations went unanswered");
    assert!(
        canary_ledger
            .refusal_examples
            .iter()
            .all(|example| example.contains("host capacity is temporarily saturated")),
        "the canary was refused other than as overload: {:?}",
        canary_ledger.refusal_examples
    );
    assert_eq!(
        canary_ledger.sessions_closed, 0,
        "the server closed the canary's session"
    );
    assert!(
        canary_slowest < SURGE_DEADLINE,
        "a canary operation took {canary_slowest:?}, over {SURGE_DEADLINE:?}"
    );

    // Recovery: the program is healthy, the canary chats again, and
    // the queues drain and the sessions close.
    let healthy = fixture.runtime.block_on(fixture.world.program_healthy());
    assert_eq!(healthy.ok(), Some(true), "the world program is unhealthy");
    let deadline = flood_end + AMP_RECOVERY;
    let recovered = chat_again_by(&fixture, "amp-canary", &canary_capability, deadline);
    println!("loadgen-amplification-recovery canary={recovered:?}");
    assert!(recovered.is_ok(), "{recovered:?}");
    assert_no_wedge(&fixture, AMP_RECOVERY);
    await_sessions_at_most(&fixture, 0, AMP_RECOVERY);
    fixture.shutdown();
}
