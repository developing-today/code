//! A shutdown reply is a safe point to reopen the actor's journal.

use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Result, bail, ensure};
use id_worlds::world::{JournalAckMode, WorldCore, WorldHandle, WorldLimits, WorldProgram};
use id_worlds::world_store::FileJournal;
use tokio::sync::oneshot;

// Hold teardown open on a worker until the caller has inspected its reply.
// The timeout only bounds a broken test. No ordering depends on a sleep.
struct DropGate {
    entered: Option<oneshot::Sender<()>>,
    release: mpsc::Receiver<()>,
}

impl WorldProgram for DropGate {}

impl Drop for DropGate {
    fn drop(&mut self) {
        if let Some(entered) = self.entered.take() {
            let _ = entered.send(());
            let _ = self.release.recv_timeout(Duration::from_secs(10));
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_releases_the_journal_before_replying() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("world.jsonl");
    let (journal, _) = FileJournal::open_with_ack_mode(&path, "lobby", JournalAckMode::Sync)?;
    let (entered, dropping) = oneshot::channel();
    let (release, waiting) = mpsc::channel();
    let program = DropGate {
        entered: Some(entered),
        release: waiting,
    };
    let world = WorldHandle::spawn_durable(
        WorldCore::new("lobby", WorldLimits::default())?,
        Box::new(program),
        Some(Box::new(journal)),
    );

    let mut shutdown = std::pin::pin!(world.shutdown());
    tokio::select! {
        biased;
        result = &mut shutdown => bail!("shutdown returned before actor teardown: {result:?}"),
        result = dropping => result?,
    }
    ensure!(
        futures_lite::future::poll_once(&mut shutdown)
            .await
            .is_none()
    );
    release.send(())?;
    shutdown.await?;

    let (_reopened, _) = FileJournal::open_with_ack_mode(&path, "lobby", JournalAckMode::Sync)?;
    Ok(())
}
