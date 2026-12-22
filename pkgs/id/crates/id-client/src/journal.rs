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
//! holds at least the budgeted bytes, or when the save's own projected
//! post-save size — the bytes already held plus the signed event the
//! save would record, overhead and content counted by
//! [`LocalEvents::publish_projected_bytes`] — would cross the budget,
//! and a measurement that cannot inspect every path refuses the save
//! the same way instead of trusting a partial count, so a refused save
//! changes nothing: every earlier event stays readable, in this
//! process and after a reopen. [`ClientJournal::unsynchronized`] is the visible
//! report: the events this journal authored that no clean session has
//! confirmed yet, derived from the store itself, so the report is the
//! same after a reopen as it was before it.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use id_core::connectivity::{DIAL_TIMEOUT, connect};
use id_events::event_store::sync::ALPN;
use id_events::event_sync::SESSION_DEADLINE;
use id_events::local_events::LocalEvents;
use id_events::pull_policy::PullGate;
use iroh::{Endpoint, EndpointAddr, EndpointId};
use p2panda_core::{Hash, SeqNum, SigningKey};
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

impl SyncState {
    /// True when a clean session has confirmed the event with a peer.
    #[must_use]
    pub const fn is_synchronized(self) -> bool {
        matches!(self, Self::Synchronized)
    }

    /// True when the event is saved locally but still awaits peer confirmation.
    #[must_use]
    pub const fn is_pending(self) -> bool {
        matches!(self, Self::SavedLocally)
    }
}

/// Volatile counters for outbound range connections on this journal handle.
///
/// The dialer samples Iroh's connection-wide UDP payload counters just
/// before closing each exchange that returned, including errors and clean
/// probes. This includes handshake and retransmission traffic on those
/// connections, not failed dials, aborted futures, teardown, IP/UDP headers,
/// relay overhead, inbound sessions or any separate content transport.
/// Counters saturate and restart from zero on reopen. They are diagnostics,
/// never confirmation of delivery.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JournalTraffic {
    /// Number of sampled connections.
    pub connections: u64,
    /// Outgoing bytes observed by the dialer's QUIC stack.
    pub sent_bytes: u64,
    /// Incoming bytes observed by the dialer's QUIC stack.
    pub received_bytes: u64,
}

impl JournalTraffic {
    /// Combined outgoing and incoming UDP payload bytes, saturating on overflow.
    #[must_use]
    pub const fn total_bytes(&self) -> u64 {
        self.sent_bytes.saturating_add(self.received_bytes)
    }

    /// True when no outbound range connections have been sampled yet.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.connections == 0
    }

    fn record(&mut self, sent: u64, received: u64) {
        self.connections = self.connections.saturating_add(1);
        self.sent_bytes = self.sent_bytes.saturating_add(sent);
        self.received_bytes = self.received_bytes.saturating_add(received);
    }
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

impl SyncReport {
    /// Combined sent and received event count, saturating on overflow.
    #[must_use]
    pub const fn total_events(&self) -> usize {
        self.sent.saturating_add(self.received)
    }

    /// True when no events were sent or received during this sync.
    #[must_use]
    pub const fn is_idle(&self) -> bool {
        self.sent == 0 && self.received == 0
    }

    /// True when the final session was clean and confirmed prior local saves.
    #[must_use]
    pub const fn is_confirmed(&self) -> bool {
        self.clean
    }
}

/// A caller-authorized replica selection for a single reconnect attempt.
/// Both destinations must be allowed to receive the entire journal.
#[derive(Clone, Debug)]
pub enum JournalRoute {
    /// Sync only with the server.
    Primary(EndpointAddr),
    /// Sync only with a direct replica.
    Peer(EndpointAddr),
    /// Try the server first on each reconnect. Only a dial timeout
    /// before a range exchange can select the fallback.
    PreferPrimary {
        /// Normal server endpoint.
        primary: EndpointAddr,
        /// Independent replica speaking the same range protocol.
        peer: EndpointAddr,
        /// Positive primary dial budget shorter than the normal dial timeout.
        dial_budget: std::time::Duration,
    },
}

/// Which replica a reconnect selected and what the range sessions did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoutedSyncReport {
    /// Selected identity. A zero session budget leaves this undialed.
    pub destination: EndpointId,
    /// True only if the initial primary dial expired.
    pub fell_back: bool,
    /// The existing range-session accounting for that replica.
    pub sync: SyncReport,
}

impl RoutedSyncReport {
    /// True when the routed replica completed a clean session.
    #[must_use]
    pub const fn is_confirmed(&self) -> bool {
        self.sync.clean
    }
}

/// The client's local journal: one [`LocalEvents`] store in an
/// app-private directory, plus the in-memory sync confirmations
/// described in the module docs.
#[derive(Debug)]
pub struct ClientJournal {
    events: Arc<Mutex<LocalEvents>>,
    /// Bumped by every save and every session start.
    clock: Mutex<Confirmations>,
    traffic: Mutex<JournalTraffic>,
    pub(crate) supervisor: Mutex<()>,
    exchange: Mutex<()>,
    /// The journal's directory, measured against `budget` before a save.
    dir: PathBuf,
    /// The storage budget in bytes, if the journal was opened with one.
    /// `None` means the journal does not second-guess the filesystem:
    /// a store refusal still propagates out of a save unchanged.
    budget: Option<u64>,
}

/// The bytes held by the files under `dir`, recursively.
///
/// The measurement is complete or it fails: a directory that cannot
/// be listed, an entry that cannot be inspected, or a file whose
/// metadata cannot be read is an error, never a skipped byte. A
/// partial count would understate usage and let a budgeted save
/// through that the budget should have refused, so the caller treats
/// any measurement failure as a refusal before writing.
fn dir_bytes(dir: &Path) -> Result<u64> {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let entries =
            std::fs::read_dir(&path).with_context(|| format!("cannot list {}", path.display()))?;
        for entry in entries {
            let entry =
                entry.with_context(|| format!("cannot inspect an entry of {}", path.display()))?;
            let file_type = entry
                .file_type()
                .with_context(|| format!("cannot inspect {}", entry.path().display()))?;
            // Symlinks are not journal contents: ignoring them avoids both
            // counting bytes outside the journal and traversing cycles.
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            } else {
                let metadata = entry.metadata().with_context(|| {
                    format!("cannot read metadata of {}", entry.path().display())
                })?;
                total = total.saturating_add(metadata.len());
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::{JournalTraffic, SyncReport, SyncState, dir_bytes};

    /// Oracle: direction-specific sums, saturating independently.
    #[test]
    fn test_traffic_counts_each_sample_without_wrapping() {
        let mut total = JournalTraffic::default();
        total.record(12, 5);
        total.record(7, 10);
        assert_eq!(
            (total.connections, total.sent_bytes, total.received_bytes),
            (2, 19, 15)
        );
        total.record(u64::MAX, 3);
        assert_eq!(total.sent_bytes, u64::MAX);
        assert_eq!(total.received_bytes, 18);
        total.record(1, u64::MAX);
        assert_eq!(total.received_bytes, u64::MAX);
    }

    #[cfg(unix)]
    #[test]
    fn storage_budget_ignores_symlinks_and_keeps_counting_nested_files() {
        use std::os::unix::fs::symlink;

        let journal = tempfile::tempdir().unwrap();
        let nested = journal.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        std::fs::write(nested.join("event"), b"ordinary event").unwrap();

        let external = tempfile::tempdir().unwrap();
        std::fs::write(external.path().join("large"), [0; 4096]).unwrap();
        symlink(external.path(), journal.path().join("outside")).unwrap();
        symlink(journal.path(), nested.join("ancestor")).unwrap();
        symlink(
            external.path().join("large"),
            journal.path().join("external-file"),
        )
        .unwrap();

        assert_eq!(
            dir_bytes(journal.path()).unwrap(),
            b"ordinary event".len() as u64
        );
    }

    #[test]
    fn storage_budget_measurement_fails_on_a_missing_directory() {
        let journal = tempfile::tempdir().unwrap();
        assert!(dir_bytes(&journal.path().join("missing")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn storage_budget_measurement_fails_on_an_unreadable_subtree() {
        use std::os::unix::fs::PermissionsExt;

        let journal = tempfile::tempdir().unwrap();
        let locked = journal.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::write(locked.join("event"), b"hidden event").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();

        // Portable seam: a privileged runner (root) can still list a
        // mode-000 directory, so the failure cannot be reproduced
        // there; skip the oracle instead of asserting a lie.
        if std::fs::read_dir(&locked).is_ok() {
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let measured = dir_bytes(journal.path());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            measured.is_err(),
            "an unreadable subtree measured as complete"
        );
    }

    #[test]
    fn sync_state_predicates() {
        assert!(SyncState::Synchronized.is_synchronized());
        assert!(!SyncState::Synchronized.is_pending());
        assert!(SyncState::SavedLocally.is_pending());
        assert!(!SyncState::SavedLocally.is_synchronized());
    }

    #[test]
    fn journal_traffic_total_bytes_and_empty() {
        let mut traffic = JournalTraffic::default();
        assert!(traffic.is_empty());
        assert_eq!(traffic.total_bytes(), 0);

        traffic.record(120, 80);
        assert!(!traffic.is_empty());
        assert_eq!(traffic.total_bytes(), 200);

        traffic.record(u64::MAX, 50);
        assert_eq!(traffic.total_bytes(), u64::MAX);
    }

    #[test]
    fn sync_report_totals_idle_and_confirmed() {
        let idle = SyncReport::default();
        assert_eq!(idle.total_events(), 0);
        assert!(idle.is_idle());
        assert!(!idle.is_confirmed());

        let clean = SyncReport {
            sessions: 2,
            sent: 3,
            received: 4,
            clean: true,
        };
        assert_eq!(clean.total_events(), 7);
        assert!(!clean.is_idle());
        assert!(clean.is_confirmed());
    }
}

#[derive(Debug, Default)]
struct Confirmations {
    /// A counter that orders saves against session starts.
    tick: u64,
    /// The tick each save in this process was written at.
    saved_at: HashMap<Hash, u64>,
    /// The start tick of the newest clean session, if any.
    clean_since: Option<u64>,
    /// Exclusive end of the local author's confirmed prefix per replica.
    /// Forgetting old destinations can only make more work look pending.
    by_peer: VecDeque<(EndpointId, SeqNum)>,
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
    /// journal directory holds at least `budget_bytes`, and refusing
    /// any single save whose projected post-save size would cross
    /// `budget_bytes` even while the directory is still below it.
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
            traffic: Mutex::new(JournalTraffic::default()),
            supervisor: Mutex::new(()),
            exchange: Mutex::new(()),
            dir: dir.to_path_buf(),
            budget,
        })
    }

    /// Read a consistent snapshot across all probe and reconnect attempts.
    /// See [`JournalTraffic`] for scope and exclusions.
    pub async fn traffic(&self) -> JournalTraffic {
        *self.traffic.lock().await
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
    /// journal directory already holds at least the budgeted bytes, or
    /// this save's projected post-save size would cross the budget.
    /// A budget measurement that cannot inspect every path also fails
    /// here, rather than acting on a partial count. Either way the
    /// refusal happens before anything is written, so the journal
    /// still holds every earlier event.
    pub async fn save(&self, media_type: &str, content: &[u8]) -> Result<Hash> {
        // The budget check and the publish share the events lock, so the
        // measurement a save acts on cannot go stale while another save
        // publishes: concurrent saves serialize here, and a save that
        // finds the budget exhausted is refused before anything is
        // written, exactly as a sequential save would be.
        let mut events = self.events.lock().await;
        if let Some(budget) = self.budget {
            let used = dir_bytes(&self.dir).with_context(|| {
                format!(
                    "cannot measure the journal storage in {}: the budget cannot be \
                     enforced, so the save was refused before writing, and the journal \
                     is unchanged",
                    self.dir.display()
                )
            })?;
            if used >= budget {
                bail!(
                    "the journal storage is full: {used} of {budget} budgeted bytes \
                     are already held by {}; the save was refused before writing, \
                     and the journal is unchanged",
                    self.dir.display()
                );
            }
            // The budget binds the post-save size, not just the bytes
            // already held: a save whose own event would carry the
            // journal across the budget is refused here, before
            // anything is written, exactly like a save that arrives
            // after the budget is exhausted (#23571). The projection
            // counts the signed event's encoded envelope plus the
            // content it names, never the content alone.
            let projected = events.publish_projected_bytes(media_type, content, &[])?;
            if used.saturating_add(projected) > budget {
                bail!(
                    "the journal storage is full: {used} of {budget} budgeted bytes \
                     are already held by {}; this save would add {projected} bytes \
                     and cross the budget, so the save was refused before writing, \
                     and the journal is unchanged",
                    self.dir.display()
                );
            }
        }
        let id = events.publish(media_type, content, &[])?.id;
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
        let authored = self.authored_since(0).await?;
        let mut pending = Vec::new();
        for id in authored {
            if self.state(id).await == SyncState::SavedLocally {
                pending.push(id);
            }
        }
        Ok(pending)
    }

    /// Local saves awaiting confirmation by this particular replica.
    /// A clean peer session does not clear the primary's pending list.
    /// Reopening or eviction from the last eight clean destinations
    /// forgets confirmations and reports all local events again.
    ///
    /// # Errors
    ///
    /// Fails if the store cannot be read.
    pub async fn unsynchronized_for(&self, destination: EndpointId) -> Result<Vec<Hash>> {
        let from = self
            .clock
            .lock()
            .await
            .by_peer
            .iter()
            .find(|(id, _)| *id == destination)
            .map_or(0, |(_, next)| *next);
        self.authored_since(from).await
    }

    async fn authored_since(&self, from: SeqNum) -> Result<Vec<Hash>> {
        let events = self.events.lock().await;
        let author = events.author();
        // The shared handle's read preserves the store's own error
        // the way `LocalEvents`' own read seam reports it.
        match events.shared_store().read(|store| {
            let result = (|| {
                let mut ids = Vec::new();
                if let Some(chain) = store.chain(&author)? {
                    for seq in from..chain.next_seq {
                        if let Some(event) = store.event(&author, seq)? {
                            ids.push(event.id);
                        }
                    }
                }
                Ok::<_, id_events::event_store::StoreError>(ids)
            })();
            Ok(result)
        }) {
            Ok(Ok(ids)) => Ok(ids),
            Ok(Err(error)) => Err(error.into()),
            Err(_poisoned) => bail!("the event store lock is poisoned"),
        }
    }

    async fn authored_end(&self) -> Result<SeqNum> {
        let events = self.events.lock().await;
        let author = events.author();
        match events.shared_store().read(|store| Ok(store.chain(&author))) {
            Ok(chain) => Ok(chain?.map_or(0, |chain| chain.next_seq)),
            Err(_poisoned) => bail!("the event store lock is poisoned"),
        }
    }

    /// Change sync destinations without changing journals or re-signing events.
    /// A reconnect stays on one destination once a connection is established.
    /// The next preferred reconnect tries the primary again.
    ///
    /// # Errors
    ///
    /// Rejects ambiguous routes and invalid dial budgets. Propagates explicit
    /// connection errors, refusals and session failures without replay elsewhere.
    pub async fn reconnect_via(
        &self,
        endpoint: &Endpoint,
        route: JournalRoute,
        gate: &PullGate,
        max_sessions: u32,
    ) -> Result<RoutedSyncReport> {
        let (target, first, fell_back) = match route {
            JournalRoute::Primary(addr) | JournalRoute::Peer(addr) => (addr, None, false),
            JournalRoute::PreferPrimary {
                primary,
                peer,
                dial_budget,
            } => {
                if primary.id == peer.id || dial_budget.is_zero() || dial_budget >= DIAL_TIMEOUT {
                    bail!(
                        "expected distinct replicas and a positive budget below the dial timeout"
                    );
                }
                if max_sessions == 0 {
                    (primary, None, false)
                } else {
                    if !gate.admits(&primary.id) {
                        bail!("pull policy refused primary");
                    }
                    match tokio::time::timeout(
                        dial_budget,
                        connect(endpoint, primary.clone(), ALPN),
                    )
                    .await
                    {
                        Ok(connection) => (primary, Some(connection?), false),
                        Err(_) => (peer, None, true),
                    }
                }
            }
        };
        let destination = target.id;
        let sync = self
            .reconnect_inner(endpoint, target, gate, max_sessions, first)
            .await?;
        Ok(RoutedSyncReport {
            destination,
            fell_back,
            sync,
        })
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
        self.reconnect_inner(endpoint, peer, gate, max_sessions, None)
            .await
    }

    pub(crate) async fn reconnect_inner(
        &self,
        endpoint: &Endpoint,
        peer: EndpointAddr,
        gate: &PullGate,
        max_sessions: u32,
        mut first: Option<iroh::endpoint::Connection>,
    ) -> Result<SyncReport> {
        let _exchange = self.exchange.lock().await;
        let mut report = SyncReport::default();
        while report.sessions < max_sessions {
            let start = {
                let mut clock = self.clock.lock().await;
                clock.tick += 1;
                clock.tick
            };
            // Capture before the exchange so concurrent appends stay pending.
            let through = self.authored_end().await?;
            let conn = match first.take() {
                Some(conn) => conn,
                None => connect(endpoint, peer.clone(), ALPN).await?,
            };
            // Hold only the shared event store's per-step lock during sync.
            // An editor can keep appending while a slow remote is replying.
            let mut store = self.events.lock().await.shared_store();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|d| u64::try_from(d.as_millis()).ok())
                .unwrap_or(0);
            let result = id_events::event_store::sync::sync_over_shared(
                &mut store,
                &conn,
                true,
                id_events::event_store::range::Params::default(),
                now,
                SESSION_DEADLINE,
                gate,
            )
            .await;
            let stats = conn.stats();
            conn.close(0_u32.into(), b"done");
            self.traffic
                .lock()
                .await
                .record(stats.udp_tx.bytes, stats.udp_rx.bytes);
            let outcome = result?;
            report.sessions += 1;
            report.sent += outcome.sent;
            report.received += outcome.received;
            if outcome.sent == 0 && outcome.received == 0 && outcome.learned.is_empty() {
                let mut clock = self.clock.lock().await;
                if clock.clean_since.is_none_or(|old| start > old) {
                    clock.clean_since = Some(start);
                }
                clock.by_peer.retain(|(id, _)| *id != peer.id);
                clock.by_peer.push_back((peer.id, through));
                if clock.by_peer.len() > 8 {
                    clock.by_peer.pop_front();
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
