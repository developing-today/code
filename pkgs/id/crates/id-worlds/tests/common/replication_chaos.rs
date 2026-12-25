//! Deterministic file-backed source/replica model for multi-node journal tests.
//!
//! The source is a real `open_world` using its default `JournalAckMode::Sync`.
//! Replication links are driven directly by signed frames: no sockets, wall
//! clock sleeps, or server-class host are involved.

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::SigningKey;
use id_worlds::directory::Directory;
use id_worlds::world::{
    DurableReceiver, JournalSnapshot, ReplicationCursor, ReplicationEnvelope, ReplicationKind,
    ReplicationUpdate, SESSION_NONCE_BYTES, SignedReplicationEnvelope, WorldLimits, WorldScopes,
    chain_base_cursor, chain_payload, frame_digest,
};
use id_worlds::world_limits::RuntimeLimits;
use id_worlds::world_session::WorldService;
use id_worlds::world_store::{open_replica, open_world};
use std::collections::{BTreeSet, VecDeque};
use tempfile::TempDir;

const MAX_LINK_FRAMES: usize = 16;
const LAG_FIXTURE_PARTICIPANTS: usize = 8;

/// A stateless checkpoint-capable native fixture, not a Wasm replay fixture.
struct CheckpointProgram;

impl id_worlds::world::WorldProgram for CheckpointProgram {
    fn snapshot(&mut self) -> Result<Option<String>> {
        Ok(Some("{}".to_owned()))
    }
}

#[derive(Clone, Debug)]
pub struct ReplicaObservation {
    pub session_nonce: [u8; SESSION_NONCE_BYTES],
    pub committed_cursor: Option<ReplicationCursor>,
    pub committed_journal: Vec<u8>,
    pub session_active: bool,
    pub staged_frames: usize,
    pub staged_bytes: usize,
    pub queued_frames: usize,
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub action: &'static str,
    pub source_ack_sequence: u64,
    pub source_cursor: ReplicationCursor,
    pub source_journal: Vec<u8>,
    pub replicas: [ReplicaObservation; 2],
}

struct ReplicaLink {
    _dir: TempDir,
    receiver: DurableReceiver,
    nonce: [u8; SESSION_NONCE_BYTES],
    generation: u8,
    feed_cursor: ReplicationCursor,
    previous_frame: [u8; 32],
    paused: bool,
    partitioned: bool,
    drop_next: bool,
    cut_after: Option<usize>,
    withhold_terminal: bool,
    staged_frames: usize,
    staged_bytes: usize,
    queued: VecDeque<Vec<u8>>,
}

impl ReplicaLink {
    fn open(
        dir: TempDir,
        world_id: &str,
        source: [u8; 32],
        header_version: u32,
        index: u8,
    ) -> Result<Self> {
        let receiver = DurableReceiver::open(dir.path(), world_id, source)?;
        let mut link = Self {
            _dir: dir,
            receiver,
            nonce: [index + 1; SESSION_NONCE_BYTES],
            generation: 0,
            feed_cursor: chain_base_cursor(world_id, &source, header_version),
            previous_frame: [0; 32],
            paused: false,
            partitioned: false,
            drop_next: false,
            cut_after: None,
            withhold_terminal: false,
            staged_frames: 0,
            staged_bytes: 0,
            queued: VecDeque::new(),
        };
        link.receiver.begin_session(link.nonce);
        Ok(link)
    }

    fn begin_session(&mut self, world_id: &str, source: [u8; 32], header_version: u32) {
        self.generation = self.generation.wrapping_add(1);
        self.nonce = [self.generation.wrapping_add(16); SESSION_NONCE_BYTES];
        self.feed_cursor = chain_base_cursor(world_id, &source, header_version);
        self.previous_frame = [0; 32];
        self.staged_frames = 0;
        self.staged_bytes = 0;
        self.queued.clear();
        self.receiver.begin_session(self.nonce);
    }

    fn observe(&self) -> Result<ReplicaObservation> {
        Ok(ReplicaObservation {
            session_nonce: self.nonce,
            committed_cursor: self.receiver.committed_cursor(),
            committed_journal: self.receiver.read_journal()?,
            session_active: self.receiver.session_active(),
            staged_frames: self.staged_frames,
            staged_bytes: self.staged_bytes,
            queued_frames: self.queued.len(),
        })
    }
}

/// A source plus two independently controlled, durable replication links.
pub struct ChaosHarness {
    world_id: String,
    writer_dir: TempDir,
    writer: WorldService,
    tokens: Vec<id_worlds::world::JoinCapability>,
    updates: tokio::sync::broadcast::Receiver<ReplicationUpdate>,
    source_key: SigningKey,
    source: [u8; 32],
    header_version: u32,
    source_cursor: ReplicationCursor,
    source_ack_sequence: u64,
    replicas: [ReplicaLink; 2],
    observations: Vec<Observation>,
}

impl ChaosHarness {
    /// Build a deterministic writer with bounded fixture participants and one
    /// committed chat event, then install its byte-exact snapshot on two replicas.
    pub async fn new(world_id: &str) -> Result<Self> {
        Self::with_checkpoint_every(world_id, 0).await
    }

    /// Enable real actor-driven compaction using a stateless native program.
    /// Its module is intentionally unavailable to the Wasm replay loader.
    pub async fn with_checkpoint_every(world_id: &str, checkpoint_every: u64) -> Result<Self> {
        let writer_dir = TempDir::new()?;
        let limits = WorldLimits {
            checkpoint_every,
            ..WorldLimits::default()
        };
        let (writer, _) = open_world(
            writer_dir.path(),
            world_id,
            limits,
            RuntimeLimits::default(),
            |handle| WorldService::new(handle, Some("chaos-admin".to_owned())),
        )
        .await?;
        if checkpoint_every > 0 {
            writer
                .world()
                .install_program(
                    "chaos-native-checkpoint".to_owned(),
                    0,
                    Box::new(CheckpointProgram),
                )
                .await?;
            // Retain a header requirement through compaction: append stamps are
            // dropped there, which can otherwise lower the writer's header and
            // trigger the receiver's independent downgrade rejection. An empty
            // declaration performs no fetching and survives checkpoint replay.
            writer
                .world()
                .set_http_fetch_sources(Some(Vec::new()))
                .await?;
        }
        let (participant, token) = writer
            .world()
            .issue("chaos participant", WorldScopes::GUEST)
            .await?;
        let first_event = writer.world().chat(token.clone(), "baseline").await?;
        let tokens = vec![token];
        let (feed_world_id, snapshot_source, updates) = writer.world().replication_feed().await?;
        ensure!(
            feed_world_id == world_id,
            "source feed must name its writer world"
        );
        let snapshot = snapshot_source.read()?;
        let source_key = SigningKey::from_bytes(&[71; 32]);
        let source = *source_key.verifying_key().as_bytes();
        let replicas = [
            ReplicaLink::open(
                TempDir::new()?,
                world_id,
                source,
                snapshot.header_version,
                0,
            )?,
            ReplicaLink::open(
                TempDir::new()?,
                world_id,
                source,
                snapshot.header_version,
                1,
            )?,
        ];
        let cursor = chain_base_cursor(world_id, &source, snapshot.header_version);
        let mut harness = Self {
            world_id: world_id.to_owned(),
            writer_dir,
            writer,
            tokens,
            updates,
            source_key,
            source,
            header_version: snapshot.header_version,
            source_cursor: cursor,
            source_ack_sequence: first_event.sequence,
            replicas,
            observations: Vec::new(),
        };
        harness.source_cursor = chain_payload(cursor, &snapshot.bytes)?;
        for index in 0..2 {
            harness.install_initial_snapshot(index, snapshot.clone())?;
            harness.record("initial-snapshot-committed")?;
        }
        ensure!(
            participant.id > 0,
            "the fixture participant must be assigned"
        );
        Ok(harness)
    }

    /// Add distinct chat senders for the bounded-lag scenario so its 300
    /// updates stay below the per-participant abuse burst limit.
    pub async fn add_lag_fixture_participants(&mut self) -> Result<()> {
        for index in self.tokens.len()..LAG_FIXTURE_PARTICIPANTS {
            let (_, token) = self
                .writer
                .world()
                .issue(format!("chaos participant {index}"), WorldScopes::GUEST)
                .await?;
            self.tokens.push(token);
        }
        Ok(())
    }

    pub fn observations(&self) -> &[Observation] {
        &self.observations
    }

    pub fn source_ack_sequence(&self) -> u64 {
        self.source_ack_sequence
    }

    pub fn pause(&mut self, index: usize) -> Result<()> {
        self.link_mut(index)?.paused = true;
        self.record("pause")
    }

    pub fn partition(&mut self, index: usize) -> Result<()> {
        self.link_mut(index)?.partitioned = true;
        self.record("partition")
    }

    pub fn unpartition(&mut self, index: usize) -> Result<()> {
        self.link_mut(index)?.partitioned = false;
        self.record("unpartition")
    }

    pub fn drop_next_frame(&mut self, index: usize) -> Result<()> {
        self.link_mut(index)?.drop_next = true;
        self.record("drop-next-frame")
    }

    /// Disconnect after exactly `frames` accepted frames (zero cuts before send).
    /// The remainder is lost, including future batches until unpartitioned.
    pub fn cut_after_frames(&mut self, index: usize, frames: usize) -> Result<()> {
        self.link_mut(index)?.cut_after = Some(frames);
        self.record("arm-frame-cut")
    }

    pub fn withhold_terminal(&mut self, index: usize, withhold: bool) -> Result<()> {
        self.link_mut(index)?.withhold_terminal = withhold;
        self.record("withhold-terminal")
    }

    pub fn resume(&mut self, index: usize) -> Result<()> {
        let link = self.link_mut(index)?;
        link.paused = false;
        if !link.partitioned {
            while let Some(frame) = link.queued.pop_front() {
                Self::accept(link, &frame)?;
            }
        }
        self.record("resume")
    }

    pub fn restart_receiver(&mut self, index: usize) -> Result<()> {
        let world_id = self.world_id.clone();
        let source = self.source;
        let link = self.link_mut(index)?;
        link.receiver = DurableReceiver::open(link._dir.path(), &world_id, source)?;
        link.staged_frames = 0;
        link.staged_bytes = 0;
        link.queued.clear();
        self.record("restart-receiver")
    }

    /// Commit one writer-side chat; its return is the Sync-mode local ack.
    /// The resulting signed tail is sent through each link's current cut.
    pub async fn append_chat(&mut self, text: &str) -> Result<u64> {
        self.append_chat_as(0, text).await
    }

    async fn append_chat_as(&mut self, participant: usize, text: &str) -> Result<u64> {
        let token = self
            .tokens
            .get(participant)
            .context("participant index is out of range")?
            .clone();
        let event = self.writer.world().chat(token, text).await?;
        self.source_ack_sequence = event.sequence;
        let mut entry = Vec::new();
        // Actor barrier: compaction runs after the command reply. Capturing a
        // feed serializes behind it without replacing our existing subscriber.
        let _ = self.writer.world().replication_feed().await?;
        let first = self
            .updates
            .recv()
            .await
            .context("replication update channel closed")?;
        let mut pending = vec![first];
        loop {
            match self.updates.try_recv() {
                Ok(update) => pending.push(update),
                Err(tokio::sync::broadcast::error::TryRecvError::Empty) => break,
                Err(tokio::sync::broadcast::error::TryRecvError::Lagged(skipped)) => {
                    bail!("replication feed lagged by {skipped} updates; snapshot reset required")
                }
                Err(tokio::sync::broadcast::error::TryRecvError::Closed) => {
                    bail!("replication update channel closed")
                }
            }
        }
        for update in pending {
            match update {
                ReplicationUpdate::Append { .. } => {
                    Self::append_update(&mut entry, self.header_version, update)?;
                }
                ReplicationUpdate::Reset(source) => {
                    if !entry.is_empty() {
                        self.send_tail(std::mem::take(&mut entry))?;
                    }
                    self.send_reset(source.read()?)?;
                }
                ReplicationUpdate::ResetFailed => bail!("source reset capture failed"),
            }
        }
        if !entry.is_empty() {
            self.send_tail(entry)?;
        }
        self.record("writer-sync-ack-and-tail-delivery")?;
        Ok(event.sequence)
    }

    /// Give one session its own idle broadcast subscriber while the normal
    /// subscriber keeps feeding healthy peers. A skipped-update error aborts
    /// only the slow session, including any uncommitted transfer.
    pub async fn overrun_receiver(&mut self, index: usize, count: usize) -> Result<()> {
        let mut slow = self.updates.resubscribe();
        self.partition(index)?;
        for update in 0..count {
            // Exercise channel capacity without tripping the independent
            // per-participant abuse burst limit (50 chats per 10 seconds).
            let participant = update % self.tokens.len();
            self.append_chat_as(participant, &format!("unconsumed-{update}"))
                .await?;
        }
        match slow.recv().await {
            Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                let link = self.link_mut(index)?;
                link.receiver.abort_session();
                link.staged_frames = 0;
                link.staged_bytes = 0;
                link.queued.clear();
                self.record("lagged-session-aborted")?;
                bail!(
                    "replication subscriber fell behind by {skipped} durable updates; reconnect for a fresh snapshot"
                )
            }
            result => bail!("expected bounded feed lag, received {result:?}"),
        }
    }

    fn send_tail(&mut self, entry: Vec<u8>) -> Result<()> {
        let header_version = self.header_version;
        let next_cursor = chain_payload(self.source_cursor, &entry)?;
        self.source_cursor = next_cursor;
        for link in &mut self.replicas {
            if link.partitioned {
                continue;
            }
            let tail = ReplicationEnvelope::tail(
                &self.world_id,
                self.source,
                header_version,
                link.nonce,
                link.feed_cursor,
                link.previous_frame,
                entry.clone(),
            )?;
            let tail_frame = Self::sign(&self.source_key, tail)?;
            let tail_digest = frame_digest(&tail_frame);
            let terminal = ReplicationEnvelope::terminal(
                &self.world_id,
                self.source,
                header_version,
                link.nonce,
                next_cursor,
                tail_digest,
            );
            let terminal_frame = Self::sign(&self.source_key, terminal)?;
            link.feed_cursor = next_cursor;
            let batch = if link.withhold_terminal {
                link.previous_frame = tail_digest;
                vec![tail_frame]
            } else {
                link.previous_frame = frame_digest(&terminal_frame);
                vec![tail_frame, terminal_frame]
            };
            Self::deliver(link, batch)?;
        }
        Ok(())
    }

    fn send_reset(&mut self, snapshot: JournalSnapshot) -> Result<()> {
        self.header_version = snapshot.header_version;
        self.source_cursor = chain_payload(
            chain_base_cursor(&self.world_id, &self.source, snapshot.header_version),
            &snapshot.bytes,
        )?;
        for link in &mut self.replicas {
            if !link.partitioned {
                Self::snapshot_frames(
                    &self.source_key,
                    &self.world_id,
                    self.source,
                    link,
                    snapshot.clone(),
                    false,
                )?;
            }
        }
        self.record("same-session-reset")
    }

    /// Start a new session from the writer's current durable image. Reconnect
    /// always begins with a snapshot, then a terminal commit.
    pub async fn resync_snapshot(&mut self, index: usize) -> Result<()> {
        self.resync(index, false).await
    }

    /// Stream the snapshot one complete journal line per frame: Snapshot for
    /// the header, Tail for continuation chunks, then exactly one Terminal.
    pub async fn resync_snapshot_chunked(&mut self, index: usize) -> Result<()> {
        self.resync(index, true).await
    }

    async fn resync(&mut self, index: usize, chunked: bool) -> Result<()> {
        let (_, source, updates) = self.writer.world().replication_feed().await?;
        let snapshot = source.read()?;
        self.header_version = snapshot.header_version;
        self.source_cursor = chain_payload(
            chain_base_cursor(&self.world_id, &self.source, snapshot.header_version),
            &snapshot.bytes,
        )?;
        self.updates = updates;
        let link = self
            .replicas
            .get_mut(index)
            .context("replica index is out of range")?;
        link.begin_session(&self.world_id, self.source, snapshot.header_version);
        Self::snapshot_frames(
            &self.source_key,
            &self.world_id,
            self.source,
            link,
            snapshot,
            chunked,
        )?;
        self.record("reconnect-snapshot")
    }

    pub async fn restored_state_hash(&self, index: usize) -> Result<[u8; 32]> {
        let link = self
            .replicas
            .get(index)
            .context("replica index is out of range")?;
        self.hash_receiver(&link.receiver, link._dir.path(), false)
            .await
    }

    /// Stable hash of the durable replica image and its deterministic restore
    /// summary. This excludes runtime read views that vary by session context.
    pub fn durable_state_hash(&self, index: usize) -> Result<[u8; 32]> {
        let link = self
            .replicas
            .get(index)
            .context("replica index is out of range")?;
        let bytes = link.receiver.read_journal()?;
        self.hash_durable_state(&bytes, link.receiver.committed_cursor())
    }

    fn hash_durable_state(
        &self,
        bytes: &[u8],
        cursor: Option<ReplicationCursor>,
    ) -> Result<[u8; 32]> {
        let restored = id_worlds::world::restore_replica_journal(
            &self.world_id,
            WorldLimits::default(),
            bytes,
            &Directory::default(),
            &BTreeSet::new(),
        )?;
        let oracle = serde_json::json!({
            "journal_bytes": bytes,
            "cursor": cursor,
            "replica_cursor": {
                "entries": restored.cursor.entries,
                "sequence": restored.cursor.sequence,
                "header_version": restored.cursor.header_version,
            },
            "presence": restored.presence,
            "replayed_inputs": restored.replay.len(),
        });
        Ok(*blake3::hash(&serde_json::to_vec(&oracle)?).as_bytes())
    }

    /// Canonical oracle from the source's exact durable image, independently
    /// restored through the identical replica loader (not replica agreement).
    pub async fn source_restored_state_hash(&self) -> Result<[u8; 32]> {
        let dir = TempDir::new()?;
        let receiver = DurableReceiver::open(dir.path(), &self.world_id, self.source)?;
        let bytes = std::fs::read(self.writer_dir.path().join("journal.jsonl"))?;
        std::fs::write(receiver.journal_path(), bytes)?;
        let receiver = DurableReceiver::open(dir.path(), &self.world_id, self.source)?;
        self.hash_receiver(&receiver, dir.path(), true).await
    }

    async fn hash_receiver(
        &self,
        receiver: &DurableReceiver,
        dir: &std::path::Path,
        compare_live_source: bool,
    ) -> Result<[u8; 32]> {
        let bytes = receiver.read_journal()?;
        let token = self
            .tokens
            .first()
            .context("lag fixture has no participants")?
            .clone();
        let (service, report, cursor) = open_replica(
            dir,
            &self.world_id,
            self.source,
            WorldLimits::default(),
            RuntimeLimits::default(),
            |handle| WorldService::new(handle, None),
        )
        .await?;
        let snapshot = service.world().snapshot(token.clone()).await?;
        let (sequence, records) = service.world().records();
        if report.module_hash.as_deref() == Some("chaos-native-checkpoint") {
            ensure!(
                report.program_error.as_deref() == Some("invalid module hash"),
                "native fixture must fail only at its explicitly unsupported loader boundary"
            );
        } else {
            ensure!(
                report.program_error.is_none(),
                "chat-only fixture must restore without program errors"
            );
        }
        if compare_live_source {
            let live = self.writer.world().snapshot(token).await?;
            let (_, live_records) = self.writer.world().records();
            ensure!(
                report.sequence == self.source_ack_sequence,
                "restored source sequence differs from the Sync acknowledgement"
            );
            ensure!(
                snapshot.current_sequence == live.current_sequence,
                "restored source sequence differs from live writer"
            );
            ensure!(
                records.as_ref() == live_records.as_ref(),
                "restored records differ from live writer"
            );
            ensure!(
                serde_json::to_value(&snapshot.participants)?
                    == serde_json::to_value(&live.participants)?,
                "restored participants differ from live writer"
            );
        }
        let restored = id_worlds::world::restore_replica_journal(
            &self.world_id,
            WorldLimits::default(),
            &bytes,
            &Directory::default(),
            &BTreeSet::new(),
        )?;
        let oracle = serde_json::json!({
            "journal_bytes": bytes,
            "cursor": receiver.committed_cursor(),
            "replica_cursor": {
                "entries": cursor.entries,
                "sequence": cursor.sequence,
                "header_version": cursor.header_version,
            },
            "sequence": report.sequence,
            "records_sequence": sequence,
            "records": records.as_ref(),
            "participants": snapshot.participants,
            "presence": restored.presence,
            "program_replay": {
                "module_hash": report.module_hash,
                "replayed_inputs": report.replayed_inputs,
                "error": report.program_error,
            },
        });
        service.world().shutdown().await?;
        Ok(*blake3::hash(&serde_json::to_vec(&oracle)?).as_bytes())
    }

    fn snapshot_frames(
        key: &SigningKey,
        world_id: &str,
        source: [u8; 32],
        link: &mut ReplicaLink,
        snapshot: JournalSnapshot,
        chunked: bool,
    ) -> Result<()> {
        let chunks = if chunked {
            snapshot
                .bytes
                .split_inclusive(|byte| *byte == b'\n')
                .map(<[u8]>::to_vec)
                .collect::<Vec<_>>()
        } else {
            vec![snapshot.bytes]
        };
        let mut frames = Vec::new();
        for (index, bytes) in chunks.into_iter().enumerate() {
            let envelope = if index == 0 {
                ReplicationEnvelope::snapshot(
                    world_id,
                    source,
                    snapshot.header_version,
                    link.nonce,
                    link.previous_frame,
                    bytes,
                )?
            } else {
                ReplicationEnvelope::tail(
                    world_id,
                    source,
                    snapshot.header_version,
                    link.nonce,
                    link.feed_cursor,
                    link.previous_frame,
                    bytes,
                )?
            };
            link.feed_cursor = envelope.cursor_after;
            let frame = Self::sign(key, envelope)?;
            link.previous_frame = frame_digest(&frame);
            frames.push(frame);
        }
        let terminal = Self::sign(
            key,
            ReplicationEnvelope::terminal(
                world_id,
                source,
                snapshot.header_version,
                link.nonce,
                link.feed_cursor,
                link.previous_frame,
            ),
        )?;
        link.previous_frame = frame_digest(&terminal);
        frames.push(terminal);
        Self::deliver(link, frames)
    }

    fn install_initial_snapshot(&mut self, index: usize, snapshot: JournalSnapshot) -> Result<()> {
        let link = &mut self.replicas[index];
        let envelope = ReplicationEnvelope::snapshot(
            &self.world_id,
            self.source,
            snapshot.header_version,
            link.nonce,
            [0; 32],
            snapshot.bytes,
        )?;
        let cursor = envelope.cursor_after;
        let frame = Self::sign(&self.source_key, envelope)?;
        let terminal = ReplicationEnvelope::terminal(
            &self.world_id,
            self.source,
            snapshot.header_version,
            link.nonce,
            cursor,
            frame_digest(&frame),
        );
        let terminal_frame = Self::sign(&self.source_key, terminal)?;
        link.feed_cursor = cursor;
        link.previous_frame = frame_digest(&terminal_frame);
        Self::deliver(link, vec![frame, terminal_frame])?;
        Ok(())
    }

    fn append_update(
        entry: &mut Vec<u8>,
        header_version: u32,
        update: ReplicationUpdate,
    ) -> Result<()> {
        match update {
            ReplicationUpdate::Append {
                header_version: update_version,
                entry: update_entry,
            } => {
                ensure!(
                    update_version == header_version,
                    "source header changed; snapshot reset required"
                );
                entry.extend(update_entry);
                Ok(())
            }
            other => bail!("expected a stable-header append after writer ack, got {other:?}"),
        }
    }

    fn sign(source_key: &SigningKey, envelope: ReplicationEnvelope) -> Result<Vec<u8>> {
        Ok(SignedReplicationEnvelope::sign(envelope, source_key)
            .context("sign replication envelope")?
            .encode_frame()?)
    }

    fn deliver(link: &mut ReplicaLink, frames: Vec<Vec<u8>>) -> Result<()> {
        if link.partitioned {
            return Ok(());
        }
        if link.paused {
            ensure!(
                link.queued.len() + frames.len() <= MAX_LINK_FRAMES,
                "replication link queue is full"
            );
            link.queued.extend(frames);
            return Ok(());
        }
        let terminal_withheld = link.withhold_terminal;
        for frame in frames {
            if link.cut_after == Some(0) {
                link.cut_after = None;
                link.partitioned = true;
                break;
            }
            if link.drop_next {
                link.drop_next = false;
                continue;
            }
            let signed = SignedReplicationEnvelope::decode_frame(&frame)
                .context("encoded harness frame must decode")?;
            if terminal_withheld && signed.envelope.kind == ReplicationKind::Terminal {
                continue;
            }
            Self::accept(link, &frame)?;
            if let Some(remaining) = &mut link.cut_after {
                *remaining -= 1;
                if *remaining == 0 {
                    link.cut_after = None;
                    link.partitioned = true;
                    break;
                }
            }
        }
        Ok(())
    }

    fn accept(link: &mut ReplicaLink, frame: &[u8]) -> Result<()> {
        let signed = SignedReplicationEnvelope::decode_frame(frame)
            .context("encoded harness frame must decode")?;
        match link.receiver.accept_frame(frame)? {
            id_worlds::world::ReceiverProgress::Staged { .. } => {
                link.staged_frames += 1;
                link.staged_bytes += signed.envelope.payload.len();
            }
            id_worlds::world::ReceiverProgress::Committed { cursor } => {
                link.feed_cursor = cursor;
                link.previous_frame = frame_digest(frame);
                link.staged_frames = 0;
                link.staged_bytes = 0;
            }
        }
        Ok(())
    }

    fn record(&mut self, action: &'static str) -> Result<()> {
        let source_journal = std::fs::read(self.writer_dir.path().join("journal.jsonl"))?;
        let replicas = [self.replicas[0].observe()?, self.replicas[1].observe()?];
        self.observations.push(Observation {
            action,
            source_ack_sequence: self.source_ack_sequence,
            source_cursor: self.source_cursor,
            source_journal,
            replicas,
        });
        Ok(())
    }

    fn link_mut(&mut self, index: usize) -> Result<&mut ReplicaLink> {
        self.replicas
            .get_mut(index)
            .context("replica index is out of range")
    }
}
