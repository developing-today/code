//! Run with cargo run -p id-client --example journal_handoff.
//! Three disposable journals, only loopback sockets, no relay or credentials.

use std::net::UdpSocket;
use std::time::Duration;

use anyhow::{Result, ensure};
use id_client::{ClientJournal, JournalRoute};
use id_events::event_store::sync::ALPN;
use id_events::event_sync::{EventSyncProtocol, open_gate};
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, TransportAddr};
use p2panda_core::SigningKey;

async fn endpoint() -> Result<Endpoint> {
    Ok(Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")?
        .bind()
        .await?)
}

fn address(endpoint: &Endpoint) -> EndpointAddr {
    EndpointAddr::from_parts(
        endpoint.id(),
        endpoint
            .bound_sockets()
            .iter()
            .copied()
            .map(TransportAddr::Ip),
    )
}

#[tokio::main]
async fn main() -> Result<()> {
    let root = tempfile::tempdir()?;
    let open = |name: &str| {
        ClientJournal::open(
            &root.path().join(name),
            SigningKey::from_bytes(&rand::random::<[u8; 32]>()),
        )
    };
    let journal = open("client")?;
    let remote = open("server")?;
    let replica = open("peer")?;
    let server = endpoint().await?;
    let peer = endpoint().await?;
    let server_router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(remote.events()))
        .spawn();
    let peer_router = Router::builder(peer.clone())
        .accept(ALPN, EventSyncProtocol::new(replica.events()))
        .spawn();
    let client = endpoint().await?;
    let gate = open_gate();
    let preferred = |primary| JournalRoute::PreferPrimary {
        primary,
        peer: address(&peer),
        dial_budget: Duration::from_secs(2),
    };

    let first = journal.save("text/plain", b"Meet by the bridge").await?;
    let start = journal
        .reconnect_via(&client, preferred(address(&server)), &gate, 20)
        .await?;
    ensure!(start.sync.clean && start.destination == server.id() && remote.holds(first).await);
    println!("1. Online. The server holds the first note.");

    let second = journal.save("text/plain", b"Bring a map").await?;
    let reply = replica.save("text/plain", b"On my way").await?;
    // A new network path with no cached server address. A bound UDP
    // socket accepts packets but never answers the primary handshake.
    let changed_network = endpoint().await?;
    let silent = UdpSocket::bind("127.0.0.1:0")?;
    let unavailable =
        EndpointAddr::from_parts(server.id(), [TransportAddr::Ip(silent.local_addr()?)]);
    println!("2. Server path interrupted. Trying the selected peer after two seconds.");
    let handoff = journal
        .reconnect_via(&changed_network, preferred(unavailable), &gate, 20)
        .await?;
    let pending = journal.unsynchronized_for(server.id()).await?;
    ensure!(handoff.fell_back && handoff.sync.clean && handoff.destination == peer.id());
    ensure!(
        replica.holds(second).await && journal.holds(reply).await && !remote.holds(second).await
    );
    ensure!(pending == [second]);
    println!(
        "3. Peer connected. Received the reply. Local notes awaiting the server = {}",
        pending.len()
    );

    let back = journal
        .reconnect_via(&client, preferred(address(&server)), &gate, 20)
        .await?;
    ensure!(back.sync.clean && back.destination == server.id() && !back.fell_back);
    ensure!(remote.holds(second).await && remote.holds(reply).await);
    ensure!(journal.unsynchronized_for(server.id()).await?.is_empty());
    println!(
        "4. Server restored. Both notes and the peer reply are present. No local notes pending."
    );

    let repeat = journal
        .reconnect_via(&client, JournalRoute::Primary(address(&server)), &gate, 1)
        .await?;
    ensure!(repeat.sync.clean && repeat.sync.sent == 0 && repeat.sync.received == 0);
    println!("5. Repeated sync sent and received zero events.");
    server_router.shutdown().await?;
    peer_router.shutdown().await?;
    changed_network.close().await;
    client.close().await;
    Ok(())
}
