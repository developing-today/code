//! Fleet fixture. The JSON lines control local tests only.
//! The original binary MessagePack frames traverse two live QUIC links.
use anyhow::{Context as _, Result, ensure};
use ed25519_dalek::SigningKey;
use id_core::frames::MAX_FRAME_BYTES;
use id_store::collab_graph::Session;
use id_web::graph::carrier::{ALPN, LiveCarrier};
use id_web::graph::directory::{Access, Carrier, Directory, Lookup, SignedHint, Target};
use iroh::endpoint::{Endpoint, RelayMode, presets};
use iroh::{EndpointAddr, TransportAddr};
use serde::Deserialize;
use std::io::{self, BufRead as _, Read as _, Write as _};
use std::net::Ipv4Addr;
use std::time::Duration;
use tokio::time::timeout;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    sender: usize,
    doc: String,
    session: String,
    head: String,
    frame: Vec<u8>,
}

struct Link {
    client: LiveCarrier,
    server: LiveCarrier,
}
async fn endpoint(seed: u8) -> Result<Endpoint> {
    Ok(Endpoint::builder(presets::Minimal)
        .secret_key(iroh::SecretKey::from_bytes(&[seed; 32]))
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))?
        .alpns(vec![ALPN.to_vec()])
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?)
}

fn address(node: &Endpoint) -> EndpointAddr {
    let mut address = EndpointAddr::from(node.id());
    for socket in node.bound_sockets().iter() {
        address.addrs.insert(TransportAddr::Ip(*socket));
    }
    address
}

async fn accept(node: &Endpoint, route: &Target, expected: [u8; 32]) -> Result<LiveCarrier> {
    let incoming = node.accept().await.context("listener stopped")?;
    LiveCarrier::accept(
        incoming.await?,
        route,
        *node.id().as_bytes(),
        expected,
        move |peer| peer == expected,
    )
    .await
}

fn target(request: &Request, pin: [u8; 32]) -> Result<Target> {
    let key = SigningKey::from_bytes(&[91; 32]);
    ensure!(pin == key.verifying_key().to_bytes());
    let opening = Session {
        doc: request.doc.clone(),
        session: request.session.clone(),
        host: id_core::hex::hex_encode(&pin),
        initial_head: request.head.clone(),
        initial_version: 0,
    };
    let roster = format!("content/raw-blake3-256.{}", "ac".repeat(32));
    let hint = SignedHint::issue(&key, &opening, &request.head, &roster, 1, 100, 1_000)?;
    let mut directory = Directory::default();
    directory.ingest(&request.doc, pin, &hint.wire()?, 110)?;
    let observed = Some((opening.session.as_str(), opening.initial_head.as_str()));
    let Lookup::Found(found) = directory.lookup(
        &request.doc,
        pin,
        observed,
        110,
        Access::Member,
        Carrier::Iroh,
    ) else {
        anyhow::bail!("signed session did not resolve");
    };
    Ok(found)
}

async fn join(host: &Endpoint, peer: &Endpoint, route: &Target) -> Result<Link> {
    let pin = *host.id().as_bytes();
    let (server, client) = tokio::try_join!(
        accept(host, route, *peer.id().as_bytes()),
        LiveCarrier::connect(peer, address(host), route, move |key| key == pin)
    )?;
    ensure!(server.peer() == *peer.id().as_bytes() && client.peer() == pin);
    Ok(Link { client, server })
}

async fn forward(links: &mut [Link; 2], req: &Request) -> Result<Vec<u8>> {
    let sender = links.get_mut(req.sender).context("unknown browser")?;
    let (_, received) = tokio::try_join!(sender.client.send(&req.frame), sender.server.recv())?;
    let bytes = received.context("sender left")?;
    ensure!(bytes == req.frame, "edit changed on ingress");
    let receiver = &mut links[1 - req.sender];
    let (_, delivered) = tokio::try_join!(receiver.server.send(&bytes), receiver.client.recv())?;
    let result = delivered.context("receiver left")?;
    ensure!(bytes == result, "edit changed on delivery");
    Ok(result)
}

fn request(input: &mut impl io::BufRead) -> Result<Option<Request>> {
    let mut line = Vec::new();
    if input
        .take(4 * MAX_FRAME_BYTES as u64 + 16_384)
        .read_until(b'\n', &mut line)?
        == 0
    {
        return Ok(None);
    }
    ensure!(line.last() == Some(&b'\n'), "incomplete fixture input");
    let packet: Request = serde_json::from_slice(&line)?;
    ensure!((1..=MAX_FRAME_BYTES).contains(&packet.frame.len()));
    Ok(Some(packet))
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut req = request(&mut input)?.context("no browser edits")?;
    let (host, a, b) = tokio::try_join!(endpoint(91), endpoint(92), endpoint(93))?;
    let slot = target(&req, *host.id().as_bytes())?;
    let limit = Duration::from_secs(12);
    let mut links = [
        timeout(limit, join(&host, &a, &slot)).await??,
        timeout(limit, join(&host, &b, &slot)).await??,
    ];
    let mut seen = [0_usize; 2];
    loop {
        ensure!(req.doc == slot.doc && req.session == slot.session && req.head == slot.head);
        let delivered = timeout(limit, forward(&mut links, &req)).await??;
        seen[req.sender] += 1;
        serde_json::to_writer(
            &mut output,
            &serde_json::json!({
                "sender": req.sender, "frame": delivered,
            }),
        )?;
        writeln!(output)?;
        output.flush()?;
        let Some(next) = request(&mut input)? else {
            break;
        };
        req = next;
    }
    ensure!(seen.iter().all(|n| *n > 0), "both browsers must edit");
    for link in &mut links {
        link.client.close().await?;
        link.server.close().await?;
    }
    tokio::join!(host.close(), a.close(), b.close());
    eprintln!("Verified original browser frames over pinned QUIC {seen:?}");
    Ok(())
}
