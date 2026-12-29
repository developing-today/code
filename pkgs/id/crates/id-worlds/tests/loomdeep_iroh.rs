//! Real Loomdeep turns and cursor recovery over /id-world/1.
//! Requires the Roc-built apps/loomdeep/program/loomdeep.wasm. Run with
//! cargo test -p id-worlds --features sandbox-exec --test loomdeep_iroh -- --ignored --nocapture
//! No public relay, DNS lookup, Cloudflare account or external host.

#![cfg(feature = "sandbox-exec")]

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, RelayMap, TransportAddr};
use serde_json::{Value, json};

use id_worlds::world::{Records, WorldEvent, WorldEventKind, WorldLimits, WorldScopes};
use id_worlds::world_limits::RuntimeLimits;
use id_worlds::world_net::{WORLD_ALPN, WorldClient, WorldProtocol};
use id_worlds::world_session::{WorldService, encode_hex, module_hash};
use id_worlds::world_store::open_world;

async fn endpoint(relay: Option<&RelayMap>) -> Result<Endpoint> {
    let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
    let builder = match relay {
        // The private test relay creates a throwaway, self-signed certificate.
        Some(map) => builder
            .relay_mode(RelayMode::Custom(map.clone()))
            .ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify()),
        None => builder
            .relay_mode(RelayMode::Disabled)
            .bind_addr("127.0.0.1:0")?,
    };
    Ok(builder.bind().await?)
}

async fn room(dir: &Path, wasm: &[u8], reopening: bool) -> Result<WorldService> {
    std::fs::create_dir_all(dir.join("modules"))?;
    let blobs = iroh_blobs::store::mem::MemStore::new();
    let (service, report) = open_world(
        dir,
        "loomdeep",
        WorldLimits::default(),
        RuntimeLimits::default(),
        move |handle| {
            WorldService::new(handle, Some("fixture".to_owned())).with_blob_store(blobs.into())
        },
    )
    .await?;
    ensure!(report.program_error.is_none());
    let hash = module_hash(wasm);
    if reopening {
        ensure!(report.module_hash.as_deref() == Some(hash.as_str()));
    } else {
        service
            .install_wasm(Some("fixture"), wasm.to_vec(), 0, &hash)
            .await
            .map_err(|e| anyhow!("Loomdeep install: {e:?}"))?;
    }
    Ok(service)
}

async fn frame(client: &mut WorldClient, kind: &str) -> Result<Value> {
    loop {
        let reply = client.recv_json().await?.context("unexpected stream end")?;
        if reply["type"] == kind {
            return Ok(reply);
        }
        // Presence updates and presentation frames may interleave. Never
        // skip an event while waiting for the next event or a fresh join.
        ensure!(
            reply["type"] == "view",
            "expected {kind}, got {} ({})",
            reply["type"],
            reply["message"]
        );
    }
}

async fn join(
    peer: &Endpoint,
    addr: &EndpointAddr,
    invitation: &str,
    expected_hash: &str,
    after: Option<u64>,
) -> Result<WorldClient> {
    let mut client = WorldClient::connect(peer, addr.clone()).await?;
    client
        .send_json(&json!({
            "type": "join",
            "capability": invitation,
            "expected_module_hash": expected_hash,
            "after": after,
        }))
        .await?;
    if after.is_none() {
        let reply = frame(&mut client, "snapshot").await?;
        ensure!(reply["snapshot"]["world_id"] == "loomdeep");
        ensure!(frame(&mut client, "view").await?["data"].is_string());
    }
    Ok(client)
}

async fn state(client: &WorldClient, invitation: &str) -> Result<(u64, Records)> {
    client
        .fresh_session()
        .await?
        .records_sequenced(invitation, None)
        .await
}

async fn input(client: &mut WorldClient, command: &str) -> Result<()> {
    let data = encode_hex(command.as_bytes());
    client
        .send_json(&json!({"type":"input","data_hex":data}))
        .await
}

async fn event(client: &mut WorldClient) -> Result<WorldEvent> {
    Ok(serde_json::from_value(
        frame(client, "event").await?["event"].take(),
    )?)
}

async fn turn(
    player: &mut WorldClient,
    other: &mut WorldClient,
    owner: u64,
    command: &str,
) -> Result<WorldEvent> {
    input(player, command).await?;
    let sent = event(player).await?;
    ensure!(sent.participant_id == owner);
    ensure!(sent.kind == WorldEventKind::Input(command.as_bytes().to_vec()));
    ensure!(sent == event(other).await?, "peers saw different events");
    Ok(sent)
}

async fn duel(relay: Option<&RelayMap>) -> Result<Records> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/loomdeep/program/loomdeep.wasm");
    let wasm = std::fs::read(path).context("build apps/loomdeep/program/build.sh first")?;
    // Pin the local build for every dial, including the replacement peer.
    let expected_hash = module_hash(&wasm);
    let dir = tempfile::tempdir()?;
    let service = room(dir.path(), &wasm, false).await?;
    let (m, moss) = service.world().issue("Moss", WorldScopes::GUEST).await?;
    let (i, iris) = service.world().issue("Iris", WorldScopes::GUEST).await?;
    let host = endpoint(relay).await?;
    let router = Router::builder(host.clone())
        .accept(WORLD_ALPN, WorldProtocol::new(service.clone()))
        .spawn();
    let addr = if relay.is_some() {
        host.online().await;
        let addr = host.addr();
        ensure!(addr.ip_addrs().next().is_none() && addr.relay_urls().next().is_some());
        addr
    } else {
        let sockets = host.bound_sockets();
        ensure!(!sockets.is_empty() && sockets.iter().all(|s| s.ip().is_loopback()));
        EndpointAddr::from_parts(host.id(), sockets.iter().copied().map(TransportAddr::Ip))
    };
    let a = endpoint(relay).await?;
    let b = endpoint(relay).await?;
    ensure!(a.id() != b.id() && a.id() != host.id() && b.id() != host.id());
    let mut left = join(&a, &addr, moss.expose(), &expected_hash, None).await?;
    let mut right = join(&b, &addr, iris.expose(), &expected_hash, None).await?;
    turn(&mut left, &mut right, m.id, "p").await?;
    turn(&mut right, &mut left, i.id, "p").await?;
    turn(&mut left, &mut right, m.id, "SNNNNNFNNNNN").await?;
    let last = turn(&mut right, &mut left, i.id, "MNNNNNFNNNNN").await?;

    // Discard the sending peer before reading its acknowledgement. The
    // other peer's event proves the host committed the pending order.
    input(&mut left, "z").await?;
    let missed = event(&mut right).await?;
    ensure!(missed.sequence == last.sequence + 1 && missed.participant_id == m.id);
    left.close();
    a.close().await;
    let pending = state(&right, iris.expose()).await?;
    ensure!(pending.0 == missed.sequence);
    ensure!(pending.1["day"] == 0 && pending.1["moss"]["ready"] == 12);

    let replacement = endpoint(relay).await?;
    ensure!(replacement.id() != a.id());
    let mut left = join(
        &replacement,
        &addr,
        moss.expose(),
        &expected_hash,
        Some(last.sequence),
    )
    .await?;
    ensure!(event(&mut left).await? == missed, "wrong replay on rejoin");
    ensure!(state(&left, moss.expose()).await? == pending);

    // Repeating a pending order appends an input but cannot move the game
    // twice. Iris accepts just one day of the proposed twelve.
    turn(&mut left, &mut right, m.id, "z").await?;
    ensure!(state(&left, moss.expose()).await?.1 == pending.1);
    let done = turn(&mut right, &mut left, i.id, "x").await?;
    let final_state = state(&left, moss.expose()).await?;
    ensure!(final_state == state(&right, iris.expose()).await?);
    ensure!(final_state.0 == done.sequence);
    let records = final_state.1;
    ensure!(records["day"] == 1);
    ensure!(records["moss"]["owner"] == m.id.to_string());
    ensure!(records["iris"]["owner"] == i.id.to_string());
    ensure!(records["iris"]["ram"] == "MN.NNNFNNNNN");
    ensure!(records["iris"]["hp"] == 15 && records["iris"]["ore"] == 7);
    ensure!(records["iris"]["food"] == 21 && records["moss"]["food"] == 21);

    left.close();
    right.close();
    replacement.close().await;
    b.close().await;
    router.shutdown().await?;
    service.world().shutdown().await?;
    drop(service);
    let restored = room(dir.path(), &wasm, true).await?;
    ensure!(restored.world().records().1.as_ref() == &records);
    ensure!(restored.world().snapshot(moss).await?.current_sequence == done.sequence);
    ensure!(restored.world().snapshot(iris).await?.current_sequence == done.sequence);
    restored.world().shutdown().await?;
    Ok(records)
}

// Oracle: both routes must deliver the same events to both participants,
// recover exactly the missed event, reproduce the known one-day Roc result,
// and retain each seat and the complete result after a cold journal reopen.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires the Roc-built Loomdeep module and local UDP and relay sockets"]
async fn loomdeep_direct_and_relay_resume_the_same_turn() -> Result<()> {
    let limit = Duration::from_secs(60);
    let direct = tokio::time::timeout(limit, duel(None))
        .await
        .context("direct timeout")??;
    println!("PASS direct loopback, two players, endpoint replacement and cold reopen");
    let (map, _url, _relay) = iroh::test_utils::run_relay_server().await?;
    let relayed = tokio::time::timeout(limit, duel(Some(&map)))
        .await
        .context("relay timeout")??;
    ensure!(direct == relayed);
    println!(
        "PASS local relay only, two players, endpoint replacement and cold reopen, records identical"
    );
    Ok(())
}
