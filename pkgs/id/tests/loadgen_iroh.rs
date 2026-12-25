//! The load generator's `Iroh` surface (shared workload generator
//! record §2, implementation order step 5; #5685).
//!
//! A run-created loopback world host serves [`WORLD_ALPN`] on an iroh
//! endpoint with relays and discovery off; each actor dials it from
//! its own client endpoint, as a real client node would, joins with
//! its own guest capability and measures `world_sync` as the round
//! trip from its `chat` frame to its own committed event, the same
//! operation the WebSocket surface measures. Families the world
//! protocol cannot express are refused, never downgraded.
//!
//! The surface reports where it dials (invariant 3): the fixture is on
//! loopback, so honest and adversarial profiles may both run against
//! it, while the same surface aimed at any other address is remote
//! and an adversarial run refuses it without the operator's flag.

#![cfg(feature = "world-state")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::fmt::Write as _;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use common::loadgen::{
    Actor, ErrorClass, MixTable, Modifier, OpError, OpKind, Profile, RunSpec, Scale, Surface,
    Target, TargetLocation, Workload, run,
};
use id::world::{WorldCore, WorldHandle, WorldLimits, WorldScopes};
use id::world_net::{WORLD_ALPN, WorldClient, WorldProtocol};
use id::world_session::WorldService;
use id_caps::abuse_terms::AbuseTerms;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, EndpointId, TransportAddr};
use tokio::runtime::Runtime;

/// How long one frame may take before the operation counts as a
/// timeout. Generous: the loopback round trip is milliseconds.
const FRAME_DEADLINE: Duration = Duration::from_secs(20);

/// The minimum gap between one participant's chat sends: the default
/// chat bucket's refill interval plus 25% headroom (the bench's
/// `chat_pacing` rule, as on the WebSocket surface).
fn chat_interval() -> Duration {
    let terms = AbuseTerms::default().chat;
    let window_ms = u64::from(terms.window_secs) * 1_000;
    let refill_ms = window_ms.div_ceil(u64::from(terms.burst));
    Duration::from_millis(refill_ms + refill_ms.div_ceil(4))
}

/// A loopback-only endpoint: bound to `127.0.0.1` alone, no relay,
/// no discovery.
async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap()
}

/// One actor's live session on the iroh surface: its own client node
/// and its world session stream.
struct IrohSession {
    actor: u32,
    endpoint: Endpoint,
    client: WorldClient,
    sent: u64,
    last_send: Option<Instant>,
    /// Set once a read timed out: the frame reader is not cancel-safe,
    /// so a timeout may have left a partial frame on the stream, and
    /// every later operation on this session is refused rather than
    /// misread.
    desynchronized: bool,
}

/// The run-created loopback host and the client side of the surface.
/// Owns its runtime, so the synchronous [`Target`] contract holds
/// without the caller running one.
struct IrohFixture {
    runtime: Runtime,
    router: Option<Router>,
    host: EndpointId,
    /// The socket addresses each actor dials the host at.
    dial: Vec<SocketAddr>,
    world: WorldHandle,
    pace: Duration,
    /// Sessions connected and not yet disconnected; the teardown
    /// contract says every successful connect is disconnected once.
    open_sessions: u32,
}

impl IrohFixture {
    fn start() -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let (router, host, dial, world) = runtime.block_on(async {
            let host = endpoint().await;
            let world =
                WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
            let service = WorldService::new(world.clone(), Some("loadgen-admin".to_owned()));
            let router = Router::builder(host.clone())
                .accept(WORLD_ALPN, WorldProtocol::new(service))
                .spawn();
            // Dial the host's bound sockets on loopback only.
            let dial = host
                .bound_sockets()
                .iter()
                .map(|bound| {
                    let ip = if bound.ip().is_unspecified() {
                        Ipv4Addr::LOCALHOST.into()
                    } else {
                        bound.ip()
                    };
                    SocketAddr::new(ip, bound.port())
                })
                .collect();
            (router, host.id(), dial, world)
        });
        Self {
            runtime,
            router: Some(router),
            host,
            dial,
            world,
            pace: chat_interval(),
            open_sessions: 0,
        }
    }

    /// Stop the host and wait for its router to finish.
    fn shutdown(&mut self) {
        if let Some(router) = self.router.take() {
            self.runtime.block_on(async move {
                router.shutdown().await.unwrap();
            });
        }
    }
}

impl Drop for IrohFixture {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl IrohFixture {
    /// The host as each actor dials it: its node id at the dial list.
    fn addr(&self) -> EndpointAddr {
        EndpointAddr::from_parts(self.host, self.dial.iter().copied().map(TransportAddr::Ip))
    }
}

fn transport(what: &str, error: impl std::fmt::Display) -> OpError {
    OpError::Rejected {
        class: ErrorClass::Transport,
        message: format!("{what}: {error}"),
    }
}

/// Read frames until one satisfies `done`; an `error` frame, an ended
/// session or the deadline ends the wait with its class.
async fn await_frame(
    client: &mut WorldClient,
    what: &str,
    done: impl Fn(&serde_json::Value) -> bool,
) -> Result<(), OpError> {
    let wait = async {
        loop {
            let frame = match client.recv_json().await {
                Ok(Some(frame)) => frame,
                Ok(None) => return Err(transport(what, "session ended")),
                Err(error) => {
                    return Err(OpError::Rejected {
                        class: ErrorClass::Protocol,
                        message: format!("undecodable frame awaiting {what}: {error:#}"),
                    });
                }
            };
            if frame.get("type").and_then(serde_json::Value::as_str) == Some("error") {
                let code = frame
                    .get("code")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("unspecified");
                let message = frame
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("error frame omitted its message");
                return Err(OpError::Rejected {
                    class: ErrorClass::Refused,
                    message: format!("{code}: {message}"),
                });
            }
            if done(&frame) {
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

impl Target<IrohSession> for IrohFixture {
    fn connect(&mut self, seed: u64, actor: &Actor) -> Result<IrohSession, OpError> {
        let world = self.world.clone();
        let addr = self.addr();
        let name = format!("loadgen-{seed:x}-{}", actor.index);
        let (endpoint, client) = self.runtime.block_on(async move {
            let (_, capability) = world
                .issue(name, WorldScopes::GUEST)
                .await
                .map_err(|error| OpError::Failed(format!("issue capability: {error}")))?;
            let endpoint = endpoint().await;
            let mut client = WorldClient::connect(&endpoint, addr)
                .await
                .map_err(|error| transport("connect", format!("{error:#}")))?;
            let join = serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
                "after": null,
            });
            client
                .send_json(&join)
                .await
                .map_err(|error| transport("send join", format!("{error:#}")))?;
            await_frame(&mut client, "join snapshot", |frame| {
                frame.get("type").and_then(serde_json::Value::as_str) == Some("snapshot")
            })
            .await?;
            Ok::<_, OpError>((endpoint, client))
        })?;
        self.open_sessions += 1;
        Ok(IrohSession {
            actor: actor.index,
            endpoint,
            client,
            sent: 0,
            last_send: None,
            desynchronized: false,
        })
    }

    fn location(&self) -> TargetLocation {
        TargetLocation::of_addresses(self.dial.iter().map(SocketAddr::ip))
    }

    fn execute(
        &mut self,
        session: &mut IrohSession,
        op: OpKind,
        payload: &[u8],
    ) -> Result<Duration, OpError> {
        if op != OpKind::WorldSync {
            return Err(OpError::Unsupported(op));
        }
        if session.desynchronized {
            return Err(transport(
                "world_sync",
                "session abandoned after a timed-out read",
            ));
        }
        let tag = payload.iter().take(8).fold(String::new(), |mut tag, byte| {
            let _ = write!(tag, "{byte:02x}");
            tag
        });
        let text = format!("loadgen a{} op{} {tag}", session.actor, session.sent);
        session.sent += 1;
        let pace = self.pace;
        let last_send = session.last_send;
        let client = &mut session.client;
        // The send time is recorded as soon as the chat is on the wire,
        // so the next send keeps the pace after a refusal too.
        let mut sent_at = None;
        let result = self.runtime.block_on(async {
            if let Some(last) = last_send {
                let ready = last + pace;
                if let Some(wait) = ready.checked_duration_since(Instant::now()) {
                    tokio::time::sleep(wait).await;
                }
            }
            let frame = serde_json::json!({ "type": "chat", "text": text });
            let start = Instant::now();
            client
                .send_json(&frame)
                .await
                .map_err(|error| transport("send chat", format!("{error:#}")))?;
            sent_at = Some(start);
            await_frame(client, "own chat event", |frame| {
                frame.get("type").and_then(serde_json::Value::as_str) == Some("event")
                    && frame.to_string().contains(&text)
            })
            .await?;
            Ok::<_, OpError>(start.elapsed())
        });
        if sent_at.is_some() {
            session.last_send = sent_at;
        }
        if let Err(OpError::Rejected {
            class: ErrorClass::Timeout,
            ..
        }) = &result
        {
            session.desynchronized = true;
        }
        result
    }

    fn disconnect(&mut self, session: IrohSession) -> Result<(), OpError> {
        self.open_sessions -= 1;
        let IrohSession {
            endpoint, client, ..
        } = session;
        client.close();
        self.runtime.block_on(endpoint.close());
        Ok(())
    }
}

fn workload(mix: MixTable, ops_per_actor: u64, warm_up_ops: u64) -> Workload {
    Workload {
        name: "iroh-fixture".to_owned(),
        mix,
        ops_per_actor,
        warm_up_ops,
        payload_bytes: 32,
    }
}

#[test]
fn an_honest_world_sync_run_completes_over_the_loopback_iroh_surface() {
    let mut fixture = IrohFixture::start();
    let spec = RunSpec::honest(
        0x5685,
        workload(MixTable::single(OpKind::WorldSync), 4, 1),
        Scale::S0,
        Surface::Iroh,
    );
    let summary = run(&mut fixture, &spec).unwrap();
    println!("{}", summary.header);
    assert!(
        summary.header.contains("surface=iroh"),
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
fn several_actors_each_dial_from_their_own_node_with_their_own_capability() {
    let mut fixture = IrohFixture::start();
    let mut spec = RunSpec::honest(
        0x5686,
        workload(MixTable::single(OpKind::WorldSync), 2, 0),
        Scale::S1,
        Surface::Iroh,
    );
    // The S1 scale's 32 clients would make a slow unit test; three
    // actors show distinct per-actor nodes and sessions on one host.
    spec.actors = 3;
    let summary = run(&mut fixture, &spec).unwrap();
    assert_eq!(summary.ops, 6);
    assert_eq!(summary.errors, 0, "{:?}", summary.per_kind);
    assert_eq!(fixture.open_sessions, 0);
    fixture.shutdown();
}

#[test]
fn families_the_world_protocol_cannot_express_are_refused_not_downgraded() {
    let mut fixture = IrohFixture::start();
    for kind in OpKind::ALL {
        if kind == OpKind::WorldSync {
            continue;
        }
        let spec = RunSpec::honest(
            7,
            workload(MixTable::single(kind), 1, 0),
            Scale::S0,
            Surface::Iroh,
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
fn the_loopback_fixture_reports_loopback_and_any_other_address_is_remote() {
    let mut fixture = IrohFixture::start();
    assert!(fixture.dial.first().is_some(), "the host bound no socket");
    assert_eq!(fixture.location(), TargetLocation::Loopback);

    // The same surface aimed at a host off loopback is remote, and an
    // adversarial run refuses it before dialing anything.
    let original = fixture.dial.clone();
    let port = original[0].port();
    fixture.dial = vec![SocketAddr::new(Ipv4Addr::new(192, 0, 2, 10).into(), port)];
    assert_eq!(fixture.location(), TargetLocation::Remote);
    let mut attack = RunSpec::honest(
        0x5892,
        workload(MixTable::single(OpKind::WorldSync), 1, 0),
        Scale::S0,
        Surface::Iroh,
    );
    attack.profile = Profile {
        modifier: Modifier::Garbage,
        ..attack.profile
    };
    assert_eq!(
        run(&mut fixture, &attack).unwrap_err(),
        OpError::RemoteTargetRefused
    );
    assert_eq!(fixture.open_sessions, 0, "the guard dialed nothing");

    // Back on the loopback host the same adversarial profile runs with
    // no flag at all: the guard only stands between an attack and a
    // host the run did not create.
    fixture.dial = original;
    let summary = run(&mut fixture, &attack).unwrap();
    assert_eq!(summary.ops, 1);
    assert!(
        summary.header.contains("modifier=garbage"),
        "{}",
        summary.header
    );
    fixture.shutdown();
}
