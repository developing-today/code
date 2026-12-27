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

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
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
        Ok(Self {
            events: Arc::new(Mutex::new(LocalEvents::open(dir, key)?)),
            clock: Mutex::new(Confirmations::default()),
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
    /// Fails if the store refuses the write (for example on a full disk);
    /// the journal then still holds every earlier event.
    pub async fn save(&self, media_type: &str, content: &[u8]) -> Result<Hash> {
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
