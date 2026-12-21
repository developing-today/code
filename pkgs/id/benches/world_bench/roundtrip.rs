//! Transport adapters for the `session_roundtrip` workload
//! (#18619, #18726): iroh (loopback direct and through a local
//! relay), WebSocket and SSH exec, plus the two-machine iroh run
//! over a real network (`wan`).
//!
//! Split from `world_bench.rs` for the production-line guard
//! (#1411), following the `world_bench/stress.rs` pattern. Shared
//! harness helpers stay in the parent and are reached through
//! `super::`.

use super::*;

/// The iroh transport adapter for `session_roundtrip` (#18619): serve
/// the same hub shape as the WebSocket adapter (the bench's durable
/// opener, default world `lobby`) over the real `/id-world/1` protocol
/// on a loopback iroh endpoint with relays disabled, then dial it from
/// a second endpoint by its direct socket addresses. Per rep the
/// client opens a session, joins with a guest capability the world
/// issued, and per round sends one chat frame and waits for that
/// chat's own event frame. The sample is the full carrier round trip:
/// QUIC stream out, session driver, world journal + broadcast, QUIC
/// stream back. Sends are paced below the default per-participant chat
/// abuse rate; the pacing sleep is outside the measured interval.
/// Join→snapshot latency is printed as a bench line.
///
/// With `relayed` set, the same session goes through an in-process
/// local relay (iroh's `run_relay_server`) instead: both endpoints
/// use that relay alone and have their IP transports cleared, so the
/// connection cannot upgrade to a direct path, and the client dials
/// the host by its relay address. That run is the `iroh` interface's
/// `standard-relay-local` configuration.
pub(super) async fn bench_session_roundtrip_iroh(
    root: &Path,
    rounds: u64,
    reps: usize,
    relayed: bool,
) -> Result<Vec<f64>> {
    use id::world::WorldScopes;
    use id::world_net::{WORLD_ALPN, WorldClient, WorldProtocol};
    use iroh::endpoint::{RelayMode, presets};
    use iroh::protocol::Router;
    use iroh::{Endpoint, EndpointAddr, RelayMap, TransportAddr};

    async fn loopback_endpoint() -> Result<Endpoint> {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .context("bind a loopback iroh endpoint")
    }

    async fn relay_only_endpoint(relays: &RelayMap) -> Result<Endpoint> {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Custom(relays.clone()))
            .ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify())
            .clear_ip_transports()
            .bind()
            .await
            .context("bind a relay-only iroh endpoint")
    }

    /// Read frames until one of `kind` arrives whose text contains
    /// `needle`; view frames and other classes interleave.
    async fn await_frame(client: &mut WorldClient, kind: &str, needle: &str) -> Result<()> {
        loop {
            let frame = client.recv_json();
            let frame = tokio::time::timeout(Duration::from_secs(30), frame)
                .await
                .with_context(|| {
                    format!("timed out waiting for {kind} frame containing {needle:?}")
                })??
                .context("iroh session closed before the awaited frame")?;
            reject_roundtrip_server_error("iroh", kind, needle, &frame)?;
            if frame.get("type").and_then(serde_json::Value::as_str) == Some(kind)
                && frame.to_string().contains(needle)
            {
                return Ok(());
            }
        }
    }

    let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
    let opener = Arc::new(DurableBenchOpener {
        root: root.to_owned(),
        limits: WorldLimits::default(),
        runtime: RuntimeLimits::default(),
        blobs,
        counter_hash: module_hash(COUNTER_WASM),
    });
    let hub = WorldHub::new(
        opener,
        Some("bench-roundtrip".to_owned()),
        "lobby",
        HubLimits::default(),
    );
    let lobby = hub.open_default().await?;

    // The relay server lives until the end of the run; dropping the
    // guard stops it.
    let relay = if relayed {
        Some(
            iroh::test_utils::run_relay_server()
                .await
                .context("start the local relay")?,
        )
    } else {
        None
    };
    let host = match &relay {
        Some((relays, _, _)) => relay_only_endpoint(relays).await?,
        None => loopback_endpoint().await?,
    };
    let router = Router::builder(host.clone())
        .accept(WORLD_ALPN, WorldProtocol::new(hub))
        .spawn();
    let (addr, client_endpoint) = match &relay {
        Some((relays, _, _)) => {
            tokio::time::timeout(Duration::from_secs(30), host.online())
                .await
                .context("the host found no home relay within 30 s")?;
            (host.addr(), relay_only_endpoint(relays).await?)
        }
        None => (
            EndpointAddr::from_parts(
                host.id(),
                host.bound_sockets().iter().map(|socket| {
                    let ip = if socket.ip().is_unspecified() {
                        std::net::Ipv4Addr::LOCALHOST.into()
                    } else {
                        socket.ip()
                    };
                    TransportAddr::Ip(std::net::SocketAddr::new(ip, socket.port()))
                }),
            ),
            loopback_endpoint().await?,
        ),
    };

    let mut samples = Vec::new();
    let mut join_samples = Vec::with_capacity(reps);
    let chat_interval = chat_pacing::session_chat_interval();
    for rep in 0..reps {
        let (_, capability) = lobby
            .world()
            .issue(format!("bench-roundtrip-{rep}"), WorldScopes::GUEST)
            .await
            .context("issue a guest capability")?;
        let mut client = WorldClient::connect(&client_endpoint, addr.clone()).await?;
        let join_start = Instant::now();
        client
            .send_json(&serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
                "after": null,
            }))
            .await?;
        await_frame(&mut client, "snapshot", "").await?;
        join_samples.push(join_start.elapsed().as_micros() as f64);
        for round in 0..rounds {
            if round > 0 {
                tokio::time::sleep(chat_interval).await;
            }
            let text = format!("roundtrip rep {rep} round {round}");
            let start = Instant::now();
            client
                .send_json(&serde_json::json!({"type": "chat", "text": text}))
                .await?;
            await_frame(&mut client, "event", &text).await?;
            samples.push(start.elapsed().as_micros() as f64);
        }
    }
    let join_line = if relayed {
        "session_roundtrip_join_iroh_relay"
    } else {
        "session_roundtrip_join_iroh"
    };
    let join_min = join_samples.iter().copied().fold(f64::INFINITY, f64::min);
    println!(
        "bench {join_line} unit=us_per_join median={:.3} min={join_min:.3} reps={}",
        median(join_samples),
        reps
    );
    client_endpoint.close().await;
    router.shutdown().await?;
    host.close().await;
    drop(relay);
    Ok(samples)
}

/// Measure host fan-out through the real loopback Iroh session transport
/// (#19835). The server accepts the same `/id-world/1` protocol as a
/// deployed host; N independently connected guest sessions join one world,
/// then one client publishes paced chat events while every session receives
/// each event concurrently. This is deliberately separate from the
/// in-process broadcast profile: it includes QUIC framing, session drivers,
/// world broadcast, and client reads.
pub(super) async fn bench_capacity_transport_iroh(root: &Path) -> Result<()> {
    use id::world::{WorldLimits, WorldScopes};
    use id::world_hub::{HubLimits, WorldHub};
    use id::world_net::{WORLD_ALPN, WorldClient, WorldProtocol};
    use iroh::endpoint::{RelayMode, presets};
    use iroh::protocol::Router;
    use iroh::{Endpoint, EndpointAddr, TransportAddr};
    use tokio::task::JoinSet;

    async fn loopback_endpoint() -> Result<Endpoint> {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .context("bind a capacity-profile loopback Iroh endpoint")
    }

    async fn await_capacity_frame(
        client: &mut WorldClient,
        kind: &str,
        needle: &str,
        started: Instant,
    ) -> Result<Duration> {
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(30), client.recv_json())
                .await
                .with_context(|| format!("timed out waiting for Iroh {kind} frame"))??
                .context("Iroh session closed before the awaited frame")?;
            reject_roundtrip_server_error("iroh-capacity", kind, needle, &frame)?;
            if frame.get("type").and_then(serde_json::Value::as_str) == Some(kind)
                && (needle.is_empty() || frame.to_string().contains(needle))
            {
                return Ok(started.elapsed());
            }
        }
    }

    let host_class =
        std::env::var("ID_BENCH_MACHINE_CLASS").unwrap_or_else(|_| "unclassified".to_owned());
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let rounds = 20_u64;
    let chat_interval = chat_pacing::session_chat_interval();

    for recipients in [32_usize, 256, 320] {
        let profile_root = root.join(format!("iroh-capacity-{recipients}"));
        std::fs::create_dir_all(&profile_root)?;
        let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
        let mut limits = WorldLimits::default();
        // This is a benchmark-only fixture setting. Production participant
        // limits are not changed by the measurement.
        limits.participants = recipients;
        let opener = Arc::new(DurableBenchOpener {
            root: profile_root,
            limits,
            runtime: RuntimeLimits::default(),
            blobs,
            counter_hash: module_hash(COUNTER_WASM),
        });
        let hub = WorldHub::new(
            opener,
            Some("bench-capacity-transport".to_owned()),
            "lobby",
            HubLimits::default(),
        );
        let lobby = hub.open_default().await?;
        let host_endpoint = loopback_endpoint().await?;
        let router = Router::builder(host_endpoint.clone())
            .accept(WORLD_ALPN, WorldProtocol::new(hub.clone()))
            .spawn();
        let addr = EndpointAddr::from_parts(
            host_endpoint.id(),
            host_endpoint.bound_sockets().iter().map(|socket| {
                let ip = if socket.ip().is_unspecified() {
                    std::net::Ipv4Addr::LOCALHOST.into()
                } else {
                    socket.ip()
                };
                TransportAddr::Ip(std::net::SocketAddr::new(ip, socket.port()))
            }),
        );
        // Give every simulated recipient its own endpoint identity. Reusing
        // one endpoint for hundreds of connections to the same peer hits
        // Iroh's per-peer transport cap and does not model independent
        // participants.
        let mut client_endpoints = Vec::with_capacity(recipients);
        let mut clients = Vec::with_capacity(recipients);
        for index in 0..recipients {
            let client_endpoint = loopback_endpoint().await?;
            let mut client = WorldClient::connect(&client_endpoint, addr.clone()).await?;
            let (_, capability) = lobby
                .world()
                .issue(
                    format!("capacity-transport-{recipients}-{index}"),
                    WorldScopes::GUEST,
                )
                .await?;
            client
                .send_json(&serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "after": null,
                }))
                .await?;
            await_capacity_frame(&mut client, "snapshot", "", Instant::now()).await?;
            client_endpoints.push(client_endpoint);
            clients.push(client);
        }

        let mut fanout_samples = Vec::with_capacity(rounds as usize);
        for round in 0..rounds {
            if round > 0 {
                tokio::time::sleep(chat_interval).await;
            }
            let text = format!("capacity-transport-{recipients}-round-{round}");
            let started = Instant::now();
            let mut sender = clients.remove(0);
            let mut waiters = JoinSet::new();
            for mut client in clients.drain(..) {
                let expected = text.clone();
                waiters.spawn(async move {
                    let elapsed =
                        await_capacity_frame(&mut client, "event", &expected, started).await?;
                    Ok::<_, anyhow::Error>((client, elapsed))
                });
            }
            sender
                .send_json(&serde_json::json!({"type": "chat", "text": text}))
                .await?;
            let mut max_latency =
                await_capacity_frame(&mut sender, "event", &text, started).await?;
            let mut connected = Vec::with_capacity(recipients);
            connected.push(sender);
            while let Some(result) = waiters.join_next().await {
                let (client, latency) = result.context("Iroh capacity reader task panicked")??;
                max_latency = max_latency.max(latency);
                connected.push(client);
            }
            clients = connected;
            fanout_samples.push(max_latency);
        }

        let capacity = hub.capacity_metrics();
        let send_latency = &capacity.outbound.send_latency;
        let capacity_wall = if capacity.outbound.refused_frames == 0 {
            format!("none_observed_through_{recipients}")
        } else {
            "transport_refusal_observed".to_owned()
        };
        println!(
            "profile capacity_transport recipients={recipients} host_class={host_class} threads={threads} transport=iroh_loopback_direct rounds={rounds} client_fanout_p50_us={:.0} client_fanout_p95_us={:.0} client_fanout_p99_us={:.0} server_send_p50_us={} server_send_p95_us={} server_send_p99_us={} max_session_backlog_bytes={} oldest_queue_age_ms={} delivered_frames={} delivered_bytes={} refused_frames={} capacity_wall={capacity_wall}",
            super::percentile(&fanout_samples, 0.50) * 1_000.0,
            super::percentile(&fanout_samples, 0.95) * 1_000.0,
            super::percentile(&fanout_samples, 0.99) * 1_000.0,
            send_latency.p50_us().unwrap_or(0),
            send_latency.p95_us().unwrap_or(0),
            send_latency.p99_us().unwrap_or(0),
            capacity.max_session_queued_bytes,
            capacity.oldest_session_queued_age_ms,
            capacity.outbound.delivered_frames,
            capacity.outbound.delivered_bytes,
            capacity.outbound.refused_frames,
        );
        drop(clients);
        drop(lobby);
        for endpoint in client_endpoints {
            endpoint.close().await;
        }
        router.shutdown().await?;
        host_endpoint.close().await;
        drop(hub);
    }
    Ok(())
}

/// The ssh-exec transport adapter for `session_roundtrip` (#18619):
/// serve the same hub shape as the other adapters (the bench's durable
/// opener, default world `lobby`) with the real world SSH server on an
/// ephemeral loopback port, then open a frame session over an SSH exec
/// channel with `connect_frames`, trusting the host key by its
/// fingerprint. Per rep the client opens a fresh SSH connection, joins
/// with a guest capability the world issued, and per round sends one
/// chat frame and waits for that chat's own event frame. The sample is
/// the full carrier round trip: SSH channel data out, session driver,
/// world journal + broadcast, SSH channel data back. Sends are paced
/// below the default per-participant chat abuse rate; the pacing sleep
/// is outside the measured interval. Join→snapshot latency is printed
/// as a bench line, not a cell.
#[cfg(feature = "ssh")]
pub(super) async fn bench_session_roundtrip_ssh(
    root: &Path,
    rounds: u64,
    reps: usize,
) -> Result<Vec<f64>> {
    use id::frames::{read_frame_from, write_frame_to};
    use id::world_ssh::{
        HostKeyCheck, SshTarget, connect_frames, host_key_fingerprint, load_or_create_host_key,
    };

    /// Read frames until one of `kind` arrives whose text contains
    /// `needle`; view frames and other classes interleave, and frames
    /// that are not JSON (binary view payloads) are skipped.
    async fn await_frame<R: tokio::io::AsyncRead + Unpin>(
        recv: &mut R,
        kind: &str,
        needle: &str,
    ) -> Result<()> {
        loop {
            let body = tokio::time::timeout(Duration::from_secs(30), read_frame_from(recv))
                .await
                .with_context(|| {
                    format!("timed out waiting for SSH {kind} frame containing {needle:?}")
                })??
                .context("ssh exec session closed before the awaited frame")?;
            let Ok(frame) = serde_json::from_slice::<serde_json::Value>(&body) else {
                continue;
            };
            reject_roundtrip_server_error("ssh-exec", kind, needle, &frame)?;
            if frame.get("type").and_then(serde_json::Value::as_str) == Some(kind)
                && frame.to_string().contains(needle)
            {
                return Ok(());
            }
        }
    }

    std::fs::create_dir_all(root)?;
    let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
    let opener = Arc::new(DurableBenchOpener {
        root: root.to_owned(),
        limits: WorldLimits::default(),
        runtime: RuntimeLimits::default(),
        blobs: blobs.clone(),
        counter_hash: module_hash(COUNTER_WASM),
    });
    let hub = WorldHub::new(
        opener,
        Some("bench-roundtrip".to_owned()),
        "lobby",
        HubLimits::default(),
    );
    let lobby = hub.open_default().await?;

    let key_path = root.join("ssh_host_key");
    let host_key = load_or_create_host_key(
        key_path
            .to_str()
            .context("the bench directory is not valid UTF-8")?,
    )
    .await?;
    let fingerprint = host_key_fingerprint(&host_key);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let server = tokio::spawn(id::world_ssh::serve(listener, hub, host_key, blobs));
    let target = SshTarget {
        user: "id".to_owned(),
        host: "127.0.0.1".to_owned(),
        port,
    };

    let mut samples = Vec::new();
    let mut join_samples = Vec::with_capacity(reps);
    let chat_interval = chat_pacing::session_chat_interval();
    for rep in 0..reps {
        let (_, capability) = lobby
            .world()
            .issue(format!("bench-roundtrip-ssh-{rep}"), WorldScopes::GUEST)
            .await
            .context("issue a guest capability")?;
        let (connection, stream) =
            connect_frames(&target, HostKeyCheck::Fingerprint(fingerprint.clone())).await?;
        let (mut recv, mut send) = tokio::io::split(stream);
        let join_start = Instant::now();
        let join = serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
            "after": null,
        });
        write_frame_to(&mut send, join.to_string().as_bytes()).await?;
        await_frame(&mut recv, "snapshot", "").await?;
        join_samples.push(join_start.elapsed().as_micros() as f64);
        for round in 0..rounds {
            if round > 0 {
                tokio::time::sleep(chat_interval).await;
            }
            let text = format!("roundtrip rep {rep} round {round}");
            let chat = serde_json::json!({"type": "chat", "text": text});
            let start = Instant::now();
            write_frame_to(&mut send, chat.to_string().as_bytes()).await?;
            await_frame(&mut recv, "event", &text).await?;
            samples.push(start.elapsed().as_micros() as f64);
        }
        drop(send);
        drop(recv);
        drop(connection);
    }
    let join_min = join_samples.iter().copied().fold(f64::INFINITY, f64::min);
    println!(
        "bench session_roundtrip_join_ssh unit=us_per_join median={:.3} min={join_min:.3} reps={}",
        median(join_samples),
        reps
    );
    server.abort();
    Ok(samples)
}

/// The WebSocket transport adapter for `session_roundtrip` (#18726):
/// serve the real world bridge (`id-web`'s `world_routes()` over a
/// hub on the bench's durable opener) on an ephemeral loopback port,
/// then drive it with a `tokio-tungstenite` client — join the lobby,
/// then per round send one chat frame and wait for its own event
/// frame back. The sample is the full carrier round trip: WS frame
/// out, session driver, world journal + broadcast, WS frame back.
/// Sends are paced below the default per-participant chat abuse rate;
/// the pacing sleep is outside the measured interval. Join→snapshot
/// latency is printed as a bench line, not a cell (the matrix metric
/// is the round trip).
#[cfg(feature = "web")]
pub(super) async fn bench_session_roundtrip_ws(
    root: &Path,
    rounds: u64,
    reps: usize,
) -> Result<Vec<f64>> {
    use futures_util::{SinkExt, StreamExt};
    use id::web::world_ws::{HeldHttpsSessions, WorldWebState, world_routes};
    use tokio_tungstenite::tungstenite::Message;

    let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
    let opener = Arc::new(DurableBenchOpener {
        root: root.to_owned(),
        limits: WorldLimits::default(),
        runtime: RuntimeLimits::default(),
        blobs,
        counter_hash: module_hash(COUNTER_WASM),
    });
    let hub = WorldHub::new(
        opener,
        Some("bench-roundtrip".to_owned()),
        "lobby",
        HubLimits::default(),
    );
    let lobby = hub.open_default().await?;
    let app = world_routes().with_state(WorldWebState {
        hub: Some(hub),
        cookie_secure: false,
        https_sessions: HeldHttpsSessions::default(),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let mut samples = Vec::new();
    let mut join_samples = Vec::with_capacity(reps);
    let chat_interval = chat_pacing::session_chat_interval();
    for rep in 0..reps {
        let (_, capability) = lobby
            .world()
            .issue(format!("bench-roundtrip-ws-{rep}"), WorldScopes::GUEST)
            .await
            .context("issue a guest capability for the WebSocket bench")?;
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://{addr}/ws/world")).await?;
        let join_start = Instant::now();
        socket
            .send(Message::Text(
                serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "after": null,
                })
                .to_string()
                .into(),
            ))
            .await?;
        // The join is answered by the session snapshot; other frame
        // classes (view) may interleave, so read until it lands.
        loop {
            let message = tokio::time::timeout(Duration::from_secs(30), socket.next())
                .await
                .context("timed out waiting for WebSocket join snapshot")?
                .context("socket closed before the join snapshot")??;
            if let Message::Text(text) = message
                && let Ok(frame) = serde_json::from_str::<serde_json::Value>(&text)
            {
                reject_roundtrip_server_error("websocket", "snapshot", "", &frame)?;
                if text.contains("\"snapshot\"") {
                    break;
                }
            }
        }
        join_samples.push(join_start.elapsed().as_micros() as f64);
        for round in 0..rounds {
            if round > 0 {
                tokio::time::sleep(chat_interval).await;
            }
            let text = format!("roundtrip rep {rep} round {round}");
            let start = Instant::now();
            socket
                .send(Message::Text(
                    format!(r#"{{"type":"chat","text":"{text}"}}"#).into(),
                ))
                .await?;
            // Wait for this chat's own event frame; view frames and
            // keepalives interleave and are not the round trip.
            loop {
                let message = tokio::time::timeout(Duration::from_secs(30), socket.next())
                    .await
                    .with_context(|| {
                        format!("timed out waiting for WebSocket event containing {text:?}")
                    })?
                    .context("socket closed during a round trip")??;
                if let Message::Text(frame_text) = message
                    && let Ok(frame) = serde_json::from_str::<serde_json::Value>(&frame_text)
                {
                    reject_roundtrip_server_error("websocket", "event", &text, &frame)?;
                    if frame_text.contains("\"event\"") && frame_text.contains(&text) {
                        break;
                    }
                }
            }
            samples.push(start.elapsed().as_micros() as f64);
        }
        let _ = socket.close(None).await;
    }
    let join_min = join_samples.iter().copied().fold(f64::INFINITY, f64::min);
    println!(
        "bench session_roundtrip_join unit=us_per_join median={:.3} min={join_min:.3} reps={}",
        median(join_samples),
        reps
    );
    server.abort();
    Ok(samples)
}

/// The two-machine `session_roundtrip` run over a real network
/// (#18619, last criterion). The loopback and local-relay adapters
/// above keep both ends in one process; this splits them across two
/// processes on two machines, joined over the public internet with
/// iroh's default (n0) relays and address discovery, so the path is
/// whatever the network gives: a direct holepunched connection or a
/// relayed one.
///
/// The host serves the bench hub, issues one guest capability per
/// repetition up front, and writes a rendezvous file (its endpoint
/// address and the capabilities) for the operator to carry to the
/// client machine. It then keeps serving until a done file appears
/// or the wait runs out. The client reads the rendezvous file and
/// runs the same join + paced chat round trips as the loopback
/// adapter, printing `session_roundtrip_iroh_wan` lines.
///
/// Configuration is by environment, because the two roles run as two
/// separate `--only` invocations:
/// - `ID_BENCH_WAN_RENDEZVOUS`: rendezvous file path (both roles).
/// - `ID_BENCH_WAN_DONE`: the file whose appearance stops the host.
/// - `ID_BENCH_WAN_WAIT_SECS`: how long the host waits (default 1800).
pub(super) mod wan {
    use super::super::*;

    use id::world::WorldScopes;
    use id::world_net::{WORLD_ALPN, WorldClient, WorldProtocol};
    use iroh::endpoint::presets;
    use iroh::protocol::Router;
    use iroh::{Endpoint, EndpointAddr};

    /// What the host hands the client: where to dial and one guest
    /// capability per repetition.
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Rendezvous {
        addr: EndpointAddr,
        capabilities: Vec<String>,
    }

    fn env_path(name: &str) -> Result<PathBuf> {
        std::env::var_os(name)
            .map(PathBuf::from)
            .with_context(|| format!("{name} must name the rendezvous/done file path"))
    }

    fn host_wait() -> Result<Duration> {
        match std::env::var("ID_BENCH_WAN_WAIT_SECS") {
            Ok(value) => Ok(Duration::from_secs(value.parse().with_context(|| {
                format!("ID_BENCH_WAN_WAIT_SECS={value:?} is not a whole number of seconds")
            })?)),
            Err(_) => Ok(Duration::from_secs(1800)),
        }
    }

    async fn public_endpoint() -> Result<Endpoint> {
        Endpoint::builder(presets::N0)
            .bind()
            .await
            .context("bind an iroh endpoint with the default relays")
    }

    /// Serve the bench hub until the client signals done.
    pub(in super::super) async fn host(root: &Path, reps: usize) -> Result<()> {
        let rendezvous_path = env_path("ID_BENCH_WAN_RENDEZVOUS")?;
        let done_path = env_path("ID_BENCH_WAN_DONE")?;
        let wait = host_wait()?;

        let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
        let opener = Arc::new(DurableBenchOpener {
            root: root.to_owned(),
            limits: WorldLimits::default(),
            runtime: RuntimeLimits::default(),
            blobs,
            counter_hash: module_hash(COUNTER_WASM),
        });
        let hub = WorldHub::new(
            opener,
            Some("bench-roundtrip-wan".to_owned()),
            "lobby",
            HubLimits::default(),
        );
        let lobby = hub.open_default().await?;

        let endpoint = public_endpoint().await?;
        let router = Router::builder(endpoint.clone())
            .accept(WORLD_ALPN, WorldProtocol::new(hub))
            .spawn();
        tokio::time::timeout(Duration::from_secs(60), endpoint.online())
            .await
            .context("the host found no home relay within 60 s")?;

        let mut capabilities = Vec::with_capacity(reps);
        for rep in 0..reps {
            let (_, capability) = lobby
                .world()
                .issue(format!("bench-roundtrip-wan-{rep}"), WorldScopes::GUEST)
                .await
                .context("issue a guest capability")?;
            capabilities.push(capability.expose().to_owned());
        }
        let rendezvous = Rendezvous {
            addr: endpoint.addr(),
            capabilities,
        };
        // Write then rename, so a reader never sees a partial file.
        let partial = rendezvous_path.with_extension("partial");
        std::fs::write(&partial, serde_json::to_vec(&rendezvous)?)
            .with_context(|| format!("write {}", partial.display()))?;
        std::fs::rename(&partial, &rendezvous_path)
            .with_context(|| format!("publish {}", rendezvous_path.display()))?;
        println!(
            "wan host serving endpoint={} reps={reps} rendezvous={}",
            endpoint.id(),
            rendezvous_path.display()
        );

        let deadline = Instant::now() + wait;
        let finished = loop {
            if done_path.exists() {
                break true;
            }
            if Instant::now() >= deadline {
                break false;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        };
        router.shutdown().await?;
        endpoint.close().await;
        ensure!(
            finished,
            "no done file at {} within {} s",
            done_path.display(),
            wait.as_secs()
        );
        println!("wan host done");
        Ok(())
    }

    /// Read frames until one of `kind` arrives whose text contains
    /// `needle`, with a timeout sized for a real network.
    async fn await_frame(client: &mut WorldClient, kind: &str, needle: &str) -> Result<()> {
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(60), client.recv_json())
                .await
                .with_context(|| {
                    format!("timed out waiting for {kind} frame containing {needle:?}")
                })??
                .context("iroh session closed before the awaited frame")?;
            reject_roundtrip_server_error("iroh-wan", kind, needle, &frame)?;
            if frame.get("type").and_then(serde_json::Value::as_str) == Some(kind)
                && frame.to_string().contains(needle)
            {
                return Ok(());
            }
        }
    }

    /// Dial the host named in the rendezvous file and measure join
    /// latency and paced chat round trips; returns the round-trip
    /// samples in microseconds.
    pub(in super::super) async fn client(rounds: u64) -> Result<Vec<f64>> {
        let rendezvous_path = env_path("ID_BENCH_WAN_RENDEZVOUS")?;
        let raw = std::fs::read(&rendezvous_path)
            .with_context(|| format!("read {}", rendezvous_path.display()))?;
        let rendezvous: Rendezvous =
            serde_json::from_slice(&raw).context("parse the rendezvous file")?;
        ensure!(
            !rendezvous.capabilities.is_empty(),
            "the rendezvous file carries no capabilities"
        );

        let endpoint = public_endpoint().await?;
        tokio::time::timeout(Duration::from_secs(60), endpoint.online())
            .await
            .context("the client found no home relay within 60 s")?;

        let chat_interval = chat_pacing::session_chat_interval();
        let mut samples = Vec::new();
        let mut join_samples = Vec::with_capacity(rendezvous.capabilities.len());
        for (rep, capability) in rendezvous.capabilities.iter().enumerate() {
            let mut client = WorldClient::connect(&endpoint, rendezvous.addr.clone()).await?;
            let join_start = Instant::now();
            client
                .send_json(&serde_json::json!({
                    "type": "join",
                    "capability": capability,
                    "after": null,
                }))
                .await?;
            await_frame(&mut client, "snapshot", "").await?;
            join_samples.push(join_start.elapsed().as_micros() as f64);
            for round in 0..rounds {
                if round > 0 {
                    tokio::time::sleep(chat_interval).await;
                }
                let text = format!("wan roundtrip rep {rep} round {round}");
                let start = Instant::now();
                client
                    .send_json(&serde_json::json!({"type": "chat", "text": text}))
                    .await?;
                await_frame(&mut client, "event", &text).await?;
                samples.push(start.elapsed().as_micros() as f64);
            }
        }
        let reps = join_samples.len();
        let join_min = join_samples.iter().copied().fold(f64::INFINITY, f64::min);
        println!(
            "bench session_roundtrip_join_iroh_wan unit=us_per_join median={:.3} min={join_min:.3} reps={reps}",
            median(join_samples),
        );
        endpoint.close().await;
        Ok(samples)
    }
}
