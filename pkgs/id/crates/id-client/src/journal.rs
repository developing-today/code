//! The client's local journal and reconnect sync (slice 3 of #7938).
//!
//! The phone keeps its own journal in app-private storage and syncs it
//! through ID's existing event-sync seam when it can reach a peer. There
//! is no second database: the journal *is* [`LocalEvents`], the same
//! signed event store `id serve` keeps, and sync is the existing
//! `/id-range-sync/1` range session ([`id_events::event_sync`]), whose
//! receiving store decides every event through its own ingest.
//!
//! The design's journal-truth rule (§3.1 and acceptance 3 of the
//! Android client design) is that nothing saved locally is shown as
//! held by the world before the world has it. [`ClientJournal`] keeps
//! that rule with one conservative signal and no new schema:
//!
//! - A save is [`SyncState::SavedLocally`] when it is written.
//! - It becomes [`SyncState::Synchronized`] only after a *clean*
//!   session that began after the save: a completed range session in
//!   which neither side sent or received anything and the symmetric
//!   difference was empty, so both stores held the same set of events.
//! - A failed or interrupted session changes nothing, and so does a
//!   session that still moved events: the next clean one confirms.
//! - Reopening the journal forgets every confirmation. Everything reads
//!   as saved locally until a clean session after the reopen, so a
//!   restart can only under-claim, never over-claim.
//!
//! "Synchronized" means the peer *holds* the event. Whether the world's
//! writer-set rules applied it or voided it is the world's projection,
//! which this client reads like any other synced state; it is not
//! inferred here.
//!
//! Storage is bounded, and the journal fails closed when it runs out
//! (the Android design's §3.2 rule: disk exhaustion leaves the last
//! valid journal recoverable and visibly reports unsynchronized work).
//! A journal opened with [`ClientJournal::open_with_storage_budget`]
//! refuses a save *before* writing when the journal directory already
//! holds at least the budgeted bytes, so a refused save changes
//! nothing: every earlier event stays readable, in this process and
//! after a reopen. [`ClientJournal::unsynchronized`] is the visible
//! report: the events this journal authored that no clean session has
//! confirmed yet, derived from the store itself, so the report is the
//! same after a reopen as it was before it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, bail};
use id_events::event_sync::sync_with_peer;
use id_events::local_events::LocalEvents;
use id_events::pull_policy::PullGate;
use iroh::{Endpoint, EndpointAddr};
use p2panda_core::{Hash, SigningKey};
use tokio::sync::Mutex;

/// How far one locally saved event has travelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncState {
    /// Written to this device's journal; no clean session has confirmed
    /// that a peer holds it.
    SavedLocally,
    /// A clean session after the save showed the peer's store and this
    /// journal held the same events.
    Synchronized,
}

/// What one [`ClientJournal::reconnect_sync`] call did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Range sessions run, including the final clean one.
    pub sessions: u32,
    /// Events this journal sent across all sessions.
    pub sent: usize,
    /// Events this journal received across all sessions.
    pub received: usize,
    /// Whether the last session was clean, confirming every earlier save.
    pub clean: bool,
}

/// The client's local journal: one [`LocalEvents`] store in an
/// app-private directory, plus the in-memory sync confirmations
/// described in the module docs.
#[derive(Debug)]
pub struct ClientJournal {
    events: Arc<Mutex<LocalEvents>>,
    /// Bumped by every save and every session start.
    clock: Mutex<Confirmations>,
    /// The journal's directory, measured against `budget` before a save.
    dir: PathBuf,
    /// The storage budget in bytes, if the journal was opened with one.
    /// `None` means the journal does not second-guess the filesystem:
    /// a store refusal still propagates out of a save unchanged.
    budget: Option<u64>,
}

/// The bytes held by the files under `dir`, recursively. Entries that
/// vanish or cannot be read while measuring are skipped: the figure is
/// a budget check, not an audit.
fn dir_bytes(dir: &Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

#[derive(Debug, Default)]
struct Confirmations {
    /// A counter that orders saves against session starts.
    tick: u64,
    /// The tick each save in this process was written at.
    saved_at: HashMap<Hash, u64>,
    /// The start tick of the newest clean session, if any.
    clean_since: Option<u64>,
}

impl ClientJournal {
    /// Opens (or creates) the journal in `dir`, signing as `key`.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be opened, for example while another
    /// process holds it.
    pub fn open(dir: &Path, key: SigningKey) -> Result<Self> {
        Self::open_inner(dir, key, None)
    }

    /// Opens (or creates) the journal in `dir`, refusing saves once the
    /// journal directory holds at least `budget_bytes`.
    ///
    /// The budget models the storage the OS makes available to the
    /// app-private journal directory: when it is exhausted, the next
    /// save is refused before anything is written, so the last valid
    /// journal stays exactly as it was. A budget of 0 is a full disk:
    /// the store the open itself creates already meets it, so every
    /// save is refused while every earlier event stays readable.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be opened, for example while another
    /// process holds it.
    pub fn open_with_storage_budget(
        dir: &Path,
        key: SigningKey,
        budget_bytes: u64,
    ) -> Result<Self> {
        Self::open_inner(dir, key, Some(budget_bytes))
    }

    fn open_inner(dir: &Path, key: SigningKey, budget: Option<u64>) -> Result<Self> {
        Ok(Self {
            events: Arc::new(Mutex::new(LocalEvents::open(dir, key)?)),
            clock: Mutex::new(Confirmations::default()),
            dir: dir.to_path_buf(),
            budget,
        })
    }

    /// The journal's store, for the shell's read paths and for serving
    /// it to a peer.
    #[must_use]
    pub fn events(&self) -> Arc<Mutex<LocalEvents>> {
        Arc::clone(&self.events)
    }

    /// Saves `content` as a new document in the local journal and
    /// returns its event ID. The save is [`SyncState::SavedLocally`]
    /// until a clean session confirms it.
    ///
    /// # Errors
    ///
    /// Fails if the store refuses the write (for example on a full disk),
    /// or if the journal was opened with a storage budget and the
    /// journal directory already holds at least the budgeted bytes.
    /// Either way the refusal happens before anything is written, so
    /// the journal still holds every earlier event.
    pub async fn save(&self, media_type: &str, content: &[u8]) -> Result<Hash> {
        if let Some(budget) = self.budget {
            let used = dir_bytes(&self.dir);
            if used >= budget {
                bail!(
                    "the journal storage is full: {used} of {budget} budgeted bytes \
                     are already held by {}; the save was refused before writing, \
                     and the journal is unchanged",
                    self.dir.display()
                );
            }
        }
        let id = self
            .events
            .lock()
            .await
            .publish(media_type, content, &[])?
            .id;
        let mut clock = self.clock.lock().await;
        clock.tick += 1;
        let tick = clock.tick;
        clock.saved_at.insert(id, tick);
        Ok(id)
    }

    /// Whether the journal holds `id` in its applied history.
    pub async fn holds(&self, id: Hash) -> bool {
        self.events.lock().await.history(id).is_ok()
    }

    /// How far `id` has travelled, per the module docs. An event this
    /// process did not save (one saved before a reopen, or one that
    /// arrived by sync) reads as synchronized only once a clean session
    /// has run in this process.
    pub async fn state(&self, id: Hash) -> SyncState {
        let clock = self.clock.lock().await;
        let saved = clock.saved_at.get(&id).copied().unwrap_or(0);
        match clock.clean_since {
            Some(start) if start > saved => SyncState::Synchronized,
            _ => SyncState::SavedLocally,
        }
    }

    /// The visible report of unsynchronized work: every event this
    /// journal's key authored, in chain order, that no clean session
    /// has confirmed a peer holds.
    ///
    /// The list is derived from the store's own chain, not from this
    /// process's memory, so a reopened journal reports the saves its
    /// previous process left unconfirmed exactly as that process last
    /// saw them — a restart can only grow the report (it forgets
    /// confirmations), never shrink it.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read.
    pub async fn unsynchronized(&self) -> Result<Vec<Hash>> {
        let authored: Vec<Hash> = {
            let events = self.events.lock().await;
            let author = events.author();
            // The shared handle's read preserves the store's own error
            // the way `LocalEvents`' own read seam reports it.
            match events.shared_store().read(|store| {
                let result = (|| {
                    let mut ids = Vec::new();
                    if let Some(chain) = store.chain(&author)? {
                        for seq in 0..chain.next_seq {
                            if let Some(event) = store.event(&author, seq)? {
                                ids.push(event.id);
                            }
                        }
                    }
                    Ok::<_, id_events::event_store::StoreError>(ids)
                })();
                Ok(result)
            }) {
                Ok(Ok(ids)) => ids,
                Ok(Err(error)) => return Err(error.into()),
                Err(_poisoned) => bail!("the event store lock is poisoned"),
            }
        };
        let mut pending = Vec::new();
        for id in authored {
            if self.state(id).await == SyncState::SavedLocally {
                pending.push(id);
            }
        }
        Ok(pending)
    }

    /// Syncs with `peer` through the existing range-sync seam until a
    /// clean session confirms both stores agree, running at most
    /// `max_sessions` sessions.
    ///
    /// # Errors
    ///
    /// Returns the first session error (an unreachable or refusing peer,
    /// a protocol break, a deadline). Confirmations are untouched by a
    /// failed session, so the caller can simply call again on reconnect.
    pub async fn reconnect_sync(
        &self,
        endpoint: &Endpoint,
        peer: EndpointAddr,
        gate: &PullGate,
        max_sessions: u32,
    ) -> Result<SyncReport> {
        let mut report = SyncReport::default();
        while report.sessions < max_sessions {
            let start = {
                let mut clock = self.clock.lock().await;
                clock.tick += 1;
                clock.tick
            };
            let outcome = sync_with_peer(endpoint, peer.clone(), &self.events, gate).await?;
            report.sessions += 1;
            report.sent += outcome.sent;
            report.received += outcome.received;
            if outcome.sent == 0 && outcome.received == 0 && outcome.learned.is_empty() {
                let mut clock = self.clock.lock().await;
                if clock.clean_since.is_none_or(|old| start > old) {
                    clock.clean_since = Some(start);
                }
                report.clean = true;
                return Ok(report);
            }
            // The accepting side applies what it received in its own task;
            // give it a moment before the confirming session.
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        Ok(report)
    }
}
