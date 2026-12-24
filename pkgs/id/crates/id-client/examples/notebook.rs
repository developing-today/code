//! One continuously open field note. Pass --interactive to type the edit
//! and choose the final text after seeing both competing revisions.
//! Add --restart-offline to reopen the saved one-note journal before syncing.
//! Journal references cross Iroh. Content blobs use separate per-replica
//! directories and a verified local copy in this single-process fixture.

use std::fs;
use std::net::{SocketAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use id_client::journal::JournalTraffic;
use id_client::{ClientJournal, JournalMode, JournalPlan, JournalUpdate};
use id_events::event_store::sync::ALPN;
use id_events::event_sync::{EventSyncProtocol, open_gate};
use id_store::documents::DocumentRef;
use id_store::notes::NoteRecord;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey, TransportAddr};
use p2panda_core::{Hash, SigningKey};
use tokio::sync::watch;
use tokio::time::{Instant, timeout};

fn network_key() -> SecretKey {
    SecretKey::from_bytes(&rand::random::<[u8; 32]>())
}

async fn bind(key: SecretKey, addr: SocketAddr) -> Result<Endpoint> {
    Ok(Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .secret_key(key)
        .clear_ip_transports()
        .bind_addr(addr)?
        .bind()
        .await?)
}

fn addr(endpoint: &Endpoint) -> EndpointAddr {
    EndpointAddr::from_parts(
        endpoint.id(),
        endpoint
            .bound_sockets()
            .iter()
            .copied()
            .map(TransportAddr::Ip),
    )
}

struct Notebook {
    journal: Arc<ClientJournal>,
    blobs: PathBuf,
}

impl Notebook {
    fn open(root: &Path, author: &[u8; 32]) -> Result<Self> {
        let blobs = root.join("blobs");
        fs::create_dir_all(&blobs)?;
        let journal = ClientJournal::open(&root.join("journal"), SigningKey::from_bytes(author))?;
        Ok(Self {
            journal: Arc::new(journal),
            blobs,
        })
    }

    fn serve(&self, ep: &Endpoint) -> Router {
        Router::builder(ep.clone())
            .accept(ALPN, EventSyncProtocol::new(self.journal.events()))
            .spawn()
    }

    // Keep the bytes locally before publishing the signed revision.
    async fn write(&self, prior: Option<(Hash, &[Hash])>, text: &str) -> Result<Hash> {
        let payload = text.as_bytes();
        let content = DocumentRef::for_bytes("text/plain", payload)?;
        fs::write(
            self.blobs.join(content.content.to_hex().to_string()),
            payload,
        )?;
        let events = self.journal.events();
        let mut store = events.lock().await;
        match prior {
            None => store.create_note("text/plain", payload),
            Some((note, parents)) => store.revise_note(note, "text/plain", payload, parents),
        }
    }

    async fn read(&self, note: Hash) -> Result<NoteRecord> {
        self.journal.events().lock().await.note_history(note)
    }

    // Only fetch bytes for references the receiving journal already holds.
    async fn fetch(&self, source: &Self, note: Hash) -> Result<usize> {
        let mut bytes = 0;
        for rev in self.read(note).await?.revisions {
            let name = rev.content.content.to_hex().to_string();
            let local = self.blobs.join(&name);
            if local.exists() {
                rev.content.verify_content(&fs::read(local)?)?;
                continue;
            }
            let content = fs::read(source.blobs.join(name))?;
            rev.content.verify_content(&content)?;
            bytes += content.len();
            fs::write(local, content)?;
        }
        Ok(bytes)
    }

    async fn render(
        &self,
        note: Hash,
        primary: EndpointId,
        peer: EndpointId,
    ) -> Result<NoteRecord> {
        let record = self.read(note).await?;
        let server_pending = self.journal.unsynchronized_for(primary).await?.len();
        let peer_pending = self.journal.unsynchronized_for(peer).await?.len();
        println!(
            "\nField notebook   |   selected note {}   |   editor",
            &note.to_hex().to_string()[..8]
        );
        println!(
            "Local revisions {}   |   awaiting server {}   |   awaiting peer {}",
            record.revisions.len(),
            server_pending,
            peer_pending
        );
        if record.heads.len() > 1 {
            println!("Conflict. Review both versions before merging.");
        }
        for head in &record.heads {
            let revision = record.revision(*head).context("missing head")?;
            let blob = fs::read(
                self.blobs
                    .join(revision.content.content.to_hex().to_string()),
            )?;
            revision.content.verify_content(&blob)?;
            println!("  {}", String::from_utf8(blob)?);
        }
        Ok(record)
    }
}

// A new foreground session has no way to consume an old supervisor's updates.
struct Foreground {
    tx: watch::Sender<JournalPlan>,
    rx: watch::Receiver<Option<JournalUpdate>>,
    worker: tokio::task::JoinHandle<Result<()>>,
}

impl Foreground {
    fn start(journal: Arc<ClientJournal>, plan: JournalPlan) -> Self {
        let (tx, plans) = watch::channel(plan);
        let (updates, rx) = watch::channel(None);
        let worker = tokio::spawn(async move {
            journal
                .supervise(
                    plans,
                    updates,
                    &open_gate(),
                    Duration::from_millis(800),
                    Duration::from_millis(500),
                )
                .await
        });
        Self { tx, rx, worker }
    }

    async fn stop(self) -> Result<u64> {
        drop(self.tx);
        self.worker.await??;
        let wakes = self.rx.borrow().as_ref().map_or(0, |last| last.timer_wakes);
        Ok(wakes)
    }
}

async fn confirmed(
    rx: &mut watch::Receiver<Option<JournalUpdate>>,
    revision: u64,
    destination: EndpointId,
    min_wakes: u64,
) -> Result<JournalUpdate> {
    timeout(Duration::from_secs(35), async {
        loop {
            rx.changed().await.context("supervisor stopped")?;
            let Some(update) = rx.borrow_and_update().clone() else {
                continue;
            };
            if update.revision == revision
                && update.timer_wakes >= min_wakes
                && update
                    .delivery
                    .as_ref()
                    .is_some_and(|report| report.destination == destination && report.sync.clean)
            {
                return Ok::<_, anyhow::Error>(update);
            }
        }
    })
    .await
    .context("waiting for automatic sync")?
}

fn edit(prompt: &str, default: &str, interactive: bool) -> Result<String> {
    if !interactive {
        return Ok(default.to_owned());
    }
    println!("{prompt}   [Enter keeps “{default}”]");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let text = line.trim();
    ensure!(
        text.len() <= 4096 && !text.chars().any(char::is_control),
        "enter a short plain text line"
    );
    Ok(if text.is_empty() { default } else { text }.to_owned())
}

#[tokio::main]
async fn main() -> Result<()> {
    let interactive = std::env::args().any(|arg| arg == "--interactive");
    let restart = std::env::args().any(|arg| arg == "--restart-offline");
    run(interactive, restart).await
}

async fn run(interactive: bool, restart: bool) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("client");
    let author = rand::random::<[u8; 32]>();
    let mut client = Notebook::open(&root, &author)?;
    let server = Notebook::open(&temp.path().join("server"), &rand::random())?;
    let replica = Notebook::open(&temp.path().join("replica"), &rand::random())?;
    let local: SocketAddr = "127.0.0.1:0".parse()?;
    let key = network_key();
    let primary = bind(key.clone(), local).await?;
    let peer = bind(network_key(), local).await?;
    let first_router = server.serve(&primary);
    let peer_router = replica.serve(&peer);
    let server_id = primary.id();
    let note = client.write(None, "Meet at the bridge").await?;
    let mut session = Foreground::start(
        client.journal.clone(),
        JournalPlan {
            revision: 1,
            endpoint: bind(network_key(), local).await?,
            primary: addr(&primary),
            mode: JournalMode::PrimaryOnly,
        },
    );
    confirmed(&mut session.rx, 1, server_id, 0).await?;
    let mut copied = server.fetch(&client, note).await?;
    println!("Server confirmed. Authorizing the named peer for this one-note journal.");
    session.tx.send_modify(|plan| {
        plan.revision = 2;
        plan.mode = JournalMode::PeerOnly(addr(&peer));
    });
    confirmed(&mut session.rx, 2, peer.id(), 0).await?;
    copied += replica.fetch(&client, note).await?;
    client.render(note, server_id, peer.id()).await?;

    // The OS has moved onto another network. Keep the server's identity
    // but leave its new address silent. No reconnect command is needed.
    first_router.shutdown().await?;
    let silent = UdpSocket::bind(local)?;
    let new_address = silent.local_addr()?;
    let automatic = |endpoint| JournalPlan {
        revision: 3,
        endpoint,
        primary: EndpointAddr::from_parts(server_id, [TransportAddr::Ip(new_address)]),
        mode: JournalMode::Automatic(addr(&peer)),
    };
    let mut previous_wakes = 0;
    let mut before_restart = JournalTraffic::default();
    let running = if restart {
        // Finish the old exchange before saving. Neither destination can
        // receive this edit until the replacement supervisor starts.
        previous_wakes = session.stop().await?;
        before_restart = client.journal.traffic().await;
        ensure!(before_restart.connections >= 2);
        None
    } else {
        session
            .tx
            .send_replace(automatic(bind(network_key(), local).await?));
        Some(session)
    };
    println!("Server offline. Keep editing the same note.");
    let mine = edit("Your edit", "Meet at the bridge at noon", interactive)?;
    let a = client.write(Some((note, &[note])), &mine).await?;
    let b = replica
        .write(Some((note, &[note])), "Meet by the old bridge")
        .await?;
    let mut session = if let Some(session) = running {
        session
    } else {
        ensure!(!server.journal.holds(a).await && !replica.journal.holds(a).await);
        drop(client);
        let reopened = Instant::now();
        client = Notebook::open(&root, &author)?;
        ensure!(client.journal.traffic().await == JournalTraffic::default());
        // The first local event creates this dedicated journal's only note.
        // Reconstruct the selection and check the actual bytes before dialing.
        let pending = client.journal.unsynchronized().await?;
        ensure!(pending == [note, a], "lost or duplicated a local revision");
        for destination in [server_id, peer.id()] {
            ensure!(client.journal.unsynchronized_for(destination).await? == pending);
        }
        let selected = *pending.first().context("no saved note")?;
        let saved = client.render(selected, server_id, peer.id()).await?;
        ensure!(saved.heads == [a] && saved.revisions.len() == 2);
        let head = saved.revision(a).context("missing saved revision")?;
        head.content.verify_content(mine.as_bytes())?;
        println!(
            "Editor reopened offline in {} ms. Rechecking both destinations.",
            reopened.elapsed().as_millis()
        );
        Foreground::start(
            client.journal.clone(),
            automatic(bind(network_key(), local).await?),
        )
    };
    // Both revisions must have reached the same causal cut before displaying
    // this conflict, including after a long interactive pause.
    let mut handoff = confirmed(&mut session.rx, 3, peer.id(), 0).await?;
    let until = Instant::now() + Duration::from_secs(35);
    while client.read(note).await?.heads.len() != 2
        || replica.read(note).await?.heads.len() != 2
        || !client
            .journal
            .unsynchronized_for(peer.id())
            .await?
            .is_empty()
    {
        ensure!(Instant::now() < until, "edits did not converge");
        handoff = confirmed(&mut session.rx, 3, peer.id(), handoff.timer_wakes + 1).await?;
    }
    ensure!(
        handoff
            .delivery
            .as_ref()
            .is_some_and(|report| report.fell_back)
    );
    copied += client.fetch(&replica, note).await?;
    copied += replica.fetch(&client, note).await?;
    let conflict = client.render(note, server_id, peer.id()).await?;
    ensure!(conflict.heads.contains(&a) && conflict.heads.contains(&b));
    let pending = client.journal.unsynchronized_for(server_id).await?;
    if restart {
        ensure!(pending == [note, a]);
    } else {
        ensure!(pending == [a]);
    }
    let merged = edit("Merged text", "Meet by the old bridge at noon", interactive)?;
    let result = client.write(Some((note, &conflict.heads)), &merged).await?;
    println!("Merged locally. Restoring the server without notifying the editor.");
    let resumed = Instant::now();
    drop(silent);
    let restored = bind(key, new_address).await?;
    let restored_router = server.serve(&restored);
    let back = confirmed(&mut session.rx, 3, server_id, handoff.timer_wakes + 1).await?;
    let recovery = resumed.elapsed();
    copied += server.fetch(&client, note).await?;
    let visible = client.render(note, server_id, peer.id()).await?;
    ensure!(visible.heads == [result] && visible.revisions.len() == 4);
    ensure!(server.read(note).await? == visible);
    for id in [note, a, b, result] {
        ensure!(visible.revision(id).is_some(), "missing expected revision");
    }
    ensure!(
        client
            .journal
            .unsynchronized_for(server_id)
            .await?
            .is_empty()
    );
    let repeat = confirmed(&mut session.rx, 3, server_id, back.timer_wakes + 1).await?;
    let report = repeat.delivery.context("no primary receipt")?;
    ensure!(report.sync.sent == 0 && report.sync.received == 0);
    println!(
        "Server resumed in {} ms. Verified blob bytes copied {}. Timer wakes {}.",
        recovery.as_millis(),
        copied,
        previous_wakes + repeat.timer_wakes
    );
    session.stop().await?;
    let totals = client.journal.traffic().await;
    ensure!(totals.connections >= 3 && totals.sent_bytes > 0 && totals.received_bytes > 0);
    println!(
        "Dialer sampled {} QUIC connections. UDP payload bytes sent {}, received {}.",
        before_restart
            .connections
            .saturating_add(totals.connections),
        before_restart.sent_bytes.saturating_add(totals.sent_bytes),
        before_restart
            .received_bytes
            .saturating_add(totals.received_bytes)
    );
    println!("Repeated sync transferred zero events. Demo files are temporary.");
    restored_router.shutdown().await?;
    peer_router.shutdown().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Oracle: the saved heads and exact pending IDs survive a cold journal
    /// reopen. The two routes converge on four revisions with no repeat sends.
    #[tokio::test]
    async fn test_edit_survives_offline_restart_and_automatic_return() -> anyhow::Result<()> {
        super::run(false, true).await
    }
}
