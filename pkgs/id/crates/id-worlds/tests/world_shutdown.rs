//! A shutdown reply is a safe point to reopen the actor's journal.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use id_worlds::world::{
    EmptyWorldProgram, JoinCapability, JournalAckMode, WorldCore, WorldHandle, WorldLimits,
    WorldProgram, WorldScopes,
};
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

const CHILD_JOURNAL: &str = "ID_WORLD_SHUTDOWN_TEST_JOURNAL";
const RESUME_WORLD: &str = "shutdown-process-probe";
const READBACK: &str = "WORLD_SHUTDOWN_CHILD_READBACK=";

#[tokio::test]
async fn shutdown_allows_immediate_process_reopen() -> Result<()> {
    let limits = WorldLimits {
        retained_events: 8,
        checkpoint_every: 0,
        ..WorldLimits::default()
    };
    if let Some(path) = std::env::var_os(CHILD_JOURNAL) {
        let mut fixture_token = String::new();
        std::io::stdin().read_to_string(&mut fixture_token)?;
        let (_locked, entries) = FileJournal::open_with_ack_mode(
            std::path::Path::new(&path),
            RESUME_WORLD,
            JournalAckMode::Sync,
        )?;
        let world = WorldHandle::spawn(WorldCore::restore(RESUME_WORLD, limits, entries)?.core);
        let recovered = world
            .snapshot(JoinCapability::from_wire(fixture_token))
            .await?;
        world.shutdown().await?;
        println!("{READBACK}{}", serde_json::to_string(&recovered)?);
        return Ok(());
    }

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("world.jsonl");
    let (journal, _) = FileJournal::open_with_ack_mode(&path, RESUME_WORLD, JournalAckMode::Sync)?;
    let world = WorldHandle::spawn_durable(
        WorldCore::new(RESUME_WORLD, limits)?,
        Box::<EmptyWorldProgram>::default(),
        Some(Box::new(journal)),
    );
    let (_, token) = world
        .issue("fixture", WorldScopes::JOIN.union(WorldScopes::CHAT))
        .await?;
    for index in 1..=12 {
        let event = world
            .chat(token.clone(), format!("committed-{index}"))
            .await?;
        ensure!(event.sequence == index);
    }
    let before = world.snapshot(token.clone()).await?;
    ensure!(before.current_sequence == 12);
    ensure!(before.oldest_retained_sequence == 5 && before.events.len() == 8);
    world.shutdown().await?;

    // The caller's original handle stays in scope. Start the child without
    // retries; its nonblocking journal acquisition provides the check.
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "shutdown_allows_immediate_process_reopen",
            "--nocapture",
        ])
        .env(CHILD_JOURNAL, &path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .context("missing child stdin")?
        .write_all(token.expose().as_bytes())?;
    let outcome = child.wait_with_output()?;
    ensure!(outcome.status.success(), "reopen failed: {outcome:?}");
    let output = String::from_utf8(outcome.stdout)?;
    let saved = output
        .split_once(READBACK)
        .and_then(|(_, snapshot)| snapshot.lines().next())
        .context("child did not report a snapshot")?;
    let recovered: serde_json::Value = serde_json::from_str(saved)?;
    let before = serde_json::to_value(before)?;
    for field in [
        "world_id",
        "current_sequence",
        "oldest_retained_sequence",
        "events",
    ] {
        ensure!(recovered[field] == before[field], "changed {field}");
    }
    drop(world);
    Ok(())
}
