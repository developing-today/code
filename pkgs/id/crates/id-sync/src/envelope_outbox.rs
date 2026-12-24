//! A durable queue of what this server sends to other servers: friend envelopes
//! and signed artifacts, each to a target endpoint.
//!
//! Each change is one JSON line, synced before it counts. The file is replayed
//! on open, so an entry that was not finished survives a restart. A line cut
//! short by a crash was never acknowledged, so it is dropped on open.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
#[cfg(unix)]
use std::fs::File;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use iroh::{Endpoint, EndpointAddr, EndpointId};
use iroh_tickets::endpoint::EndpointTicket;

use crate::artifact::{self, SignedArtifact};
use crate::envelope::Envelope;
use crate::envelope_net::{EnvelopeBoundaryGate, deliver};

/// Deliveries attempted before an envelope is given up.
pub const MAX_ATTEMPTS: u32 = 12;
/// The maximum number of newest finished entries retained by the outbox.
pub const MAX_FINISHED_ENTRIES: usize = 100;
const BASE_DELAY_MS: u64 = 60_000;
const MAX_DELAY_MS: u64 = 6 * 60 * 60 * 1000;

/// How a queued envelope ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Finish {
    /// The recipient's server accepted it.
    Delivered,
    /// The recipient's server refused it, so it is not retried.
    Refused,
    /// Every attempt failed.
    GaveUp,
}

/// The result of one delivery attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The envelope was delivered or was already applied there.
    Delivered,
    /// The envelope will not be accepted, and retrying cannot change that.
    Refused(String),
    /// The attempt failed in a way a later attempt may fix.
    Retry(String),
}

/// What the outbox carries to another server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    /// A friend envelope, for the recipient's server.
    Envelope(Envelope),
    /// A signed artifact, for a home server that holds the account's chain.
    Artifact(SignedArtifact),
}

impl Payload {
    /// The key the queue files this payload under, so one payload is queued once.
    #[must_use]
    pub fn key(&self, target: &str) -> String {
        match self {
            Self::Envelope(envelope) => envelope.id.clone(),
            Self::Artifact(artifact) => format!("artifact {target} {}", artifact.hash),
        }
    }
}

/// One queued payload and what has happened to it so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The recipient: an endpoint ticket or a bare node ID.
    pub target: String,
    /// What to deliver.
    pub payload: Payload,
    /// Attempts made so far.
    pub attempts: u32,
    /// The earliest time the next attempt may run, in Unix milliseconds.
    pub next_at: u64,
    /// The reason for the last failed attempt or the final outcome.
    pub last_error: Option<String>,
    /// Set once the payload is no longer queued.
    pub finish: Option<Finish>,
}

impl Entry {
    /// Whether delivery of this entry has reached a terminal outcome.
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        self.finish.is_some()
    }

    /// Whether this entry is still pending and eligible for a delivery attempt
    /// at `now`.
    #[must_use]
    pub const fn is_due(&self, now: u64) -> bool {
        self.finish.is_none() && self.next_at <= now
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Record {
    Queued {
        target: String,
        envelope: Envelope,
    },
    QueuedArtifact {
        target: String,
        artifact: SignedArtifact,
    },
    Attempted {
        id: String,
        attempts: u32,
        next_at: u64,
        error: String,
    },
    Finished {
        id: String,
        attempts: u32,
        outcome: Finish,
        detail: Option<String>,
    },
    Withdrawn {
        id: String,
    },
}

/// The queue, keyed by envelope ID.
///
/// It retains the newest [`MAX_FINISHED_ENTRIES`] finished entries by finish
/// order, along with every unfinished entry. When replay drops older finished
/// entries, the journal is compacted on open.
#[derive(Debug)]
pub struct Outbox {
    path: PathBuf,
    entries: BTreeMap<String, Entry>,
    finished_order: VecDeque<String>,
    boundary_gate: Option<Arc<dyn EnvelopeBoundaryGate>>,
}

impl Outbox {
    /// Opens the queue at `path`, replaying every record already in it.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read, a complete line is corrupt, or a
    /// journal record violates the outbox state machine.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let mut outbox = Self {
            path: path.into(),
            entries: BTreeMap::new(),
            finished_order: VecDeque::new(),
            boundary_gate: None,
        };
        recover_compaction(&outbox.path)
            .context("recovering an interrupted envelope outbox compaction")?;
        let bytes = match fs::read(&outbox.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(outbox),
            Err(error) => return Err(error).context("reading the envelope outbox"),
        };
        let mut kept = 0;
        let mut dropped_finished = false;
        for (number, line) in bytes.split_inclusive(|byte| *byte == b'\n').enumerate() {
            if !line.ends_with(b"\n") {
                // The final line has no newline: a crash cut the append
                // short. Parseable or not, it was never completely
                // written, so it is torn and dropped — the same rule
                // ArtifactLog::open and Directory::replay apply. Keeping
                // a parseable torn line would let the next append merge
                // two records onto one line and brick the queue (#1620).
                // `kept` stays at the last complete line, so the file is
                // truncated to it below.
                break;
            }
            let text = std::str::from_utf8(line)
                .with_context(|| format!("envelope outbox line {} is corrupt", number + 1))?;
            if text.trim().is_empty() {
                // Blank lines carry no records, but they are complete bytes in
                // the journal and must remain before any later torn tail.
                kept = kept.saturating_add(line.len());
                continue;
            }
            match serde_json::from_str::<Record>(text.trim_end()) {
                Ok(record) => {
                    dropped_finished |= outbox.apply(record).with_context(|| {
                        format!("envelope outbox line {} is refused", number + 1)
                    })?;
                    kept = kept.saturating_add(line.len());
                }
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("envelope outbox line {} is corrupt", number + 1)
                    });
                }
            }
        }
        if kept < bytes.len() {
            OpenOptions::new()
                .write(true)
                .open(&outbox.path)?
                .set_len(kept as u64)?;
        }
        if dropped_finished {
            outbox.compact_journal()?;
        }
        Ok(outbox)
    }

    /// Queues `envelope` for delivery to the node `target`, due immediately.
    ///
    /// # Errors
    ///
    /// Fails if the node ID is malformed, the envelope is already queued, or the
    /// record cannot be written.
    pub fn enqueue(&mut self, target: &str, envelope: Envelope) -> Result<()> {
        check_target(target)?;
        self.enqueue_payload(&Payload::Envelope(envelope), target)
    }

    /// Queues `artifact` for a home server at `target`, due immediately.
    ///
    /// # Errors
    ///
    /// Fails if the target is malformed, the artifact is already queued for it,
    /// or the record cannot be written.
    pub fn enqueue_artifact(&mut self, target: &str, artifact: SignedArtifact) -> Result<()> {
        check_target(target)?;
        self.enqueue_payload(&Payload::Artifact(artifact), target)
    }

    /// Install the live server boundary policy for new entries and retries.
    /// This is runtime wiring; it is deliberately not written to the journal.
    pub fn set_boundary_gate(&mut self, gate: Arc<dyn EnvelopeBoundaryGate>) {
        self.boundary_gate = Some(gate);
    }

    /// Queue a batch after checking every target and current boundary outcome.
    /// Boundary denials are found before the first journal write, and all
    /// validated records are persisted in a single journal write and sync.
    pub fn enqueue_many(&mut self, payloads: Vec<(String, Payload)>) -> Result<Vec<String>> {
        if payloads.is_empty() {
            return Ok(Vec::new());
        }
        let mut keys = Vec::with_capacity(payloads.len());
        let mut unique = BTreeSet::new();
        for (target, payload) in &payloads {
            check_target(target)?;
            self.ensure_boundary_allows(payload)?;
            let key = payload.key(target);
            ensure!(!self.entries.contains_key(&key), "{key} is already queued");
            ensure!(
                unique.insert(key.clone()),
                "{key} is duplicated in the enqueue batch"
            );
            keys.push(key);
        }

        let mut records = Vec::with_capacity(payloads.len());
        for (target, payload) in payloads {
            records.push(match payload {
                Payload::Envelope(envelope) => Record::Queued { target, envelope },
                Payload::Artifact(artifact) => Record::QueuedArtifact { target, artifact },
            });
        }
        self.commit_many(records)?;
        Ok(keys)
    }

    fn enqueue_payload(&mut self, payload: &Payload, target: &str) -> Result<()> {
        self.ensure_boundary_allows(payload)?;
        let key = payload.key(target);
        ensure!(!self.entries.contains_key(&key), "{key} is already queued");
        let record = match payload {
            Payload::Envelope(envelope) => Record::Queued {
                target: target.to_owned(),
                envelope: envelope.clone(),
            },
            Payload::Artifact(artifact) => Record::QueuedArtifact {
                target: target.to_owned(),
                artifact: artifact.clone(),
            },
        };
        self.commit(record)
    }

    fn ensure_boundary_allows(&self, payload: &Payload) -> Result<()> {
        if let Some(outcome) = self.boundary_outcome(payload) {
            ensure!(
                outcome.is_allow(),
                "outbox payload refused by boundary ({})",
                outcome.name()
            );
        }
        Ok(())
    }

    fn boundary_outcome(
        &self,
        payload: &Payload,
    ) -> Option<id_core::boundary_surfaces::FrameworkOutcome> {
        self.boundary_gate.as_ref().map(|gate| match payload {
            Payload::Envelope(envelope) => {
                gate.check_envelope(&envelope.from, Some(&envelope.audience))
            }
            Payload::Artifact(artifact) => gate.check_envelope(&artifact.author, None),
        })
    }

    /// The IDs of envelopes that are queued and due at `now`.
    #[must_use]
    pub fn due(&self, now: u64) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(_, entry)| entry.finish.is_none() && entry.next_at <= now)
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// The due entries at `now`, partitioned by a policy re-check
    /// (#5529 step 3): `(admitted, denied)`. The check runs at call
    /// time, so enqueue and every retry re-evaluate it — an entry
    /// queued while its residency evidence was current is denied at
    /// retry once the evidence has expired, instead of riding the
    /// enqueue-time decision. Denied entries stay queued (they are
    /// not finished); a later call may admit them if the check
    /// passes again.
    #[must_use]
    pub fn due_checked(
        &self,
        now: u64,
        check: impl Fn(&Entry) -> bool,
    ) -> (Vec<String>, Vec<String>) {
        let mut admitted = Vec::new();
        let mut denied = Vec::new();
        for (id, entry) in &self.entries {
            if entry.finish.is_some() || entry.next_at > now {
                continue;
            }
            let boundary_allows = self
                .boundary_outcome(&entry.payload)
                .is_none_or(|outcome| outcome.is_allow());
            if check(entry) && boundary_allows {
                admitted.push(id.clone());
            } else {
                denied.push(id.clone());
            }
        }
        (admitted, denied)
    }

    /// The queued envelope with `id`, finished or not.
    #[must_use]
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.get(id)
    }

    /// Removes an envelope that was queued but never attempted, as if it had
    /// never been queued.
    ///
    /// # Errors
    ///
    /// Fails if `id` is not queued, has been attempted, or the record cannot be
    /// written.
    pub fn withdraw(&mut self, id: &str) -> Result<()> {
        let entry = self.entries.get(id).context("envelope is not queued")?;
        ensure!(
            entry.attempts == 0 && entry.finish.is_none(),
            "envelope {id} was already attempted"
        );
        self.commit(Record::Withdrawn { id: id.to_owned() })
    }

    /// Records the outcome of an attempt made at `now`.
    ///
    /// # Errors
    ///
    /// Fails if `id` is not queued, or the record cannot be written.
    pub fn record(&mut self, id: &str, now: u64, outcome: Outcome) -> Result<()> {
        let entry = self.entries.get(id).context("envelope is not queued")?;
        ensure!(entry.finish.is_none(), "envelope {id} already finished");
        let attempts = entry.attempts.saturating_add(1);
        let record = match outcome {
            Outcome::Delivered => Record::Finished {
                id: id.to_owned(),
                attempts,
                outcome: Finish::Delivered,
                detail: None,
            },
            Outcome::Refused(error) => Record::Finished {
                id: id.to_owned(),
                attempts,
                outcome: Finish::Refused,
                detail: Some(error),
            },
            Outcome::Retry(error) if attempts >= MAX_ATTEMPTS => Record::Finished {
                id: id.to_owned(),
                attempts,
                outcome: Finish::GaveUp,
                detail: Some(error),
            },
            Outcome::Retry(error) => Record::Attempted {
                id: id.to_owned(),
                attempts,
                next_at: now.saturating_add(backoff_ms(attempts)),
                error,
            },
        };
        self.commit(record)
    }

    /// Every queued envelope, finished or not, in ID order.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    /// Total entries currently retained in the outbox (pending plus finished).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the outbox currently retains no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of entries still awaiting delivery without allocating an ID list.
    #[must_use]
    pub fn pending_count(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| !entry.is_finished())
            .count()
    }

    /// Number of retained finished entries.
    #[must_use]
    pub fn finished_count(&self) -> usize {
        self.finished_order.len()
    }

    /// Number of pending entries due for delivery at `now`, without allocating.
    #[must_use]
    pub fn due_count(&self, now: u64) -> usize {
        self.entries
            .values()
            .filter(|entry| entry.is_due(now))
            .count()
    }

    fn commit(&mut self, record: Record) -> Result<()> {
        commit_with_parent_sync(&self.path, &record, sync_parent_dir)?;
        self.apply(record)?;
        Ok(())
    }

    fn commit_many(&mut self, records: Vec<Record>) -> Result<()> {
        if records.is_empty() {
            return Ok(());
        }
        commit_many_with_parent_sync(&self.path, &records, sync_parent_dir)?;
        for record in records {
            self.apply(record)?;
        }
        Ok(())
    }

    /// Applies a record and reports whether it evicted a finished entry.
    fn apply(&mut self, record: Record) -> Result<bool> {
        let mut dropped_finished = false;
        match record {
            Record::Queued { target, envelope } => {
                self.insert_queued(target, Payload::Envelope(envelope))?;
            }
            Record::QueuedArtifact { target, artifact } => {
                self.insert_queued(target, Payload::Artifact(artifact))?;
            }
            Record::Attempted {
                id,
                attempts,
                next_at,
                error,
            } => {
                let entry = self.entry_mut(&id)?;
                ensure!(entry.finish.is_none(), "envelope {id} already finished");
                let expected_attempts = entry.attempts.saturating_add(1);
                ensure!(
                    attempts == expected_attempts,
                    "outbox record for envelope {id} expected {expected_attempts} attempts, got {attempts}"
                );
                ensure!(
                    attempts < MAX_ATTEMPTS,
                    "outbox record attempts envelope {id} at the retry limit"
                );
                entry.attempts = attempts;
                entry.next_at = next_at;
                entry.last_error = Some(error);
            }
            Record::Finished {
                id,
                attempts,
                outcome,
                detail,
            } => {
                let entry = self.entry_mut(&id)?;
                ensure!(entry.finish.is_none(), "envelope {id} already finished");
                let expected_attempts = entry.attempts.saturating_add(1);
                ensure!(
                    attempts == expected_attempts,
                    "outbox record for envelope {id} expected {expected_attempts} attempts, got {attempts}"
                );
                ensure!(
                    attempts <= MAX_ATTEMPTS,
                    "outbox record exceeds the retry limit for envelope {id}"
                );
                match outcome {
                    Finish::Delivered => ensure!(
                        detail.is_none(),
                        "delivered outbox record for envelope {id} has refusal detail"
                    ),
                    Finish::Refused => ensure!(
                        detail.is_some(),
                        "refused outbox record for envelope {id} is missing detail"
                    ),
                    Finish::GaveUp => {
                        ensure!(
                            attempts == MAX_ATTEMPTS,
                            "gave-up outbox record for envelope {id} is not at the retry limit"
                        );
                        ensure!(
                            detail.is_some(),
                            "gave-up outbox record for envelope {id} is missing detail"
                        );
                    }
                }
                entry.attempts = attempts;
                entry.finish = Some(outcome);
                entry.last_error = detail;
                self.finished_order.retain(|finished_id| finished_id != &id);
                self.finished_order.push_back(id);
                if self.finished_order.len() > MAX_FINISHED_ENTRIES {
                    if let Some(oldest) = self.finished_order.pop_front() {
                        self.entries.remove(&oldest);
                        dropped_finished = true;
                    }
                }
            }
            Record::Withdrawn { id } => {
                let entry = self
                    .entries
                    .get(&id)
                    .with_context(|| format!("outbox record withdraws unknown envelope {id}"))?;
                ensure!(
                    entry.attempts == 0 && entry.finish.is_none(),
                    "envelope {id} was already attempted"
                );
                self.finished_order.retain(|finished_id| finished_id != &id);
                self.entries.remove(&id);
            }
        }
        Ok(dropped_finished)
    }

    /// Rewrites the journal as a snapshot of the retained entries.
    fn compact_journal(&self) -> Result<()> {
        let temporary_path = compaction_path(&self.path);
        let permissions = fs::metadata(&self.path)?.permissions();
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary_path)
            .context("creating the compacted envelope outbox")?;

        for record in self.compact_records()? {
            serde_json::to_writer(&mut file, &record)?;
            file.write_all(b"\n")?;
        }
        fs::set_permissions(&temporary_path, permissions)?;
        file.sync_all()?;
        drop(file);
        replace_journal(&temporary_path, &self.path)
            .context("replacing the envelope outbox with its compacted journal")?;
        sync_parent(&self.path)?;
        Ok(())
    }

    /// Builds a replayable snapshot while preserving the finish-order queue.
    fn compact_records(&self) -> Result<Vec<Record>> {
        // NOTE: the snapshot must satisfy the same replay validation as a
        // live journal (see `apply`): every `Attempted` record increments
        // the attempt count by exactly one, and a `Finished` record carries
        // the count after its final attempt. A snapshot therefore replays
        // an entry's attempt count incrementally (`push_attempt_history`)
        // instead of jumping straight to the final count.
        let mut records = Vec::with_capacity(self.entries.len() * 2);
        for entry in self.entries.values() {
            records.push(match &entry.payload {
                Payload::Envelope(envelope) => Record::Queued {
                    target: entry.target.clone(),
                    envelope: envelope.clone(),
                },
                Payload::Artifact(artifact) => Record::QueuedArtifact {
                    target: entry.target.clone(),
                    artifact: artifact.clone(),
                },
            });
        }

        // Pending entries have no finish-order significance, so their retry
        // state can be replayed before the finished entries.
        for (id, entry) in &self.entries {
            if entry.finish.is_none()
                && (entry.attempts > 0 || entry.next_at != 0 || entry.last_error.is_some())
            {
                push_attempt_increments(&mut records, id, entry.attempts);
                if entry.attempts > 0 {
                    records.push(Record::Attempted {
                        id: id.clone(),
                        attempts: entry.attempts,
                        next_at: entry.next_at,
                        error: entry.last_error.clone().unwrap_or_default(),
                    });
                }
            }
        }

        for id in &self.finished_order {
            let entry = self
                .entries
                .get(id)
                .with_context(|| format!("finished entry {id} is missing during compaction"))?;
            // The `Finished` record itself carries the final attempt count,
            // so only the increments below it are replayed as `Attempted`.
            // A finished entry's `next_at` is inert (`due` skips finished
            // entries), so the increments use a placeholder.
            push_attempt_increments(&mut records, id, entry.attempts);
            records.push(Record::Finished {
                id: id.clone(),
                attempts: entry.attempts,
                outcome: entry
                    .finish
                    .context("finished-order entry has no finish during compaction")?,
                detail: entry.last_error.clone(),
            });
        }
        Ok(records)
    }

    fn insert_queued(&mut self, target: String, payload: Payload) -> Result<()> {
        // The live path checks the target in the enqueue verbs
        // before committing; replay must hold the same line, or a journal
        // record the live API could never produce loads as a due entry and
        // only fails at flush time as a spurious refusal (#5635).
        check_target(&target)?;
        let key = payload.key(&target);
        ensure!(!self.entries.contains_key(&key), "{key} is queued twice");
        self.entries.insert(
            key,
            Entry {
                target,
                payload,
                attempts: 0,
                next_at: 0,
                last_error: None,
                finish: None,
            },
        );
        Ok(())
    }

    fn entry_mut(&mut self, id: &str) -> Result<&mut Entry> {
        self.entries
            .get_mut(id)
            .with_context(|| format!("outbox record names unknown envelope {id}"))
    }
}

/// Pushes placeholder `Attempted` records for the counts `1..below`, so a
/// compacted snapshot replays an entry's attempt count one increment at a
/// time, as replay validation requires. The caller pushes the final record
/// (the real `Attempted` for a pending entry, or the `Finished` record)
/// itself; placeholders carry no retry state.
fn push_attempt_increments(records: &mut Vec<Record>, id: &str, below: u32) {
    for attempts in 1..below {
        records.push(Record::Attempted {
            id: id.to_owned(),
            attempts,
            next_at: 0,
            error: String::new(),
        });
    }
}

/// The sibling file a compaction writes before it replaces the journal.
fn compaction_path(journal: &Path) -> PathBuf {
    let mut path = journal.as_os_str().to_owned();
    path.push(".compact.tmp");
    PathBuf::from(path)
}

/// Makes a rename or removal in the journal's directory durable.
fn sync_parent(journal: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let parent = journal
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        File::open(parent)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = journal;
    Ok(())
}

/// Settles a compaction that a crash interrupted, before the journal is read.
///
/// Compaction writes the whole snapshot to the `.compact.tmp` sibling and
/// syncs it before it touches the journal, so the two leftovers mean:
///
/// - Journal missing, `.compact.tmp` present: the crash fell between the
///   Windows remove and rename (#21434). The snapshot is complete, so it is
///   renamed into place instead of opening an empty outbox.
/// - Both present: the crash came before the journal was replaced, and the
///   snapshot may be partly written. The journal is still complete and is
///   the one that counts; the leftover snapshot is removed, and the next
///   replay compacts again if it still needs to.
fn recover_compaction(journal: &Path) -> io::Result<()> {
    let temporary = compaction_path(journal);
    if !temporary.exists() {
        return Ok(());
    }
    if journal.exists() {
        fs::remove_file(&temporary)?;
    } else {
        fs::rename(&temporary, journal)?;
    }
    sync_parent(journal)
}

/// Replaces the journal at `destination` with the compacted file at
/// `temporary`, as atomically as the platform allows.
#[cfg(not(windows))]
fn replace_journal(temporary: &Path, destination: &Path) -> io::Result<()> {
    // rename(2) replaces an existing destination atomically.
    fs::rename(temporary, destination)
}

/// Replaces the journal at `destination` with the compacted file at
/// `temporary`, as atomically as the platform allows.
#[cfg(windows)]
fn replace_journal(temporary: &Path, destination: &Path) -> io::Result<()> {
    // `fs::rename` cannot replace an existing file on Windows, and the
    // journal always exists by the time compaction runs, so a plain rename
    // would fail every compaction there (Copilot review on PR #4710).
    // Remove-then-rename is the fallback: it is NOT atomic — a crash
    // between the two calls leaves the journal missing and only the
    // `.compact.tmp` file behind. `recover_compaction` renames that
    // complete snapshot into place on the next `Outbox::open` (#21434).
    if destination.exists() {
        fs::remove_file(destination)?;
    }
    fs::rename(temporary, destination)
}

/// Delivers every envelope due at `now`, recording each outcome as it happens.
///
/// The lock is released while a delivery is in flight, so enqueueing is not
/// held up by a slow recipient. Returns how many attempts were made.
///
/// # Errors
///
/// Fails if an outcome cannot be written. Envelopes already recorded stay
/// recorded.
pub async fn flush(outbox: &Mutex<Outbox>, endpoint: &Endpoint, now: u64) -> Result<usize> {
    let (attempts, _denied) = flush_checked(outbox, endpoint, now, |_| true).await?;
    Ok(attempts)
}

/// Like [`flush`], but every due entry is re-checked at send time
/// (#5529 step 3): entries the check denies are not attempted and
/// stay queued — they are not recorded as attempts, so a residency
/// denial at retry (e.g. the evidence expired while the entry
/// waited) neither sends the payload nor burns an attempt. Returns
/// how many attempts were made and how many due entries were denied.
///
/// # Errors
///
/// Fails if an outcome cannot be written. Envelopes already recorded stay
/// recorded.
pub async fn flush_checked(
    outbox: &Mutex<Outbox>,
    endpoint: &Endpoint,
    now: u64,
    check: impl Fn(&Entry) -> bool,
) -> Result<(usize, usize)> {
    let (due, denied_count) = {
        let queue = outbox.lock().await;
        let (admitted, denied) = queue.due_checked(now, check);
        let due: Vec<(String, String, Payload)> = admitted
            .into_iter()
            .filter_map(|id| {
                let entry = queue.entry(&id)?;
                Some((id.clone(), entry.target.clone(), entry.payload.clone()))
            })
            .collect();
        (due, denied.len())
    };
    for (id, target, payload) in &due {
        let outcome = match check_target(target) {
            Ok(addr) => match payload {
                Payload::Envelope(envelope) => deliver(endpoint, addr, envelope).await,
                Payload::Artifact(artifact) => artifact::push(endpoint, addr, artifact).await,
            },
            Err(error) => Outcome::Refused(format!("{error:#}")),
        };
        outbox.lock().await.record(id, now, outcome)?;
    }
    Ok((due.len(), denied_count))
}

/// Reads a recipient: an endpoint ticket, or a bare node ID that resolves
/// through the discovery services the endpoint uses.
///
/// # Errors
///
/// Fails if `target` is neither, so nothing is queued for it.
pub fn check_target(target: &str) -> Result<EndpointAddr> {
    if let Ok(ticket) = target.parse::<EndpointTicket>() {
        return Ok(ticket.endpoint_addr().clone());
    }
    target
        .parse::<EndpointId>()
        .map(EndpointAddr::from)
        .map_err(|error| anyhow!("{target} is neither an endpoint ticket nor a node ID: {error}"))
}

/// [`Outbox::commit`] with the parent-directory sync step supplied by
/// the caller, so a test can inject the post-create sync failure that
/// must be reported instead of acknowledged as durable. Appends to an
/// existing journal are durable once the file data is synced, but a
/// freshly created journal is a new directory entry: without a parent
/// sync after creation, a crash can lose the whole journal even though
/// the commit reported success — and [`Outbox::open`] treats a missing
/// file as an empty log, so the first queued envelope would disappear.
/// The creation path therefore syncs the parent and propagates a
/// failure, and `commit` applies the record only after this returns.
fn commit_with_parent_sync(
    path: &Path,
    record: &Record,
    sync_parent: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<()> {
    commit_many_with_parent_sync(path, std::slice::from_ref(record), sync_parent)
}

/// Appends a non-empty slice of journal records in a single write and data
/// sync, syncing the parent directory once when this call creates the journal.
fn commit_many_with_parent_sync(
    path: &Path,
    records: &[Record],
    sync_parent: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<()> {
    if records.is_empty() {
        return Ok(());
    }
    let mut buffer = String::new();
    for record in records {
        buffer.push_str(&serde_json::to_string(record)?);
        buffer.push('\n');
    }
    let created = !path.exists();
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(buffer.as_bytes())?;
    file.sync_data()?;
    if created {
        let dir = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        sync_parent(dir).with_context(|| {
            format!(
                "sync {} (after create; the new file at {} is not durable)",
                dir.display(),
                path.display()
            )
        })?;
    }
    Ok(())
}

/// Syncs a directory so a new entry inside it is durable. Directory
/// handles are a unixism here; elsewhere the file sync is all the
/// platform offers (the compaction path makes the same split).
#[cfg(unix)]
fn sync_parent_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

/// No-op counterpart of the unix parent sync on other platforms.
#[cfg(not(unix))]
fn sync_parent_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

fn backoff_ms(attempts: u32) -> u64 {
    let shift = attempts.saturating_sub(1).min(20);
    (BASE_DELAY_MS << shift).min(MAX_DELAY_MS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::envelope::EnvelopeKind;
    use iroh::address_lookup::MemoryLookup;
    use iroh::endpoint::Connection;
    use iroh::endpoint::{RelayMode, presets};
    use iroh::protocol::{AcceptError, ProtocolHandler, Router};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[derive(Debug)]
    struct ToggleBoundaryGate {
        allowed: Arc<AtomicBool>,
        checks: Arc<AtomicUsize>,
    }

    impl EnvelopeBoundaryGate for ToggleBoundaryGate {
        fn check_envelope(
            &self,
            _: &str,
            _: Option<&str>,
        ) -> id_core::boundary_surfaces::FrameworkOutcome {
            self.checks.fetch_add(1, Ordering::SeqCst);
            if self.allowed.load(Ordering::SeqCst) {
                id_core::boundary_surfaces::FrameworkOutcome::Allow
            } else {
                id_core::boundary_surfaces::FrameworkOutcome::Deny {
                    placement: Vec::new(),
                    assurance: Vec::new(),
                }
            }
        }
    }

    #[derive(Debug)]
    struct BlockOneSubject;

    impl EnvelopeBoundaryGate for BlockOneSubject {
        fn check_envelope(
            &self,
            subject: &str,
            _: Option<&str>,
        ) -> id_core::boundary_surfaces::FrameworkOutcome {
            if subject == "blocked" {
                id_core::boundary_surfaces::FrameworkOutcome::Deny {
                    placement: Vec::new(),
                    assurance: Vec::new(),
                }
            } else {
                id_core::boundary_surfaces::FrameworkOutcome::Allow
            }
        }
    }

    #[derive(Clone, Debug)]
    struct CountingEnvelopeProtocol(Arc<AtomicUsize>);

    impl ProtocolHandler for CountingEnvelopeProtocol {
        async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            crate::envelope_net::answer_frames(&conn, |_| async {
                crate::envelope_net::Reply::Applied
            })
            .await
        }
    }

    const NOW: u64 = 1_000_000_000;
    const MINUTE: u64 = 60_000;

    fn envelope(id: &str) -> Envelope {
        Envelope {
            kind: EnvelopeKind::FriendRequest,
            from: "ann".to_owned(),
            to: "bo".to_owned(),
            audience: "club".to_owned(),
            id: id.to_owned(),
            request: None,
            at: NOW,
            signature: "00".to_owned(),
        }
    }

    fn target() -> String {
        iroh::SecretKey::from_bytes(&[7; 32]).public().to_string()
    }

    fn path(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("outbox.jsonl")
    }

    async fn endpoint(lookup: Option<&MemoryLookup>) -> Endpoint {
        let builder = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled);
        match lookup {
            Some(lookup) => builder.address_lookup(lookup.clone()).bind().await.unwrap(),
            None => builder.bind().await.unwrap(),
        }
    }

    fn loopback_addr(ep: &Endpoint) -> EndpointAddr {
        EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets().iter().map(|addr| {
                let ip = if addr.ip().is_unspecified() {
                    std::net::Ipv4Addr::LOCALHOST.into()
                } else {
                    addr.ip()
                };
                iroh::TransportAddr::Ip(std::net::SocketAddr::new(ip, addr.port()))
            }),
        )
    }

    #[test]
    fn boundary_denial_prevents_durable_outbox_enqueue() {
        // Oracle: a denied outbound envelope leaves neither an in-memory entry
        // nor a journal file that could be replayed after restart.
        let dir = tempfile::tempdir().unwrap();
        let journal = path(&dir);
        let mut outbox = Outbox::open(&journal).unwrap();
        let checks = Arc::new(AtomicUsize::new(0));
        outbox.set_boundary_gate(Arc::new(ToggleBoundaryGate {
            allowed: Arc::new(AtomicBool::new(false)),
            checks: Arc::clone(&checks),
        }));

        assert!(outbox.enqueue(&target(), envelope("denied")).is_err());

        assert_eq!(outbox.entries().count(), 0);
        assert!(!journal.exists());
        assert_eq!(checks.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn denied_payload_in_a_batch_prevents_all_durable_enqueues() {
        // Oracle: the full batch is boundary-checked before the first journal
        // append, so a later denied payload leaves earlier allowed payloads
        // absent from durable storage too.
        let dir = tempfile::tempdir().unwrap();
        let journal = path(&dir);
        let mut outbox = Outbox::open(&journal).unwrap();
        outbox.set_boundary_gate(Arc::new(BlockOneSubject));
        let mut allowed = envelope("allowed");
        allowed.from = "ann".to_owned();
        let mut denied = envelope("denied");
        denied.from = "blocked".to_owned();
        let target = target();

        assert!(
            outbox
                .enqueue_many(vec![
                    (target.clone(), Payload::Envelope(allowed)),
                    (target, Payload::Envelope(denied)),
                ])
                .is_err()
        );

        assert_eq!(outbox.entries().count(), 0);
        assert!(!journal.exists());
    }

    #[test]
    fn boundary_is_rechecked_before_each_outbox_retry() {
        // Oracle: an envelope queued while allowed is withheld from the due
        // send set when the current BridgeFederation decision changes to deny.
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        let allowed = Arc::new(AtomicBool::new(true));
        let checks = Arc::new(AtomicUsize::new(0));
        outbox.set_boundary_gate(Arc::new(ToggleBoundaryGate {
            allowed: Arc::clone(&allowed),
            checks: Arc::clone(&checks),
        }));
        let target = target();
        let id = Payload::Envelope(envelope("queued")).key(&target);
        outbox.enqueue(&target, envelope("queued")).unwrap();
        allowed.store(false, Ordering::SeqCst);

        let (admitted, denied) = outbox.due_checked(NOW, |_| true);

        assert!(admitted.is_empty());
        assert_eq!(denied, vec![id]);
        assert_eq!(checks.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn boundary_denial_keeps_a_queued_envelope_off_the_transport() {
        // Oracle: a payload admitted at enqueue but denied at retry makes no
        // transport connection and consumes no attempt.
        let server = endpoint(None).await;
        let accepted = Arc::new(AtomicUsize::new(0));
        let _router = Router::builder(server.clone())
            .accept(
                crate::envelope_net::ENVELOPE_ALPN,
                CountingEnvelopeProtocol(Arc::clone(&accepted)),
            )
            .spawn();
        let lookup = MemoryLookup::new();
        let addr = loopback_addr(&server);
        lookup.add_endpoint_info(addr);
        let client = endpoint(Some(&lookup)).await;

        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        let allowed = Arc::new(AtomicBool::new(true));
        outbox.set_boundary_gate(Arc::new(ToggleBoundaryGate {
            allowed: Arc::clone(&allowed),
            checks: Arc::new(AtomicUsize::new(0)),
        }));
        let target = server.id().to_string();
        outbox
            .enqueue(&target, envelope("queued-for-retry"))
            .unwrap();
        allowed.store(false, Ordering::SeqCst);
        let outbox = Mutex::new(outbox);

        assert_eq!(flush(&outbox, &client, NOW).await.unwrap(), 0);

        assert_eq!(accepted.load(Ordering::SeqCst), 0);
        let queue = outbox.lock().await;
        let entry = queue.entries().next().unwrap();
        assert_eq!(entry.attempts, 0);
        assert_eq!(entry.finish, None);
    }

    fn queued_line(id: &str) -> String {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        outbox.enqueue(&target(), envelope(id)).unwrap();
        fs::read_to_string(path(&dir))
            .unwrap()
            .trim_end_matches('\n')
            .to_owned()
    }

    fn queued_record(id: &str) -> Record {
        Record::Queued {
            target: target(),
            envelope: envelope(id),
        }
    }

    fn write_records(dir: &tempfile::TempDir, records: impl IntoIterator<Item = Record>) {
        let text = records
            .into_iter()
            .map(|record| format!("{}\n", serde_json::to_string(&record).unwrap()))
            .collect::<String>();
        fs::write(path(dir), text).unwrap();
    }

    fn assert_replay_error(records: impl IntoIterator<Item = Record>, line: usize, reason: &str) {
        let dir = tempfile::tempdir().unwrap();
        write_records(&dir, records);
        let error = Outbox::open(path(&dir))
            .err()
            .expect("invalid replay should fail");
        let message = format!("{error:#}");
        assert!(message.contains(&format!("line {line}")), "{message}");
        assert!(message.contains(reason), "{message}");
    }

    #[test]
    fn a_target_is_a_ticket_or_a_bare_node_id() {
        let id = iroh::SecretKey::from_bytes(&[7; 32]).public();
        let addr = EndpointAddr::from(id);
        let ticket = EndpointTicket::new(addr.clone()).to_string();
        assert_eq!(check_target(&ticket).unwrap(), addr);
        assert_eq!(check_target(&id.to_string()).unwrap(), addr);
        assert!(check_target("not a target").is_err());
    }

    #[test]
    fn queued_envelopes_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        outbox.enqueue(&target(), envelope("e1")).unwrap();
        drop(outbox);

        let reopened = Outbox::open(path(&dir)).unwrap();
        assert_eq!(reopened.due(NOW), vec!["e1".to_owned()]);
        assert_eq!(
            reopened.entry("e1").unwrap().payload,
            Payload::Envelope(envelope("e1"))
        );
    }

    #[test]
    fn a_retry_waits_for_its_backoff_and_then_gives_up() {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        outbox.enqueue(&target(), envelope("e1")).unwrap();

        outbox
            .record("e1", NOW, Outcome::Retry("down".to_owned()))
            .unwrap();
        let entry = outbox.entry("e1").unwrap();
        assert_eq!((entry.attempts, entry.next_at), (1, NOW + MINUTE));
        assert_eq!(outbox.due(NOW + MINUTE - 1), [] as [String; 0]);
        assert_eq!(outbox.due(NOW + MINUTE), vec!["e1".to_owned()]);

        for attempt in 2..=MAX_ATTEMPTS {
            outbox
                .record("e1", NOW, Outcome::Retry("down".to_owned()))
                .unwrap();
            assert_eq!(outbox.entry("e1").unwrap().attempts, attempt);
        }
        let entry = outbox.entry("e1").unwrap();
        assert_eq!(entry.finish, Some(Finish::GaveUp));
        assert_eq!(outbox.due(u64::MAX), [] as [String; 0]);

        let reopened = Outbox::open(path(&dir)).unwrap();
        assert_eq!(reopened.entry("e1").unwrap().finish, Some(Finish::GaveUp));
    }

    #[test]
    fn a_refusal_is_final() {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        outbox.enqueue(&target(), envelope("e1")).unwrap();
        outbox
            .record("e1", NOW, Outcome::Refused("bad signature".to_owned()))
            .unwrap();
        let entry = outbox.entry("e1").unwrap();
        assert_eq!(entry.finish, Some(Finish::Refused));
        assert_eq!(entry.last_error.as_deref(), Some("bad signature"));
        assert_eq!(outbox.due(u64::MAX), [] as [String; 0]);
        assert!(outbox.record("e1", NOW, Outcome::Delivered).is_err());
        drop(outbox);

        let reopened = Outbox::open(path(&dir)).unwrap();
        assert_eq!(reopened.entry("e1").unwrap().finish, Some(Finish::Refused));
        assert_eq!(
            reopened.entry("e1").unwrap().last_error.as_deref(),
            Some("bad signature")
        );
    }

    #[test]
    fn a_delivery_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        outbox.enqueue(&target(), envelope("e1")).unwrap();
        outbox.record("e1", NOW, Outcome::Delivered).unwrap();
        drop(outbox);

        let reopened = Outbox::open(path(&dir)).unwrap();
        assert_eq!(
            reopened.entry("e1").unwrap().finish,
            Some(Finish::Delivered)
        );
        assert!(reopened.entry("e1").unwrap().last_error.is_none());
    }

    #[test]
    fn runtime_retains_the_newest_finished_entries_in_finish_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        let total = MAX_FINISHED_ENTRIES + 5;

        for index in 0..total {
            let id = format!("e{index:03}");
            outbox.enqueue(&target(), envelope(&id)).unwrap();
        }
        for index in (0..total).step_by(2).chain((1..total).step_by(2)) {
            let id = format!("e{index:03}");
            outbox.record(&id, NOW, Outcome::Delivered).unwrap();
        }

        assert_eq!(
            outbox
                .entries()
                .filter(|entry| entry.finish.is_some())
                .count(),
            MAX_FINISHED_ENTRIES
        );
        for oldest in [0, 2, 4, 6, 8] {
            assert!(outbox.entry(&format!("e{oldest:03}")).is_none());
        }
        assert!(outbox.entry("e001").is_some());
        assert!(outbox.entry("e104").is_some());

        outbox.enqueue(&target(), envelope("pending")).unwrap();
        assert_eq!(outbox.entries().count(), MAX_FINISHED_ENTRIES + 1);
        assert_eq!(outbox.due(NOW), vec!["pending".to_owned()]);
    }

    /// Builds a journal whose replay compacts, and returns it with the
    /// entries that survive compaction.
    fn compactable_journal(dir: &tempfile::TempDir) -> (PathBuf, BTreeMap<String, Entry>) {
        let journal = path(dir);
        let mut outbox = Outbox::open(&journal).unwrap();
        for index in 0..MAX_FINISHED_ENTRIES + 3 {
            let id = format!("e{index:03}");
            outbox.enqueue(&target(), envelope(&id)).unwrap();
            outbox.record(&id, NOW, Outcome::Delivered).unwrap();
        }
        outbox.enqueue(&target(), envelope("pending")).unwrap();
        let expected = outbox.entries.clone();
        drop(outbox);
        (journal, expected)
    }

    #[test]
    fn open_recovers_a_compacted_journal_left_by_a_crash_mid_replace() {
        let dir = tempfile::tempdir().unwrap();
        let (journal, expected) = compactable_journal(&dir);
        // Replay compacts the journal; keep that complete snapshot.
        drop(Outbox::open(&journal).unwrap());
        let snapshot = fs::read(&journal).unwrap();

        // The Windows crash window: the journal was removed and the
        // compacted snapshot was never renamed into place.
        fs::remove_file(&journal).unwrap();
        fs::write(compaction_path(&journal), &snapshot).unwrap();

        let reopened = Outbox::open(&journal).unwrap();
        assert_eq!(reopened.entries, expected);
        assert!(reopened.entry("pending").is_some());
        assert_eq!(fs::read(&journal).unwrap(), snapshot);
        assert!(!compaction_path(&journal).exists());
    }

    #[test]
    fn open_keeps_the_journal_over_a_leftover_partial_compaction() {
        let dir = tempfile::tempdir().unwrap();
        let (journal, expected) = compactable_journal(&dir);
        // A crash before the replace: the journal is whole and the snapshot
        // beside it is cut short. The journal wins and is compacted again.
        fs::write(
            compaction_path(&journal),
            &queued_line("partial").as_bytes()[..10],
        )
        .unwrap();

        let reopened = Outbox::open(&journal).unwrap();
        assert_eq!(reopened.entries, expected);
        assert!(reopened.entry("partial").is_none());
        assert!(!compaction_path(&journal).exists());
        assert!(!fs::read_to_string(&journal).unwrap().contains("e000"));
    }

    #[test]
    fn replay_compacts_finished_history_and_preserves_state_and_finish_order() {
        let dir = tempfile::tempdir().unwrap();
        let journal = path(&dir);
        let mut outbox = Outbox::open(&journal).unwrap();
        let total = MAX_FINISHED_ENTRIES + 5;

        for index in 0..total {
            let id = format!("e{index:03}");
            outbox.enqueue(&target(), envelope(&id)).unwrap();
        }
        for index in (0..total).step_by(2).chain((1..total).step_by(2)) {
            let id = format!("e{index:03}");
            outbox.record(&id, NOW, Outcome::Delivered).unwrap();
        }
        outbox.enqueue(&target(), envelope("pending-now")).unwrap();
        outbox
            .enqueue(&target(), envelope("pending-later"))
            .unwrap();
        outbox
            .record("pending-later", NOW, Outcome::Retry("down".to_owned()))
            .unwrap();

        let expected_entries = outbox.entries.clone();
        let expected_due_now = outbox.due(NOW);
        let expected_due_later = outbox.due(NOW + MINUTE);
        drop(outbox);

        // A parseable record without its trailing newline is still a torn tail;
        // open must truncate it before compacting the completed history.
        let mut file = OpenOptions::new().append(true).open(&journal).unwrap();
        file.write_all(queued_line("torn").as_bytes()).unwrap();
        drop(file);

        let reopened = Outbox::open(&journal).unwrap();
        assert_eq!(reopened.entries, expected_entries);
        assert_eq!(reopened.due(NOW), expected_due_now);
        assert_eq!(reopened.due(NOW + MINUTE), expected_due_later);
        assert!(reopened.entry("torn").is_none());

        let compacted = fs::read_to_string(&journal).unwrap();
        assert!(compacted.ends_with('\n'));
        assert!(!compacted.contains("e000"));
        assert!(!compacted.contains("e002"));
        assert!(compacted.contains("e001"));
        assert!(compacted.contains("pending-later"));
        drop(reopened);

        let mut reopened_again = Outbox::open(&journal).unwrap();
        assert_eq!(reopened_again.entries, expected_entries);
        assert_eq!(reopened_again.due(NOW), expected_due_now);
        assert_eq!(reopened_again.due(NOW + MINUTE), expected_due_later);
        assert_eq!(fs::read_to_string(&journal).unwrap(), compacted);

        // Compaction must keep the relative finish order so the next finish
        // evicts the oldest entry that survived the first cap.
        reopened_again
            .enqueue(&target(), envelope("next-finish"))
            .unwrap();
        reopened_again
            .record("next-finish", NOW, Outcome::Delivered)
            .unwrap();
        assert!(reopened_again.entry("e010").is_none());
        assert!(reopened_again.entry("e001").is_some());
    }

    #[test]
    fn a_withdrawn_envelope_is_gone_and_stays_gone() {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        outbox.enqueue(&target(), envelope("e1")).unwrap();
        outbox.withdraw("e1").unwrap();
        assert!(outbox.entry("e1").is_none());
        assert_eq!(outbox.due(u64::MAX), [] as [String; 0]);
        assert!(outbox.withdraw("e1").is_err());
        drop(outbox);

        let reopened = Outbox::open(path(&dir)).unwrap();
        assert!(reopened.entry("e1").is_none());
    }

    #[test]
    fn test_blank_and_whitespace_lines_are_skipped_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let contents = format!("{}\n\n \t\r\n{}\n\n", queued_line("e1"), queued_line("e2"));
        fs::write(path(&dir), &contents).unwrap();

        let outbox = Outbox::open(path(&dir)).unwrap();
        assert!(outbox.entry("e1").is_some());
        assert!(outbox.entry("e2").is_some());
        assert_eq!(fs::read_to_string(path(&dir)).unwrap(), contents);
    }

    #[test]
    fn test_blank_lines_before_a_torn_tail_are_kept_when_the_tail_is_truncated() {
        let dir = tempfile::tempdir().unwrap();
        let kept = format!("{}\n \t\n", queued_line("e1"));
        fs::write(path(&dir), format!("{kept}{{\"op\":\"queued\"")).unwrap();

        let outbox = Outbox::open(path(&dir)).unwrap();
        assert!(outbox.entry("e1").is_some());
        assert_eq!(fs::read_to_string(path(&dir)).unwrap(), kept);
    }

    #[test]
    fn a_torn_last_line_is_dropped_and_not_mixed_into_the_next_record() {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        outbox.enqueue(&target(), envelope("e1")).unwrap();
        drop(outbox);
        let mut file = OpenOptions::new().append(true).open(path(&dir)).unwrap();
        // The tail is cut after the first byte of a multibyte name.
        file.write_all(b"{\"name\":\"Jos\xc3").unwrap();
        drop(file);

        let mut outbox = Outbox::open(path(&dir)).unwrap();
        assert!(outbox.entry("e1").is_some());
        outbox.enqueue(&target(), envelope("e2")).unwrap();
        drop(outbox);

        let reopened = Outbox::open(path(&dir)).unwrap();
        assert!(reopened.entry("e1").is_some() && reopened.entry("e2").is_some());
    }

    #[test]
    fn a_parseable_torn_last_line_is_also_dropped() {
        // #1620: the torn tail here is a complete JSON record missing
        // only its trailing newline. Before the fix, open accepted it,
        // and the next append merged two records onto one line.
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        outbox.enqueue(&target(), envelope("e1")).unwrap();
        drop(outbox);
        // A whole record line for e2, written by a healthy outbox, with
        // its newline stripped to simulate the crash cut.
        let scratch = tempfile::tempdir().unwrap();
        let mut other = Outbox::open(path(&scratch)).unwrap();
        other.enqueue(&target(), envelope("e2")).unwrap();
        drop(other);
        let line = fs::read_to_string(path(&scratch)).unwrap();
        let mut file = OpenOptions::new().append(true).open(path(&dir)).unwrap();
        file.write_all(line.trim_end_matches('\n').as_bytes())
            .unwrap();
        drop(file);

        let mut outbox = Outbox::open(path(&dir)).unwrap();
        assert!(outbox.entry("e1").is_some());
        assert!(
            outbox.entry("e2").is_none(),
            "the parseable torn record must be dropped, not accepted"
        );
        // The file was truncated to the last complete line, so the next
        // append starts on its own line and round-trips.
        outbox.enqueue(&target(), envelope("e2")).unwrap();
        drop(outbox);

        let reopened = Outbox::open(path(&dir)).unwrap();
        assert!(reopened.entry("e1").is_some() && reopened.entry("e2").is_some());
    }

    #[test]
    fn a_corrupt_complete_line_stops_the_load() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(path(&dir), "\nnot json\n").unwrap();
        let error = Outbox::open(path(&dir)).err().unwrap();
        assert!(format!("{error:#}").contains("envelope outbox line 2 is corrupt"));
    }

    #[test]
    fn replay_rejects_attempt_after_finish() {
        assert_replay_error(
            [
                queued_record("e1"),
                Record::Finished {
                    id: "e1".to_owned(),
                    attempts: 1,
                    outcome: Finish::Delivered,
                    detail: None,
                },
                Record::Attempted {
                    id: "e1".to_owned(),
                    attempts: 2,
                    next_at: NOW + MINUTE,
                    error: "down".to_owned(),
                },
            ],
            3,
            "already finished",
        );
    }

    #[test]
    fn replay_rejects_a_second_finish() {
        assert_replay_error(
            [
                queued_record("e1"),
                Record::Finished {
                    id: "e1".to_owned(),
                    attempts: 1,
                    outcome: Finish::Delivered,
                    detail: None,
                },
                Record::Finished {
                    id: "e1".to_owned(),
                    attempts: 2,
                    outcome: Finish::Refused,
                    detail: Some("bad signature".to_owned()),
                },
            ],
            3,
            "already finished",
        );
    }

    #[test]
    fn replay_rejects_attempt_count_regression() {
        let mut records = vec![queued_record("e1")];
        for attempts in 1..=5 {
            records.push(Record::Attempted {
                id: "e1".to_owned(),
                attempts,
                next_at: NOW + u64::from(attempts) * MINUTE,
                error: "down".to_owned(),
            });
        }
        records.push(Record::Attempted {
            id: "e1".to_owned(),
            attempts: 2,
            next_at: NOW + 2 * MINUTE,
            error: "down".to_owned(),
        });

        assert_replay_error(records, 7, "expected 6 attempts, got 2");
    }

    #[test]
    fn replay_rejects_withdrawal_after_an_attempt() {
        assert_replay_error(
            [
                queued_record("e1"),
                Record::Attempted {
                    id: "e1".to_owned(),
                    attempts: 1,
                    next_at: NOW + MINUTE,
                    error: "down".to_owned(),
                },
                Record::Withdrawn {
                    id: "e1".to_owned(),
                },
            ],
            3,
            "already attempted",
        );
    }

    #[test]
    fn replay_rejects_withdrawal_after_finish() {
        assert_replay_error(
            [
                queued_record("e1"),
                Record::Finished {
                    id: "e1".to_owned(),
                    attempts: 1,
                    outcome: Finish::Delivered,
                    detail: None,
                },
                Record::Withdrawn {
                    id: "e1".to_owned(),
                },
            ],
            3,
            "already attempted",
        );
    }

    #[test]
    fn replay_rejects_a_queued_record_with_a_malformed_target() {
        assert_replay_error(
            [Record::Queued {
                target: "not a target".to_owned(),
                envelope: envelope("e1"),
            }],
            1,
            "is neither an endpoint ticket nor a node ID",
        );
    }

    #[test]
    fn replay_rejects_a_queued_artifact_record_with_a_malformed_target() {
        let artifact = SignedArtifact {
            author: "00".to_owned(),
            seq: 1,
            prev: String::new(),
            kind: "note".to_owned(),
            body: serde_json::Value::Null,
            after: Vec::new(),
            hash: "00".to_owned(),
            signature: "00".to_owned(),
        };
        assert_replay_error(
            [Record::QueuedArtifact {
                target: "not a target".to_owned(),
                artifact,
            }],
            1,
            "is neither an endpoint ticket nor a node ID",
        );
    }

    #[test]
    fn due_checked_re_evaluates_the_policy_at_call_time() {
        // #5529 step 3: an entry queued while its evidence was
        // current is denied at retry once the evidence has expired;
        // the entry stays queued and unattempted throughout.
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        outbox.enqueue(&target(), envelope("e1")).unwrap();
        let evidence_expires_at = NOW + MINUTE;
        let (admitted, denied) = outbox.due_checked(NOW, |_| NOW < evidence_expires_at);
        assert_eq!(admitted, vec!["e1".to_owned()]);
        assert_eq!(denied, [] as [String; 0]);
        let retry_at = NOW + 2 * MINUTE;
        let (admitted, denied) = outbox.due_checked(retry_at, |_| retry_at < evidence_expires_at);
        assert_eq!(admitted, [] as [String; 0]);
        assert_eq!(denied, vec!["e1".to_owned()]);
        // Denied, not finished: the entry is still queued and due.
        assert_eq!(outbox.due(retry_at), vec!["e1".to_owned()]);
        assert!(outbox.entry("e1").unwrap().finish.is_none());
    }

    #[test]
    fn a_node_id_is_required() {
        assert!(check_target(&target()).is_ok());
        assert!(check_target("https://bo.example/envelope").is_err());
        assert!(check_target("not a node").is_err());
    }

    // Oracle (#16719): creating the outbox journal is a new directory
    // entry and needs a parent-directory sync after the file sync;
    // appending to an existing journal does not (the file-data sync
    // already covers it).
    #[test]
    fn commit_syncs_the_parent_only_when_it_creates_the_journal() {
        let dir = tempfile::tempdir().unwrap();
        let journal = path(&dir);

        let syncs = std::cell::Cell::new(0_u32);
        commit_with_parent_sync(&journal, &queued_record("e1"), |synced_dir| {
            assert_eq!(synced_dir, dir.path());
            assert!(journal.exists(), "sync ran before the file was created");
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(syncs.get(), 1, "creation must sync the parent directory");

        commit_with_parent_sync(&journal, &queued_record("e2"), |_| {
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            syncs.get(),
            1,
            "append to an existing journal must not re-sync"
        );

        let reopened = Outbox::open(journal).unwrap();
        assert_eq!(reopened.entries().count(), 2);
    }

    // Oracle (#16719): a parent-directory sync failure on first creation
    // is returned to the caller as an error, not acknowledged as a
    // durable record.
    #[test]
    fn a_parent_sync_failure_on_creation_is_not_acknowledged() {
        let dir = tempfile::tempdir().unwrap();
        let journal = path(&dir);
        let error = commit_with_parent_sync(&journal, &queued_record("e1"), |_| {
            Err(io::Error::other("injected directory sync failure"))
        })
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("not durable"),
            "creation sync failure must propagate, got {error:#}"
        );
    }

    #[test]
    fn outbox_and_entry_observability_helpers_track_queue_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut outbox = Outbox::open(path(&dir)).unwrap();
        assert!(outbox.is_empty());
        assert_eq!(outbox.len(), 0);
        assert_eq!(outbox.pending_count(), 0);
        assert_eq!(outbox.finished_count(), 0);
        assert_eq!(outbox.due_count(0), 0);

        outbox.enqueue(&target(), envelope("obs-1")).unwrap();
        outbox.enqueue(&target(), envelope("obs-2")).unwrap();
        assert!(!outbox.is_empty());
        assert_eq!(outbox.len(), 2);
        assert_eq!(outbox.pending_count(), 2);
        assert_eq!(outbox.finished_count(), 0);
        assert_eq!(outbox.due_count(1_000), 2);
        assert!(outbox.entry("obs-1").unwrap().is_due(1_000));
        assert!(!outbox.entry("obs-1").unwrap().is_finished());

        outbox.record("obs-1", 1_000, Outcome::Delivered).unwrap();
        assert_eq!(outbox.len(), 2);
        assert_eq!(outbox.pending_count(), 1);
        assert_eq!(outbox.finished_count(), 1);
        assert_eq!(outbox.due_count(1_000), 1);
        assert!(outbox.entry("obs-1").unwrap().is_finished());
        assert!(!outbox.entry("obs-1").unwrap().is_due(1_000));
    }

    #[test]
    fn batch_commit_syncs_parent_once_on_creation_and_replays_all_records() {
        let dir = tempfile::tempdir().unwrap();
        let journal = path(&dir);

        let syncs = std::cell::Cell::new(0_u32);
        let batch = vec![
            queued_record("batch-1"),
            queued_record("batch-2"),
            queued_record("batch-3"),
        ];
        commit_many_with_parent_sync(&journal, &batch, |synced_dir| {
            assert_eq!(synced_dir, dir.path());
            assert!(journal.exists());
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            syncs.get(),
            1,
            "batch creation must sync parent directory once"
        );

        commit_many_with_parent_sync(&journal, &[], |_| {
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(syncs.get(), 1, "empty batch must be a no-op");

        let append_batch = vec![queued_record("batch-4"), queued_record("batch-5")];
        commit_many_with_parent_sync(&journal, &append_batch, |_| {
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            syncs.get(),
            1,
            "appending a batch must not re-sync parent directory"
        );

        let reopened = Outbox::open(journal).unwrap();
        assert_eq!(reopened.entries().count(), 5);
    }

    #[test]
    fn batch_commit_propagates_parent_sync_failure_on_creation() {
        let dir = tempfile::tempdir().unwrap();
        let journal = path(&dir);
        let batch = vec![queued_record("b-err-1"), queued_record("b-err-2")];
        let error = commit_many_with_parent_sync(&journal, &batch, |_| {
            Err(io::Error::other("injected batch directory sync failure"))
        })
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("not durable"),
            "batch creation sync failure must propagate, got {error:#}"
        );
    }
}
