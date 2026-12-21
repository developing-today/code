//! Range sync over the event store, on `/id-range-sync/1`.
//!
//! The ALPN is this protocol's alone (#179). Range sessions used to share `/id-sync/1`
//! with the `LogSync` handshake sessions in `id::log_sync`, whose first frame is a
//! `Request` - two different session shapes on one ALPN, so a peer opening with one
//! shape was misread by an acceptor expecting the other. The split is deliberate and
//! documented here rather than silent: `/id-sync/1` is the handshake session's, and a
//! range session also runs as a method of the handshake session (see
//! [`sync_on_streams`]), over the store-access seam ([`RangeStore`]) that lets
//! `log_sync`'s shared store lend one step at a time.
//! Both the dialer and the acceptor take the ALPN from [`ALPN`], so the two sides move
//! together; a peer running an older build does not serve `/id-range-sync/1`, its dial
//! fails, and `serve` retries on its next interval.
//!
//! The sync set is every stored event and every fork proof header, one key each: the author,
//! the sequence number, and the ID (see [`super::range`]). A session has four phases:
//!
//! 1. **Reconciliation.** Messages alternate as flights of frames until one side answers with
//!    only skips. The dialer opens the stream and sends the full range's fingerprint.
//! 2. **Data.** Each side knows the symmetric difference, so it knows what the peer lacks and
//!    what it holds that the peer lacks. Each side sends its events in key order: a count
//!    frame, then one frame per event. Both sides send at once. The one exception to key
//!    order is a note's policy events (`note.set_access`, #16789): they are sent before
//!    everything else, so a peer applying the delivered events in delivery order never
//!    folds a scoped note's revision under the default public policy, and a resumed
//!    session re-states a note's governing policy before any new revision of it.
//! 3. **Apply.** The receiver verifies each event, checks it was expected, and decides the
//!    events in batches, in one write transaction per batch, as the store's ingest does.
//! 4. **Completion.** Each side, once it has applied what it received, sends one completion
//!    frame (see [`APPLIED_FRAME`]), and ends the session only after reading the peer's.
//!    A side that has returned therefore knows the peer applied what it sent: closing the
//!    connection at that point cannot discard events the peer has received into its stream
//!    buffers but not yet decided. Without the frame, the side that finishes first can
//!    close while its last events are still in flight, and the peer's session dies with
//!    the connection — the intermittent replication loss #792's two-node test caught.
//!
//! K, T, the frame budget and the session budget are local. The frame budget only has to stay
//! under the frame cap. A session reads at most its session budget in reconciliation, and ends
//! with [`BudgetExceeded`] past it, before the store is written.
//!
//! Before it writes, each side checks the peer against its own [`PullGate`]. A refused peer gets no
//! event: the connection closes with an application code, and the peer's next read fails.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use id_store::event_rows::RowRead;
use iroh::endpoint::{Connection, RecvStream, SendStream};

use super::range::{
    self, Entry, Id, Key, Params, Party, all_skip, check_bounds, decode_frame, frames,
};
use super::{EventStore, Ingest, StoreError, corrupt, decode_stored, position_key};
use crate::pull_policy::{PullGate, PullRefused};
use id_store::chain::{self, Event};
use id_store::notes::NoteOp;
use id_store::store_traits::SharedEventStore;

/// The shared handle over this crate's [`EventStore`](super::EventStore):
/// the pin the facade's `store_traits` alias names, owned here since
/// step 2b so the range sessions below can implement over it.
type Shared = SharedEventStore<super::EventStore>;

/// The protocol ID. The wire version only; K and T are not in it. Distinct from
/// `log_sync`'s `/id-sync/1` since #179 (see the module docs): the two session shapes
/// no longer share an ALPN.
pub const ALPN: &[u8] = b"/id-range-sync/1";

/// The most messages one side writes in reconciliation before it gives up.
const MAX_FLIGHTS: u32 = 10_000;

/// Events the receiver decides in one write transaction.
const BATCH_EVENTS: usize = 256;

/// Encoded bytes the receiver decides in one write transaction. A batch fills on
/// whichever bound it reaches first, this or [`BATCH_EVENTS`]: one frame may carry
/// up to [`range::FRAME_CAP`] bytes, so a count-only bound could buffer 256 maximum
/// frames into a single transaction. The frame budget is the unit the rest of the
/// module already reasons in, so a batch holds at most about one frame budget of
/// payload. A single event larger than this bound is decided alone: it is never
/// split, and its size alone is never an error.
const BATCH_BYTES: usize = range::DEFAULT_FRAME_BUDGET;

/// Bytes in a position key: the author, then the sequence number.
const POSITION_LEN: usize = 40;

/// The application close code when the pull policy refuses the peer. [`Cut`] closes with 1.
const CLOSE_PULL_REFUSED: u32 = 2;

/// The payload of the completion frame (phase 4): a side writes it once it has applied
/// everything it received, and reads the peer's before ending the session.
const APPLIED_FRAME: &[u8] = b"applied";

/// A range session read past its session budget during reconciliation.
///
/// It is raised before the frame that would pass the budget is buffered, so `read` never exceeds
/// `budget`. The store is untouched: reconciliation writes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the range session would read past its {budget}-byte budget ({read} bytes read so far)")]
pub struct BudgetExceeded {
    /// The session's budget, from [`Params::session_budget`].
    pub budget: usize,
    /// Bytes the session had read when it refused the frame.
    pub read: usize,
}

/// What one session did on this side.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Messages this side wrote in reconciliation.
    pub flights: u32,
    /// Bytes this side wrote in reconciliation, with each frame's length prefix.
    pub control_bytes: usize,
    /// Bytes this side wrote in the data phase, with each frame's length prefix.
    pub data_bytes: usize,
    /// Events this side sent.
    pub sent: usize,
    /// Events this side received.
    pub received: usize,
    /// Received events that were stored and applied.
    pub accepted: usize,
    /// Received events the store already held.
    pub duplicates: usize,
    /// Received events held for a dependency.
    pub waiting: usize,
    /// Received events refused.
    pub refused: usize,
    /// Forks that received events revealed.
    pub forks: usize,
    /// Received events that were stored but voided: they count as present, but do not
    /// apply. Counted separately from the accepted count, mirroring the log sync tally.
    pub voided: usize,
    /// The symmetric difference, as this side learned it.
    pub learned: HashSet<Id>,
}

/// How a receiver's batches were decided.
#[derive(Debug, Default)]
struct Tally {
    accepted: usize,
    duplicates: usize,
    waiting: usize,
    refused: usize,
    forks: usize,
    voided: usize,
}

impl Tally {
    fn add(&mut self, outcome: &Ingest) {
        match outcome {
            Ingest::Accepted { .. } => self.accepted += 1,
            Ingest::Duplicate { .. } => self.duplicates += 1,
            Ingest::Fork { .. } => self.forks += 1,
            Ingest::Waiting { .. } => self.waiting += 1,
            Ingest::Refused(_) => self.refused += 1,
            Ingest::Voided { .. } => self.voided += 1,
        }
    }
}

/// The events one side has committed, shared between the two sides of a loopback session so
/// a cut can wait for a commit instead of guessing from a record count. Test plumbing only:
/// production sessions ([`sync_over`]) never create one.
#[derive(Clone, Debug)]
pub(crate) struct CommitSignal {
    count: Arc<AtomicUsize>,
    pause_after: Option<usize>,
    cut_complete: Arc<AtomicBool>,
    cut_notified: Arc<tokio::sync::Notify>,
}

impl Default for CommitSignal {
    fn default() -> Self {
        Self {
            count: Arc::new(AtomicUsize::new(0)),
            pause_after: None,
            cut_complete: Arc::new(AtomicBool::new(false)),
            cut_notified: Arc::new(tokio::sync::Notify::new()),
        }
    }
}

impl CommitSignal {
    /// Test signal that pauses the receiver after the first matching committed batch until the sender cuts.
    fn pause_after(committed: usize) -> Self {
        Self {
            pause_after: Some(committed),
            ..Self::default()
        }
    }

    /// Records that `events` more events were committed, in one batch.
    fn note(&self, events: usize) {
        self.count.fetch_add(events, Ordering::SeqCst);
    }

    /// How many events have been committed so far.
    fn committed(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }

    /// Hold a test receiver at its first qualifying page until the concurrent sender cuts the connection.
    async fn wait_for_cut(&self) -> Result<()> {
        if !self
            .pause_after
            .is_some_and(|count| self.committed() >= count)
        {
            return Ok(());
        }
        if !self.cut_complete.load(Ordering::SeqCst) {
            self.cut_notified.notified().await;
        }
        bail!("test cut after committed batch");
    }

    fn complete_cut(&self) {
        self.cut_complete.store(true, Ordering::SeqCst);
        self.cut_notified.notify_one();
    }
}

/// Where to cut the connection, for the interruption test. The cut closes the connection.
///
/// Some variants are not constructed by any current test: they are the rest of the
/// interruption toolkit, kept for the next test that needs a flight- or record-counted
/// cut. (Until the commit-waiting variant landed, the derived `PartialEq` was what kept
/// them from reading as dead.)
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) enum Cut {
    /// No cut.
    Never,
    /// Close before this side writes message `n + 1`.
    AfterFlights(u32),
    /// Close before this side writes event `n + 1`.
    AfterRecords(usize),
    /// Close before this side writes event `records + 1`, but only once the peer has
    /// committed `committed` events, as reported through `signal`.
    ///
    /// Closing a connection discards the stream data the peer has not read yet, so a cut
    /// counted in records alone can land before the peer has read a whole batch: under
    /// load the batch then never commits, and the interruption test sees 0 committed
    /// events instead of one batch. Waiting for the commit makes the cut deterministic.
    /// The wait is capped (see `wait_for_commit`): if the commit never comes, the cut
    /// happens anyway and the test's assertions report the state the peer reached.
    AfterRecordsWhenCommitted {
        /// Events to write before the cut, as in [`Cut::AfterRecords`].
        records: usize,
        /// The commits the peer reports as it flushes each batch.
        signal: CommitSignal,
        /// How many committed events to wait for before cutting.
        committed: usize,
    },
}

/// Runs one range session over an open connection. The dialer opens the stream and passes
/// `initiator = true`. `now_ms` is the clock the store's waiting rules use. `deadline` bounds
/// the whole session, from opening the stream to the last event, as LogSync's does.
///
/// # Errors
///
/// Returns an error if the peer breaks the protocol, a frame is malformed or too large, an
/// event fails verification, the session does not end within the flight limit or within
/// `deadline`, the connection fails, or `gate` refuses the peer, with [`PullRefused`].
pub async fn sync_over(
    store: &mut EventStore,
    conn: &Connection,
    initiator: bool,
    params: Params,
    now_ms: u64,
    deadline: Duration,
    gate: &PullGate,
) -> Result<Outcome> {
    match tokio::time::timeout(
        deadline,
        run(
            store,
            conn,
            initiator,
            params,
            now_ms,
            Cut::Never,
            gate,
            None,
            BATCH_BYTES,
        ),
    )
    .await
    {
        Ok(result) => result,
        Err(_elapsed) => bail!("the range session did not finish within {deadline:?}"),
    }
}

/// Runs one range-sync session over `conn` against a shared store:
/// [`sync_over`] with the store behind the shared handle. The session
/// takes the handle's lock per step ([`RangeStore`] for [`Shared`]),
/// never for the session's whole life, so other users of the store —
/// the node's own writes, the relay gate's frontier reads — are not
/// blocked behind a network wait. This is the entry `LocalEvents`
/// uses since it began holding the store through the handle (#5534).
pub async fn sync_over_shared(
    store: &mut Shared,
    conn: &Connection,
    initiator: bool,
    params: Params,
    now_ms: u64,
    deadline: Duration,
    gate: &PullGate,
) -> Result<Outcome> {
    sync_over_shared_inner(
        store,
        conn,
        initiator,
        params,
        now_ms,
        deadline,
        gate,
        Cut::Never,
        None,
    )
    .await
}

/// Test support for interrupting the acceptor after it commits a received event,
/// but before it sends its first offered event or the completion frame.
pub(crate) async fn sync_over_shared_with_commit_cut(
    store: &mut Shared,
    conn: &Connection,
    params: Params,
    now_ms: u64,
    deadline: Duration,
    gate: &PullGate,
) -> Result<Outcome> {
    let signal = CommitSignal::pause_after(1);
    sync_over_shared_inner(
        store,
        conn,
        false,
        params,
        now_ms,
        deadline,
        gate,
        Cut::AfterRecordsWhenCommitted {
            records: 0,
            signal: signal.clone(),
            committed: 1,
        },
        Some(signal),
    )
    .await
}

async fn sync_over_shared_inner(
    store: &mut Shared,
    conn: &Connection,
    initiator: bool,
    params: Params,
    now_ms: u64,
    deadline: Duration,
    gate: &PullGate,
    cut: Cut,
    commits: Option<CommitSignal>,
) -> Result<Outcome> {
    match tokio::time::timeout(
        deadline,
        run(
            store,
            conn,
            initiator,
            params,
            now_ms,
            cut,
            gate,
            commits,
            BATCH_BYTES,
        ),
    )
    .await
    {
        Ok(result) => result,
        Err(_elapsed) => bail!("the range session did not finish within {deadline:?}"),
    }
}

/// The store access one range session needs, one step at a time.
///
/// A session touches its store in short steps — the sync set once at the start, one
/// event's bytes per offer, one ingest batch per flush — and never needs the store
/// across an await: [`run_session`] guards the store with a `Mutex` it locks per step.
/// That is the seam that lets a session run over [`Shared`] (#179): its
/// implementation takes the shared `RwLock` per step, read for the queries and write
/// for one batch, instead of holding a write guard for the session's whole life, which
/// would block every other user of the store behind a network wait.
/// The store seam one range session runs over. `pub` since step 2b:
/// the facade's `log_sync` drives sessions through
/// [`sync_on_streams`] over this trait, as it did when both lived in
/// one crate.
pub trait RangeStore {
    /// The sync set, as [`EventStore::sync_entries`].
    fn sync_entries(&self) -> Result<Vec<(Key, Id)>>;

    /// The bytes of one event, as [`EventStore::sync_bytes`].
    fn sync_bytes(&self, id: &Id) -> Result<Option<Vec<u8>>>;

    /// The stored body of one event, as [`EventStore::stored_body`].
    fn sync_body(&self, id: &Id) -> Result<Option<Vec<u8>>>;

    /// Decides one batch with bodies in one write transaction, as
    /// [`EventStore::ingest_events_with_bodies`].
    fn ingest_with_bodies(
        &mut self,
        events: Vec<(Event, Option<Vec<u8>>)>,
        now_ms: u64,
    ) -> Result<Vec<Ingest>>;
}

impl RangeStore for EventStore {
    fn sync_entries(&self) -> Result<Vec<(Key, Id)>> {
        Ok(EventStore::sync_entries(self)?)
    }

    fn sync_bytes(&self, id: &Id) -> Result<Option<Vec<u8>>> {
        Ok(EventStore::sync_bytes(self, id)?)
    }

    fn sync_body(&self, id: &Id) -> Result<Option<Vec<u8>>> {
        Ok(EventStore::stored_body(
            self,
            &p2panda_core::Hash::from_bytes(*id),
        )?)
    }

    fn ingest_with_bodies(
        &mut self,
        events: Vec<(Event, Option<Vec<u8>>)>,
        now_ms: u64,
    ) -> Result<Vec<Ingest>> {
        Ok(EventStore::ingest_events_with_bodies(self, events, now_ms)?)
    }
}

impl RangeStore for Shared {
    fn sync_entries(&self) -> Result<Vec<(Key, Id)>> {
        Ok(self.range_entries()?)
    }

    fn sync_bytes(&self, id: &Id) -> Result<Option<Vec<u8>>> {
        Ok(self.range_bytes(id)?)
    }

    fn sync_body(&self, id: &Id) -> Result<Option<Vec<u8>>> {
        Ok(self.range_body(id)?)
    }

    fn ingest_with_bodies(
        &mut self,
        events: Vec<(Event, Option<Vec<u8>>)>,
        now_ms: u64,
    ) -> Result<Vec<Ingest>> {
        Ok(self.range_ingest_with_bodies(events, now_ms)?)
    }
}

/// Runs one range session on an already-open stream pair, as a method agreed under
/// `log_sync`'s `Request`/`Answer` handshake (#179). The caller owns the handshake, the
/// pull-gate check and the deadline: the responder's gate already decided in
/// `log_sync::answer`, exactly as for a `Log` session, and the caller's deadline bounds
/// this call. The sync set is the store's whole set, as in [`sync_over`]: range sync
/// has no topic subset.
pub async fn sync_on_streams<S: RangeStore>(
    store: &mut S,
    send: &mut SendStream,
    recv: &mut RecvStream,
    initiator: bool,
    params: Params,
    now_ms: u64,
) -> Result<Outcome> {
    run_session(
        store,
        send,
        recv,
        initiator,
        params,
        now_ms,
        Cut::Never,
        None,
        None,
        BATCH_BYTES,
    )
    .await
}

impl<B: super::EventStoreStorage> EventStore<B> {
    /// The sync set, sorted by key: each stored event, and each fork proof header, once.
    ///
    /// Compacted events are not advertised (#13401): a compacted event is
    /// present — its `hashes` row stays — but its bytes are reclaimed, and
    /// the advertisement is exactly the set whose bytes [`EventStore::sync_bytes`]
    /// can serve. An offer the sender cannot serve aborts the session, so
    /// advertising a compacted ID would break sync with any peer that lacks
    /// the event. A peer that holds the event anyway still offers it here,
    /// and ingest answers Duplicate from the `hashes` row.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub(crate) fn sync_entries(&self) -> Result<Vec<(Key, Id)>, StoreError> {
        self.db.with_read(|rows| {
            let compacted: HashSet<Vec<u8>> = super::compaction::load_residue_rows(rows)?
                .iter()
                .map(|item| position_key(&item.author, item.seq).to_vec())
                .collect();
            let mut entries: Vec<(Key, Id)> = Vec::new();
            for (id_bytes, position) in rows.scan_all("hashes")? {
                if compacted.contains(&position) {
                    continue;
                }
                let id = id_of(&id_bytes)?;
                entries.push((sync_key(&position, &id)?, id));
            }
            for (_id, bytes) in rows.scan_all("proof_headers")? {
                let header = decode_stored(&bytes)?;
                let author = *header.header.verifying_key.as_bytes();
                let position = position_key(&author, header.header.seq_num);
                let id = *header.id.as_bytes();
                entries.push((sync_key(&position, &id)?, id));
            }
            entries.sort_unstable_by_key(|e| e.0);
            entries.dedup_by(|a, b| a.0 == b.0);
            Ok(entries)
        })
    }

    /// The encoded bytes of the event with this ID, if the store holds it as a stored event or as
    /// a fork proof header, whichever proof names it now.
    ///
    /// # Errors
    ///
    /// Returns a redb error if the read fails, or [`StoreError::Corrupt`].
    pub(crate) fn sync_bytes(&self, id: &Id) -> Result<Option<Vec<u8>>, StoreError> {
        self.db.with_read(|rows| {
            if let Some(position) = rows.get("hashes", id)? {
                return rows.get("events", &position);
            }
            rows.get("proof_headers", id)
        })
    }
}

fn id_of(bytes: &[u8]) -> Result<Id, StoreError> {
    bytes
        .try_into()
        .map_err(|_err| corrupt("an event ID is not 32 bytes"))
}

/// The sync key of an event: its position (author and sequence number), then its ID.
fn sync_key(position: &[u8], id: &Id) -> Result<Key, StoreError> {
    if position.len() != POSITION_LEN {
        return Err(corrupt("a position key has the wrong length"));
    }
    let mut key = [0u8; range::KEY_LEN];
    key[..POSITION_LEN].copy_from_slice(position);
    key[POSITION_LEN..].copy_from_slice(id);
    Ok(key)
}

/// One data-phase record: the event's bytes, then its body when the sender holds one.
/// The event length prefixes the record, so the body is the rest; an absent body is an
/// empty rest. The header commits to the body by hash and size, and the receiver checks
/// the body against that commitment before storing it, so a body can never be attached
/// to the wrong event.
///
/// An empty rest cannot hide a present empty body (#14907): a header whose payload size
/// is 0 carries no payload hash on the wire (p2panda's header encoding writes the hash
/// only for a non-zero size, and its decoder reads it back as `None`), so no header can
/// commit to an empty body, and the store refuses one at ingest. A stored body is never
/// empty, and "no body" is the only thing an empty rest can mean.
fn encode_record(event: &[u8], body: Option<&[u8]>) -> Result<Vec<u8>> {
    let mut record = Vec::with_capacity(4 + event.len() + body.map_or(0, <[u8]>::len));
    record.extend_from_slice(&u32::try_from(event.len())?.to_be_bytes());
    record.extend_from_slice(event);
    if let Some(body) = body {
        record.extend_from_slice(body);
    }
    Ok(record)
}

/// Splits one data-phase record into the event's bytes and the body it carried, if any.
fn decode_record(record: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let len: [u8; 4] = record
        .get(..4)
        .context("a record is shorter than its length prefix")?
        .try_into()?;
    let len = u32::from_be_bytes(len) as usize;
    let event = record
        .get(4..4 + len)
        .context("a record names more event bytes than it holds")?
        .to_vec();
    let body = &record[4 + len..];
    Ok((
        event,
        if body.is_empty() {
            None
        } else {
            Some(body.to_vec())
        },
    ))
}

async fn write_frame(send: &mut SendStream, payload: &[u8]) -> Result<usize> {
    ensure!(
        payload.len() <= range::FRAME_CAP,
        "frame of {} bytes is over the cap",
        payload.len()
    );
    let len = u32::try_from(payload.len())?;
    send.write_all(&len.to_be_bytes()).await?;
    send.write_all(payload).await?;
    Ok(4 + payload.len())
}

async fn read_frame(recv: &mut RecvStream) -> Result<Vec<u8>> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    ensure!(len <= range::FRAME_CAP, "frame announces {len} bytes");
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf).await?;
    Ok(buf)
}

/// Waits until `signal` reports at least `committed` events, capped at 30 s. The cap keeps
/// a peer that never commits from hanging the session: the cut then happens anyway, and
/// the caller's assertions report the state the peer actually reached.
async fn wait_for_commit(signal: &CommitSignal, committed: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while signal.committed() < committed {
        if tokio::time::Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Writes one message as frames, or closes the connection if the cut is due. Session messages are
/// non-empty: the initiator starts with `full_range`, and each non-empty incoming message produces
/// at least one reply entry; `read_flight` rejects an empty incoming message before that point.
async fn write_flight(
    send: &mut SendStream,
    conn: Option<&Connection>,
    out: &mut Outcome,
    msg: &[Entry],
    params: Params,
    cut: &Cut,
) -> Result<()> {
    if matches!(cut, Cut::AfterFlights(flights) if *flights == out.flights) {
        if let Some(conn) = conn {
            conn.close(1u32.into(), b"cut");
        }
        bail!("cut before flight {}", out.flights + 1);
    }
    for frame in frames(msg, params.frame_budget())? {
        out.control_bytes += write_frame(send, &frame).await?;
    }
    out.flights += 1;
    Ok(())
}

/// The bytes one session has read in reconciliation, against its budget.
#[derive(Debug)]
struct ReadBudget {
    budget: usize,
    read: usize,
}

impl ReadBudget {
    /// Charges `cost` bytes. A charge that would pass the budget is refused, and nothing is
    /// charged.
    fn charge(&mut self, cost: usize) -> Result<(), BudgetExceeded> {
        let total = self.read.saturating_add(cost);
        if total > self.budget {
            return Err(BudgetExceeded {
                budget: self.budget,
                read: self.read,
            });
        }
        self.read = total;
        Ok(())
    }
}

/// Reads one frame of a flight. Its wire bytes are charged before its body is buffered, and its
/// entries before it is decoded, so a frame that would pass the budget is refused unbuffered.
async fn read_flight_frame(
    recv: &mut RecvStream,
    budget: &mut ReadBudget,
) -> Result<(bool, Vec<Entry>)> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await?;
    let len = u32::from_be_bytes(len) as usize;
    ensure!(len <= range::FRAME_CAP, "frame announces {len} bytes");
    budget.charge(4 + len)?;
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf).await?;
    let entries = range::frame_entry_count(&buf)?;
    budget.charge(entries.saturating_mul(range::ENTRY_CHARGE))?;
    decode_frame(&buf)
}

/// Reads frames until one without the `more` flag, and returns the message's entries. The
/// flight is held whole, so the session's budget bounds it.
async fn read_flight(recv: &mut RecvStream, budget: &mut ReadBudget) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    loop {
        let (more, mut part) = read_flight_frame(recv, budget).await?;
        entries.append(&mut part);
        if !more {
            break;
        }
    }
    ensure!(!entries.is_empty(), "peer sent an empty flight");
    check_bounds(&entries)?;
    Ok(entries)
}

/// Locks the store for one step. The lock is never held across an await.
fn lock<'a, 'b, S: RangeStore>(store: &'a Mutex<&'b mut S>) -> Result<MutexGuard<'a, &'b mut S>> {
    store
        .lock()
        .map_err(|_err| anyhow!("the event store lock is poisoned"))
}

/// Decides one batch in one write transaction, and tallies each outcome. A fork is an outcome
/// like any other: it is recorded, and the events after it in the batch are still decided. Only
/// an error from the store ends the batch, and then nothing in it commits.
fn apply_batch<S: RangeStore>(
    store: &mut S,
    events: Vec<(Event, Option<Vec<u8>>)>,
    now_ms: u64,
    tally: &mut Tally,
) -> Result<()> {
    for outcome in store.ingest_with_bodies(events, now_ms)? {
        tally.add(&outcome);
    }
    Ok(())
}

/// The order one session delivers its offers in (#16789, design #16717 §4).
///
/// Key order is author-major, so a note's `note.set_access` policy events can sit
/// behind that note's revisions in the log — another author's revisions, or the same
/// author's later chain positions — and a peer syncing the range would receive and
/// fold the revisions first, reading a scoped note as public until the policy
/// arrived. The offers are therefore stably re-partitioned: every note policy event
/// before everything else, each class keeping its key order. A policy event for a
/// note then lands in the same or an earlier receiver batch than the first revision
/// of that note, in both directions (both sides run this session code), and a
/// resumed session whose peer already holds revisions but not their policy
/// re-states the policy ahead of any new revision, because the policy events it
/// lacks are offers like any other.
///
/// The reorder is safe for the receiver: ingest is arrival-order independent, so a
/// policy event delivered ahead of its own chain predecessors waits in the waiting
/// pool and is released when they land, in the same batch flow. What the order
/// changes is only what a delivered prefix can contain — never a revision whose
/// governing policy has not been delivered.
///
/// # Errors
///
/// Returns an error if an offered event's bytes cannot be read from the store.
fn delivery_order<S: RangeStore>(store: &S, offers: Vec<Id>) -> Result<Vec<Id>> {
    let mut policy: Vec<Id> = Vec::new();
    let mut rest: Vec<Id> = Vec::new();
    for id in offers {
        if is_note_policy_event(store, &id)? {
            policy.push(id);
        } else {
            rest.push(id);
        }
    }
    policy.extend(rest);
    Ok(policy)
}

/// Whether the stored event names a note operation that sets an access policy: a
/// `note.set_access` event, the events design #16717 puts in the log so a note's
/// policy replicates with the note. An event whose bytes are gone or do not decode
/// is not one — ingest refuses it on the far side either way, so its place in the
/// order does not matter.
fn is_note_policy_event<S: RangeStore>(store: &S, id: &Id) -> Result<bool> {
    let Some(bytes) = store.sync_bytes(id)? else {
        return Ok(false);
    };
    let Ok(event) = chain::decode(&bytes) else {
        return Ok(false);
    };
    Ok(matches!(
        event.header.extensions.note,
        Some(NoteOp::SetAccess { .. })
    ))
}

async fn run<S: RangeStore>(
    store: &mut S,
    conn: &Connection,
    initiator: bool,
    params: Params,
    now_ms: u64,
    cut: Cut,
    gate: &PullGate,
    commits: Option<CommitSignal>,
    batch_bytes: usize,
) -> Result<Outcome> {
    let (mut send, mut recv) = if initiator {
        conn.open_bi().await?
    } else {
        conn.accept_bi().await?
    };
    // The pull policy decides before a byte is written, so a refused peer gets no event.
    if !gate.admits(&conn.remote_id()) {
        conn.close(CLOSE_PULL_REFUSED.into(), b"pull refused");
        return Err(PullRefused(gate.world().to_owned()).into());
    }
    run_session(
        store,
        &mut send,
        &mut recv,
        initiator,
        params,
        now_ms,
        cut,
        Some(conn),
        commits,
        batch_bytes,
    )
    .await
}

/// One range session on an open stream pair. `conn` is the session's connection when
/// the caller has one (the cut closes it); a session running under `log_sync`'s
/// handshake passes `None` — its cuts are `Cut::Never`, so only the close is skipped,
/// and dropping the stream ends that side anyway.
async fn run_session<S: RangeStore>(
    store: &mut S,
    send: &mut SendStream,
    recv: &mut RecvStream,
    initiator: bool,
    params: Params,
    now_ms: u64,
    cut: Cut,
    conn: Option<&Connection>,
    commits: Option<CommitSignal>,
    batch_bytes: usize,
) -> Result<Outcome> {
    let mut out = Outcome::default();
    let party = Party::new(store.sync_entries()?)?;
    let mut budget = ReadBudget {
        budget: params.session_budget(),
        read: 0,
    };

    // 1. Reconciliation. The same loop as S7's session, with each message as frames.
    let mut learned: Vec<Id> = Vec::new();
    if initiator {
        write_flight(send, conn, &mut out, &[party.full_range()], params, &cut).await?;
    }
    loop {
        let incoming = read_flight(recv, &mut budget).await?;
        if all_skip(&incoming) {
            break;
        }
        let reply = party.respond(&incoming, params, &mut learned);
        let last = all_skip(&reply);
        write_flight(send, conn, &mut out, &reply, params, &cut).await?;
        if last {
            break;
        }
        ensure!(
            out.flights < MAX_FLIGHTS,
            "reconciliation did not terminate"
        );
    }

    // 2. Data. Both sides hold the same symmetric difference.
    let learned: HashSet<Id> = learned.into_iter().collect();
    let mine: HashSet<Id> = party.ids().iter().copied().collect();
    let mut need: HashSet<Id> = learned
        .iter()
        .filter(|id| !mine.contains(*id))
        .copied()
        .collect();
    let offers: Vec<Id> = party
        .ids()
        .iter()
        .filter(|id| learned.contains(*id))
        .copied()
        .collect();
    let offers = delivery_order(store, offers)?;
    out.learned = learned;
    let store = Mutex::new(store);

    // The record cut, resolved once: how many events to write before closing, and the
    // commit to wait for first, if the cut is one that waits.
    let cut_records: Option<(usize, Option<(CommitSignal, usize)>)> = match &cut {
        Cut::AfterRecords(records) => Some((*records, None)),
        Cut::AfterRecordsWhenCommitted {
            records,
            signal,
            committed,
        } => Some((*records, Some((signal.clone(), *committed)))),
        Cut::Never | Cut::AfterFlights(_) => None,
    };

    // The completion handshake (phase 4): the receiving half signals once it has
    // applied what it received; only then does the sending half write its completion
    // frame, and the receiving half ends the session only after reading the peer's.
    // `notify_one` stores its permit, so a signal sent before the sending half waits
    // is not lost.
    let applied = tokio::sync::Notify::new();

    let sending = async {
        let count = u32::try_from(offers.len())?;
        let mut bytes = write_frame(&mut *send, &count.to_be_bytes()).await?;
        for (sent, id) in offers.iter().enumerate() {
            if let Some((records, wait)) = &cut_records {
                if sent == *records {
                    if let Some((signal, committed)) = wait {
                        wait_for_commit(signal, *committed).await;
                    }
                    if let Some(conn) = conn {
                        conn.close(1u32.into(), b"cut");
                    }
                    if let Some((signal, _)) = wait {
                        signal.complete_cut();
                    }
                    bail!("cut before event {}", sent + 1);
                }
            }
            let (record, body) = {
                let guard = lock(&store)?;
                let record = guard
                    .sync_bytes(id)?
                    .context("an offered event is no longer stored")?;
                let body = guard.sync_body(id)?;
                (record, body)
            };
            bytes += write_frame(&mut *send, &encode_record(&record, body.as_deref())?).await?;
        }
        applied.notified().await;
        bytes += write_frame(&mut *send, APPLIED_FRAME).await?;
        send.finish()?;
        anyhow::Ok(bytes)
    };

    let receiving = async {
        let received = receive_data(recv, &store, &mut need, now_ms, &commits, batch_bytes).await;
        // Signal on every exit, error included: the sending half waits for this
        // signal before it can finish, and a failed receive must not hold the
        // session open until its deadline.
        applied.notify_one();
        let (count, tally) = received?;
        // Applied: this side's completion frame is now released; wait for the
        // peer's — the session ends only once the peer has applied what this
        // side sent.
        let completion = read_frame(&mut *recv).await?;
        ensure!(
            completion == APPLIED_FRAME,
            "the peer ended its data phase without a completion frame"
        );
        anyhow::Ok((count, tally))
    };

    let (sent_bytes, received) = tokio::join!(sending, receiving);
    out.data_bytes = sent_bytes?;
    out.sent = offers.len();
    let (count, tally) = received?;
    out.received = count;
    out.accepted = tally.accepted;
    out.duplicates = tally.duplicates;
    out.waiting = tally.waiting;
    out.refused = tally.refused;
    out.forks = tally.forks;
    out.voided = tally.voided;
    Ok(out)
}

/// The receiving half of the data phase: reads the peer's count frame and that many
/// event frames, deciding each batch as it fills, and returns how many events arrived
/// and how they were decided. The caller owns the completion handshake (phase 4).
async fn receive_data<S: RangeStore>(
    recv: &mut RecvStream,
    store: &Mutex<&mut S>,
    need: &mut HashSet<Id>,
    now_ms: u64,
    commits: &Option<CommitSignal>,
    batch_bytes: usize,
) -> Result<(usize, Tally)> {
    let count_frame = read_frame(recv).await?;
    let count: [u8; 4] = count_frame
        .as_slice()
        .try_into()
        .map_err(|_err| anyhow!("count frame is not 4 bytes"))?;
    let count = u32::from_be_bytes(count) as usize;
    ensure!(
        count == need.len(),
        "peer offers {count} events, and {} are missing here",
        need.len()
    );
    let mut pending: Vec<(Event, Option<Vec<u8>>)> = Vec::with_capacity(BATCH_EVENTS);
    let mut pending_bytes: usize = 0;
    let mut tally = Tally::default();
    for _ in 0..count {
        let record = read_frame(recv).await?;
        let record_len = record.len();
        let (event_bytes, body) = decode_record(&record)?;
        let event = chain::decode(&event_bytes)?;
        if let Some(body) = &body {
            ensure!(
                event.header.payload_hash == Some(p2panda_core::Hash::digest(body))
                    && u32::try_from(body.len()).is_ok_and(|len| len == event.header.payload_size),
                "a synced body is not the one the header commits to, by hash and size"
            );
        }
        ensure!(
            need.remove(event.id.as_bytes()),
            "an event arrived that was not expected, or arrived twice"
        );
        // A batch is bounded by bytes as well as by count: flush before this
        // event if it would carry the batch past the byte bound. An empty batch
        // always takes the event, so one larger than the bound forms a batch of
        // its own rather than being refused.
        if !pending.is_empty() && pending_bytes + record_len > batch_bytes {
            flush(store, &mut pending, now_ms, &mut tally, commits).await?;
            pending_bytes = 0;
        }
        pending.push((event, body));
        pending_bytes += record_len;
        if pending.len() == BATCH_EVENTS {
            flush(store, &mut pending, now_ms, &mut tally, commits).await?;
            pending_bytes = 0;
        }
    }
    flush(store, &mut pending, now_ms, &mut tally, commits).await?;
    Ok((count, tally))
}

async fn flush<S: RangeStore>(
    store: &Mutex<&mut S>,
    pending: &mut Vec<(Event, Option<Vec<u8>>)>,
    now_ms: u64,
    tally: &mut Tally,
    commits: &Option<CommitSignal>,
) -> Result<()> {
    if pending.is_empty() {
        return Ok(());
    }
    let events = std::mem::take(pending);
    let committed = events.len();
    {
        let mut guard = lock(store)?;
        apply_batch(&mut **guard, events, now_ms, tally)?;
    }
    // Only a batch that committed is reported: an error above ends the batch, and
    // nothing in it commits. The test-only signal can hold this receiver here so the
    // concurrent sender closes the session before another batch is read.
    if let Some(signal) = commits {
        signal.note(committed);
        signal.wait_for_cut().await?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::event_store::DEVICE_OPS;
    use crate::groups::event::encode as encode_group_event;
    use crate::groups::{Body as GroupBody, DeviceOp, Event as GroupEvent, Role as GroupRole};
    use crate::pull_policy::{PullPolicy, PullRefused, testing};
    use id_core::waiting::{AuthorKey, WaitingLimits};
    use id_store::chain::ChainExt;
    use id_store::documents::DocumentRef;
    use id_store::notes::{
        AppliedNote, CREATE_KIND, NoteAccess, NoteGrant, NotePrincipal, NoteRole, REVISE_KIND,
        SET_ACCESS_KIND, fold_notes,
    };
    use p2panda_core::{Hash, SigningKey};
    use redb::{ReadableDatabase, ReadableTable};
    use std::sync::Arc;

    use iroh::endpoint::{Endpoint, presets};
    use iroh::{EndpointAddr, RelayMode, TransportAddr};
    use iroh_base::SecretKey;
    use std::net::Ipv4Addr;

    const NOW: u64 = 1_000_000_000;
    /// An endpoint on localhost, with no relay and no address lookup. Dialed by address only.
    async fn endpoint(alpns: Vec<Vec<u8>>) -> Result<Endpoint> {
        Ok(Endpoint::builder(presets::Minimal)
            .alpns(alpns)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await?)
    }

    /// As [`endpoint`], under `key`, so a test knows the identity before it dials.
    async fn endpoint_as(key: SecretKey, alpns: Vec<Vec<u8>>) -> Result<Endpoint> {
        Ok(Endpoint::builder(presets::Minimal)
            .secret_key(key)
            .alpns(alpns)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await?)
    }

    /// The address of `ep` on localhost: every bound socket, with an unspecified IP replaced by
    /// the loopback address.
    fn loopback_addr(ep: &Endpoint) -> EndpointAddr {
        EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets().iter().map(|addr| {
                let ip = if addr.ip().is_unspecified() {
                    Ipv4Addr::LOCALHOST.into()
                } else {
                    addr.ip()
                };
                TransportAddr::Ip(std::net::SocketAddr::new(ip, addr.port()))
            }),
        )
    }

    fn open() -> (tempfile::TempDir, EventStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), NOW).unwrap();
        (dir, store)
    }

    fn signer(n: u64) -> SigningKey {
        SigningKey::from_bytes(Hash::digest(n.to_be_bytes()).as_bytes())
    }

    /// The first `len` events of chain `n`. Each names the one before, and has a body if `body`.
    fn chain_of(n: u64, len: u32, body: &[u8]) -> Vec<Event> {
        let key = signer(n);
        let mut events: Vec<Event> = Vec::new();
        for seq in 0..len {
            let backlink = events.last().map(|e| e.id);
            let ext = ChainExt {
                kind: "message".to_owned(),
                group: None,
                after: Vec::new(),
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            };
            events.push(chain::sign(&key, seq, backlink, Some(body), ext).unwrap());
        }
        events
    }

    /// Stores `events` in order, and checks each one is applied.
    fn fill(store: &mut EventStore, events: &[Event]) {
        let outcomes = store.ingest_events(events.to_vec(), NOW).unwrap();
        assert!(
            outcomes
                .iter()
                .all(|o| matches!(o, Ingest::Accepted { .. })),
            "{outcomes:?}"
        );
    }

    /// The chains of `lengths` (chain number, length), with a prefix of each chain stored.
    fn populate(store: &mut EventStore, lengths: &[(u64, u32)]) {
        for &(n, len) in lengths {
            fill(store, &chain_of(n, len, b"body"));
        }
    }

    fn ids(store: &EventStore) -> HashSet<Id> {
        store
            .sync_entries()
            .unwrap()
            .into_iter()
            .map(|e| e.1)
            .collect()
    }

    /// A peer that sends the zero-count `[0, 0]` frame cannot end reconciliation as all-skip.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_read_flight_rejects_empty_flight() {
        let server = endpoint(vec![ALPN.to_vec()]).await.unwrap();
        let client = endpoint(vec![]).await.unwrap();
        let target = loopback_addr(&server);
        let peer = tokio::spawn(async move {
            let incoming = server.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            let (mut send, _recv) = conn.accept_bi().await.unwrap();
            send.write_all(&2u32.to_be_bytes()).await.unwrap();
            send.write_all(&[0, 0]).await.unwrap();
            send.finish().unwrap();
            // Stay alive until the client closes: dropping the endpoint here would tear
            // the connection down before the client has read the flight.
            conn.closed().await;
        });

        let conn = client.connect(target, ALPN).await.unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        // A stream is announced to the peer only once it carries data, and the peer
        // accept_bi waits for that announcement. One byte announces this stream; the
        // peer never reads our half.
        send.write_all(&[0]).await.unwrap();
        let mut budget = ReadBudget {
            budget: 64,
            read: 0,
        };
        let err = read_flight(&mut recv, &mut budget)
            .await
            .expect_err("the empty flight was accepted");
        assert!(err.to_string().contains("empty flight"), "{err:#}");

        conn.close(0u32.into(), b"done");
        client.close().await;
        peer.await.unwrap();
    }

    /// Refusing an empty first flight prevents a session from reporting a successful zero transfer.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_empty_first_flight_fails_the_session() {
        let (_dir, mut store) = open();
        populate(&mut store, &[(1, 1)]);
        let before = ids(&store);
        let server = endpoint(vec![ALPN.to_vec()]).await.unwrap();
        let client = endpoint(vec![]).await.unwrap();
        let target = loopback_addr(&server);
        let peer = tokio::spawn(async move {
            let incoming = server.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            let (mut send, _recv) = conn.accept_bi().await.unwrap();
            send.write_all(&2u32.to_be_bytes()).await.unwrap();
            send.write_all(&[0, 0]).await.unwrap();
            send.finish().unwrap();
            // Stay alive until the client closes: dropping the endpoint here would tear
            // the connection down before the client has read the flight.
            conn.closed().await;
        });

        let conn = client.connect(target, ALPN).await.unwrap();
        let outcome = sync_over(
            &mut store,
            &conn,
            true,
            Params::default(),
            NOW,
            Duration::from_secs(5),
            &testing::open_gate(),
        )
        .await;
        let err = outcome.expect_err("the empty first flight completed a session");
        assert!(err.to_string().contains("empty flight"), "{err:#}");
        assert_eq!(ids(&store), before, "the refused session changed the store");

        conn.close(0u32.into(), b"done");
        client.close().await;
        peer.await.unwrap();
    }

    /// Runs one session on each side of a loopback connection. The dialer is `a`. Both sessions
    /// run in this task, so each store is borrowed only by its own session.
    async fn loopback(
        a: &mut EventStore,
        b: &mut EventStore,
        pa: Params,
        pb: Params,
        cut: Cut,
    ) -> Result<(Result<Outcome>, Result<Outcome>)> {
        loopback_gated(a, b, pa, pb, cut, &testing::open_gate(), testing::key(0xd9)).await
    }

    /// [`loopback`] with the acceptor's pull gate, and the dialer under `dialer`, so a test can name
    /// the dialer's identity in the world. The dialer's own gate is open.
    async fn loopback_gated(
        a: &mut EventStore,
        b: &mut EventStore,
        pa: Params,
        pb: Params,
        cut: Cut,
        gate: &PullGate,
        dialer: SecretKey,
    ) -> Result<(Result<Outcome>, Result<Outcome>)> {
        loopback_gated_bounded(a, b, pa, pb, cut, gate, dialer, BATCH_BYTES).await
    }

    /// loopback_gated with the receiver byte bound named, so a test can set the
    /// bound a batch fills at to the size of the small events a fixture can build.
    /// Production sessions always run with BATCH_BYTES; the largest valid event a
    /// fixture can sign is about 10 KiB (a tag.clear naming 256 claims), so the
    /// production bound cannot be reached by signed fixtures at all.
    async fn loopback_gated_bounded(
        a: &mut EventStore,
        b: &mut EventStore,
        pa: Params,
        pb: Params,
        cut: Cut,
        gate: &PullGate,
        dialer: SecretKey,
        batch_bytes: usize,
    ) -> Result<(Result<Outcome>, Result<Outcome>)> {
        let open = testing::open_gate();
        let server = endpoint(vec![ALPN.to_vec()]).await?;
        let client = endpoint_as(dialer, vec![]).await?;
        let target = loopback_addr(&server);
        // A cut that waits for a commit is fed by the acceptor: it reports each batch it
        // commits into the cut's signal, so the dialer cuts on committed state.
        let acceptor_commits = match &cut {
            Cut::AfterRecordsWhenCommitted { signal, .. } => Some(signal.clone()),
            _ => None,
        };
        let accepting = async {
            let incoming = server
                .accept()
                .await
                .context("endpoint closed before a connection")?;
            let conn = incoming.await?;
            let out = run(
                b,
                &conn,
                false,
                pb,
                NOW,
                Cut::Never,
                gate,
                acceptor_commits,
                batch_bytes,
            )
            .await;
            anyhow::Ok((out, conn))
        };
        let dialing = async {
            let conn = client.connect(target, ALPN).await?;
            let out = run(a, &conn, true, pa, NOW, cut, &open, None, batch_bytes).await;
            anyhow::Ok((out, conn))
        };
        let (dialed, accepted) = tokio::time::timeout(Duration::from_secs(300), async {
            tokio::join!(dialing, accepting)
        })
        .await
        .context("loopback sync timed out after 300 s")?;
        let (dialer_out, dial_conn) = dialed?;
        let (acceptor_out, accept_conn) = accepted?;
        dial_conn.close(0u32.into(), b"done");
        accept_conn.close(0u32.into(), b"done");
        client.close().await;
        server.close().await;
        Ok((dialer_out, acceptor_out))
    }

    /// The symmetric difference of two stores' IDs.
    fn difference(a: &EventStore, b: &EventStore) -> HashSet<Id> {
        let (a, b) = (ids(a), ids(b));
        a.symmetric_difference(&b).copied().collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_empty_store_is_readable_and_two_empty_stores_agree() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        assert!(
            a.sync_entries().unwrap().is_empty(),
            "a fresh store reads as empty"
        );
        // Each side still sends one full-range entry, so matching empty stores end via a genuine
        // non-empty all-skip flight rather than a zero-entry flight.
        let (da, db) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        let (da, db) = (da.unwrap(), db.unwrap());
        assert_eq!(da.flights, 1);
        assert_eq!(db.flights, 1);
        assert!(da.learned.is_empty() && db.learned.is_empty());
        assert_eq!(da.received + db.received, 0);
    }

    /// Range sync carries the body of an event whose header commits to one: the
    /// receiver stores it, verified against the signed header, and reads it back
    /// byte-identically.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_range_sync_carries_event_bodies() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        let body = b"body carried by sync";
        let events = chain_of(7, 2, body);
        for event in &events {
            let outcome = a.ingest_with_body(&event.bytes, Some(body), NOW).unwrap();
            assert!(matches!(outcome, Ingest::Accepted { .. }), "{outcome:?}");
            assert_eq!(a.event_body(&event.id).unwrap(), body.as_slice());
        }
        let (da, db) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        da.unwrap();
        db.unwrap();
        for event in &events {
            assert_eq!(b.event_body(&event.id).unwrap(), body.as_slice());
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn range_sync_retains_signed_writer_objects_and_repairs_legacy_index() {
        use crate::event_store::WRITER_SET_BODIES;
        use crate::idset::{
            Entry, Excludes, RESCIND_KIND, Rescind, SetRef, VIEW_KIND, ViewDescriptor, WRITER_KIND,
            WriterSet, encode_rescind_body, encode_view_body, encode_writer_body,
        };
        use std::num::NonZeroUsize;

        let (_source_dir, mut source) = open();
        let (peer_dir, mut peer) = open();
        let key = signer(78);
        let owner = *key.verifying_key().as_bytes();
        let set_id = Hash::digest(b"writer-object set");
        let set = WriterSet {
            set_id,
            version: 0,
            owner,
            scope: None,
            entries: vec![],
            excludes: Excludes::default(),
        };
        let set_body = encode_writer_body(&set).unwrap();
        let publish = |seq, backlink, kind: &str, body: &[u8]| {
            chain::sign(
                &key,
                seq,
                backlink,
                Some(body),
                ChainExt {
                    kind: kind.to_owned(),
                    group: None,
                    after: vec![],
                    tag: None,
                    document: None,
                    removes: None,
                    note: None,
                    link: None,
                    checkpoint: None,
                    rotation: None,
                    chat: None,
                    anchor: None,
                    thread: None,
                },
            )
            .unwrap()
        };
        let set_event = publish(0, None, WRITER_KIND, &set_body);
        let rescind = Rescind {
            set_id,
            from_version: 0,
            target: Entry::Public {
                include_history: false,
            },
            through: None,
        };
        let rescind_body = encode_rescind_body(&rescind).unwrap();
        let rescind_event = publish(1, Some(set_event.id), RESCIND_KIND, &rescind_body);
        let view = ViewDescriptor {
            view_id: Hash::digest(b"writer-object view"),
            owner,
            set_ref: SetRef {
                set_id,
                seq: 0,
                head_hash: set_event.id,
            },
            config_hash: Hash::digest(b"writer-object config"),
            frontier: vec![rescind_event.id],
        };
        let view_body = encode_view_body(&view).unwrap();
        let view_event = publish(2, Some(rescind_event.id), VIEW_KIND, &view_body);

        for (event, body) in [
            (&set_event, &set_body),
            (&rescind_event, &rescind_body),
            (&view_event, &view_body),
        ] {
            assert!(matches!(
                source
                    .ingest_with_body(&event.bytes, Some(body), NOW)
                    .unwrap(),
                Ingest::Accepted { .. }
            ));
        }
        let (dialer, acceptor) = loopback(
            &mut source,
            &mut peer,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        dialer.unwrap();
        acceptor.unwrap();

        let resolution = Hash::digest(b"writer-object resolution");
        let verify = |store: &EventStore| {
            assert_eq!(
                store.stored_writer_set(&set_event.id).unwrap().as_ref(),
                Some(&set)
            );
            assert_eq!(
                store.stored_rescind(&rescind_event.id).unwrap().as_ref(),
                Some(&rescind)
            );
            assert_eq!(
                store
                    .stored_view_descriptor(&view_event.id)
                    .unwrap()
                    .as_ref(),
                Some(&view)
            );
            let hits = store.discover_writer_sets(None, &resolution).unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].event_id, set_event.id);
        };
        verify(&peer);
        drop(peer);
        let peer = EventStore::open(peer_dir.path(), WaitingLimits::default(), NOW).unwrap();
        verify(&peer);

        // Model a pre-fix store: the retained generic payload exists, but a
        // writer body was never indexed. Point reads work and a bounded
        // maintenance pass restores discovery without reopening/replaying.
        let txn = peer.db.begin_write().unwrap();
        txn.open_table(WRITER_SET_BODIES)
            .unwrap()
            .remove(set_event.id.as_bytes().as_slice())
            .unwrap();
        txn.commit().unwrap();
        assert_eq!(
            peer.stored_writer_set(&set_event.id).unwrap().as_ref(),
            Some(&set)
        );
        assert!(
            peer.discover_writer_sets(None, &resolution)
                .unwrap()
                .is_empty()
        );
        let mut cursor = None;
        let mut repaired = 0;
        let limit = NonZeroUsize::new(1).unwrap();
        for _ in 0..4 {
            let (rows, next) = peer
                .reindex_writer_bodies_page(cursor.as_ref(), limit)
                .unwrap();
            repaired += rows;
            cursor = next;
            if cursor.is_none() {
                break;
            }
        }
        assert!(cursor.is_none());
        assert_eq!(repaired, 1);
        verify(&peer);

        // The ordinary receiver's duplicate-event path also attaches an
        // authenticated body that follows an already accepted header.
        let (_late_dir, mut late) = open();
        assert!(matches!(
            late.ingest(&set_event.bytes, NOW).unwrap(),
            Ingest::Accepted { .. }
        ));
        assert!(late.stored_writer_set(&set_event.id).unwrap().is_none());
        assert!(matches!(
            late.ingest_events_with_bodies(vec![(set_event.clone(), Some(set_body))], NOW)
                .unwrap()
                .as_slice(),
            [Ingest::Duplicate { .. }]
        ));
        assert_eq!(late.stored_writer_set(&set_event.id).unwrap(), Some(set));
        assert_eq!(
            late.discover_writer_sets(None, &resolution).unwrap().len(),
            1
        );
    }

    /// The invariant behind the record framing (#14907): an event with an empty payload has
    /// no payload hash, so the store refuses an empty body for it rather than keeping one.
    /// An empty record rest can therefore only mean "no body", and the event syncs as the
    /// header-only event it is stored as.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_empty_body_is_never_stored_so_an_empty_record_rest_means_no_body() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        let empty = chain_of(81, 1, b"").remove(0);
        assert_eq!(empty.header.payload_size, 0);
        assert_eq!(
            empty.header.payload_hash, None,
            "a zero-size payload carries no hash, so no header commits to an empty body"
        );
        let decoded = chain::decode(&empty.bytes).unwrap();
        assert_eq!(decoded.header.payload_hash, None);

        assert!(matches!(
            a.ingest_with_body(&empty.bytes, Some(b""), NOW).unwrap(),
            Ingest::Refused(crate::event_store::Refusal::Malformed(_))
        ));
        assert!(matches!(
            a.ingest_with_body(&empty.bytes, None, NOW).unwrap(),
            Ingest::Accepted { .. }
        ));
        assert_eq!(a.stored_body(&empty.id).unwrap(), None);
        assert_eq!(
            encode_record(&empty.bytes, None).unwrap(),
            encode_record(&empty.bytes, Some(b"")).unwrap()
        );

        let (da, db) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        da.unwrap();
        db.unwrap();
        assert!(b.event_by_id(&empty.id).unwrap().is_some());
        assert!(matches!(
            b.event_body(&empty.id),
            Err(StoreError::MissingBody { .. })
        ));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_range_sync_ingests_device_operation_body_on_receiver() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        let key = signer(71);
        let group = Hash::digest(b"range-sync device operation group");
        let body = encode_group_event(&GroupEvent {
            id: Hash::digest(b"range-sync device grant body"),
            author: *key.verifying_key().as_bytes(),
            after: vec![],
            group: Some(group),
            at: None,
            body: GroupBody::Device(DeviceOp::Add {
                device: *signer(72).verifying_key().as_bytes(),
                scope: GroupRole::Admin,
            }),
        })
        .unwrap();
        let event = chain::sign(
            &key,
            0,
            None,
            Some(&body),
            ChainExt {
                kind: "group.event".to_owned(),
                group: Some(group),
                after: vec![],
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        assert!(matches!(
            a.ingest_with_body(&event.bytes, Some(&body), NOW).unwrap(),
            Ingest::Accepted { .. }
        ));

        let (dialer, acceptor) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        dialer.unwrap();
        acceptor.unwrap();

        assert_eq!(b.event_body(&event.id).unwrap(), body.as_slice());
        let txn = b.db.begin_read().unwrap();
        assert!(
            txn.open_table(DEVICE_OPS)
                .unwrap()
                .get(event.id.as_bytes().as_slice())
                .unwrap()
                .is_some(),
            "receiver must extract the operation through batch ingest"
        );
    }

    #[test]
    fn test_sync_set_holds_stored_events_and_fork_proof_headers_once() {
        let (_d, mut store) = open();
        let events = chain_of(1, 3, b"x");
        fill(&mut store, &events);
        // A rival at sequence 1: a different body, so a different ID, at a stored position.
        let rival = chain::sign(
            &signer(1),
            1,
            Some(events[0].id),
            Some(b"other"),
            ChainExt {
                kind: "message".to_owned(),
                group: None,
                after: Vec::new(),
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        let outcome = store.ingest_events(vec![rival.clone()], NOW).unwrap();
        assert!(matches!(outcome[0], Ingest::Fork { .. }), "{outcome:?}");
        let sync = store.sync_entries().unwrap();
        // The stored events (0, 1, and 2 voided above the fork point), and the rival, which is
        // now a proof header. The stored event at sequence 1 is also a proof header, so it is
        // listed once.
        let set: HashSet<Id> = sync.iter().map(|e| e.1).collect();
        assert_eq!(set.len(), 4);
        assert!(set.contains(rival.id.as_bytes()));
        assert_eq!(
            store.sync_bytes(rival.id.as_bytes()).unwrap().unwrap(),
            rival.bytes
        );
        assert_eq!(
            store.sync_bytes(events[2].id.as_bytes()).unwrap().unwrap(),
            events[2].bytes
        );
        assert!(store.sync_bytes(&[9; 32]).unwrap().is_none());
    }

    /// P3.1a: a fork in a batch does not end the batch. The 20 unrelated events after it are
    /// decided, and the fork is recorded.
    #[test]
    fn test_a_fork_in_a_batch_is_isolated() {
        let (_d, mut store) = open();
        let original = chain_of(1, 1, b"x");
        fill(&mut store, &original);
        let rival = chain::sign(
            &signer(1),
            0,
            None,
            Some(b"rival"),
            ChainExt {
                kind: "message".to_owned(),
                group: None,
                after: Vec::new(),
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        let mut batch = vec![rival];
        for n in 2..22 {
            batch.extend(chain_of(n, 1, b"unrelated"));
        }
        let mut tally = Tally::default();
        let batch = batch.into_iter().map(|event| (event, None)).collect();
        apply_batch(&mut store, batch, NOW, &mut tally).unwrap();
        assert_eq!(tally.forks, 1);
        assert_eq!(
            tally.accepted, 20,
            "the 20 unrelated events survive the fork"
        );
        // The original, the rival that proves the fork, and the 20 unrelated events.
        assert_eq!(store.sync_entries().unwrap().len(), 22);
    }

    /// A range session counts every disposition it decides, including the arrivals it does
    /// not store (Codex finding on PR 2214: the tally had a voided count the outcome dropped).
    ///
    /// The shape matters. An event above its author's fork point that arrives *after* the
    /// fork is kept as voided evidence (#12050; `ingest.rs`, "Events above a fork point are
    /// kept as evidence"), so it is counted as voided, and the refused count stays zero:
    /// voided labels an event the store keeps without applying.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_a_range_session_counts_post_fork_arrivals_as_voided() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        let events = chain_of(1, 5, b"x");
        fill(&mut a, &events);
        fill(&mut b, &events[..3]);
        // B holds a rival at sequence 1, so author 1 has forked in B and the
        // events from sequence 1 on are voided there.
        let rival = chain::sign(
            &signer(1),
            1,
            Some(events[0].id),
            Some(b"other"),
            ChainExt {
                kind: "message".to_owned(),
                group: None,
                after: Vec::new(),
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            },
        )
        .unwrap();
        let outcome = b.ingest_events(vec![rival], NOW).unwrap();
        assert!(matches!(outcome[0], Ingest::Fork { .. }), "{outcome:?}");
        let (da, db) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        let (da, db) = (da.unwrap(), db.unwrap());
        assert_eq!(da.sent, 2, "events 4 and 5 are missing on B's side");
        assert_eq!(
            db.received, 2,
            "both above the fork point are received and kept: {db:?}"
        );
        assert_eq!(
            db.refused, 0,
            "no arrival is refused: the fork no longer turns its later events away: {db:?}"
        );
        assert_eq!(db.accepted, 0, "a post-fork arrival is not applied: {db:?}");
        assert_eq!(
            db.voided, 2,
            "events 4 and 5 arrive above the fork point, so they are kept as voided evidence: {db:?}"
        );
        assert!(
            b.event_by_id(&events[3].id).unwrap().is_some()
                && !b.event_applied(&events[3].id).unwrap(),
            "the kept arrival is present on B but does not apply"
        );
    }

    /// #2414: a range session counts an arrival it stores but does not apply as
    /// voided, not as accepted and not as refused. The shape is a content event
    /// that names a voided group operation in its `after` set: the membership
    /// layer voids an event that names a voided event when its author is not a
    /// member of the group at that position (resolve rule 3), so the receiver
    /// keeps the event without applying it. This is a second stored-but-unapplied
    /// shape, beside the post-fork one above: there the fork voids the arrival,
    /// here the membership layer does.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_a_range_session_counts_a_stored_but_unapplied_arrival_as_voided() {
        use id_core::membership::AuthId;
        use id_core::membership::body::encode_body;
        use p2panda_auth::Access;
        use p2panda_auth::group::{GroupAction, GroupMember};

        fn gkey(who: u8) -> SigningKey {
            SigningKey::from_bytes(&[who; 32])
        }
        fn gauth(who: u8) -> AuthId {
            AuthId::Key(*gkey(who).verifying_key().as_bytes())
        }
        fn ext(group: Option<Hash>, after: Vec<Hash>, kind: &str) -> ChainExt {
            ChainExt {
                kind: kind.to_owned(),
                group,
                after,
                tag: None,
                document: None,
                removes: None,
                note: None,
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            }
        }
        // The group create, by A, listing A, B and C as managers. The group is
        // the create's ID.
        let create_body = encode_body(&GroupAction::Create {
            initial_members: [b'A', b'B', b'C']
                .iter()
                .map(|who| (GroupMember::Individual(gauth(*who)), Access::manage()))
                .collect(),
        })
        .unwrap();
        let create = chain::sign(
            &gkey(b'A'),
            0,
            None,
            Some(&create_body),
            ext(None, Vec::new(), "group.op"),
        )
        .unwrap();
        let group = create.id;
        // D is not a member, so D's operation on the group is stored but voided.
        let op_body = encode_body(&GroupAction::Add {
            member: GroupMember::Individual(gauth(b'E')),
            access: Access::manage(),
        })
        .unwrap();
        let op = chain::sign(
            &gkey(b'D'),
            0,
            None,
            Some(&op_body),
            ext(Some(group), vec![group], "group.op"),
        )
        .unwrap();
        // D's next event names the voided operation, so it is stored but does
        // not apply either, on any store that holds the group state.
        let target = chain::sign(
            &gkey(b'D'),
            1,
            Some(op.id),
            None,
            ext(Some(group), vec![op.id], "message"),
        )
        .unwrap();

        let (_da, mut a) = open();
        let (_db, mut b) = open();
        for store in [&mut a, &mut b] {
            let created = store
                .ingest_with_body(&create.bytes, Some(&create_body), NOW)
                .unwrap();
            assert!(matches!(created, Ingest::Accepted { .. }), "{created:?}");
            let voided = store
                .ingest_with_body(&op.bytes, Some(&op_body), NOW)
                .unwrap();
            assert!(matches!(voided, Ingest::Voided { .. }), "{voided:?}");
        }
        // Only A holds the target; it is voided there too, and sync still
        // carries it: a voided event counts as present.
        let held = a.ingest_events(vec![target.clone()], NOW).unwrap();
        assert!(matches!(held[0], Ingest::Voided { .. }), "{held:?}");

        let (da, db) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        let (da, db) = (da.unwrap(), db.unwrap());
        assert_eq!(da.received, 0, "A learns nothing new: {da:?}");
        assert_eq!(db.received, 1, "the target is the one arrival: {db:?}");
        assert_eq!(db.voided, 1, "the target is stored but not applied: {db:?}");
        assert_eq!(db.accepted, 0, "a voided arrival is not accepted: {db:?}");
        assert_eq!(db.refused, 0, "a voided arrival is not refused: {db:?}");
        assert!(
            !b.event_applied(&target.id).unwrap(),
            "the target is present on B but does not apply"
        );
    }

    /// Prefix lengths of two sides' chains, so each side holds some events the other lacks.
    fn lengths(seed: u32) -> (Vec<(u64, u32)>, Vec<(u64, u32)>) {
        let a = (1..=24u64)
            .map(|c| (c, (c as u32 * (7 + seed)) % 19))
            .collect();
        let b = (1..=24u64)
            .map(|c| (c, (c as u32 * (5 + seed) + 3) % 23))
            .collect();
        (a, b)
    }

    /// Loopback sessions over iroh, with K and T on each side. Both stores end equal, and each
    /// side learns the exact symmetric difference, with no duplicate and no refusal.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_loopback_converges_for_mixed_k_and_t() {
        let cases = [
            (16usize, 16usize, 16usize, 16usize),
            (2, 1, 32, 4),
            (4, 8, 16, 16),
            (32, 1, 2, 4),
        ];
        for (seed, (ka, ta, kb, tb)) in cases.into_iter().enumerate() {
            let (la, lb) = lengths(seed as u32);
            let (_da, mut a) = open();
            let (_db, mut b) = open();
            // Both sides hold prefixes of the same chains: sign each chain
            // once at the longer length and fill each side with its own
            // prefix, instead of signing every chain twice (#15142). The
            // events are byte-identical to the two separate signings —
            // `chain_of` is deterministic — so the stores, the difference
            // and every assertion below are unchanged.
            for ((n, len_a), (_, len_b)) in la.iter().zip(lb.iter()) {
                let chain = chain_of(*n, (*len_a).max(*len_b), b"body");
                fill(&mut a, &chain[..*len_a as usize]);
                fill(&mut b, &chain[..*len_b as usize]);
            }
            let truth = difference(&a, &b);
            let union: HashSet<Id> = ids(&a).union(&ids(&b)).copied().collect();
            let label = format!("A K={ka} T={ta}, B K={kb} T={tb}");

            let (da, db) = loopback(
                &mut a,
                &mut b,
                Params::new(ka, ta).unwrap(),
                Params::new(kb, tb).unwrap(),
                Cut::Never,
            )
            .await
            .unwrap();
            let (da, db) = (da.unwrap(), db.unwrap());

            assert_eq!(ids(&a), union, "{label}: A holds the union");
            assert_eq!(ids(&b), union, "{label}: B holds the union");
            assert_eq!(da.learned, truth, "{label}: A learns the exact difference");
            assert_eq!(db.learned, truth, "{label}: B learns the exact difference");
            assert_eq!(da.accepted, db.sent, "{label}");
            assert_eq!(db.accepted, da.sent, "{label}");
            assert_eq!(
                da.duplicates + db.duplicates,
                0,
                "{label}: no duplicate inserts"
            );
            assert_eq!(
                da.refused + db.refused + da.waiting + db.waiting,
                0,
                "{label}"
            );
            assert_eq!(da.forks + db.forks, 0, "{label}");
        }
    }

    /// The commit signal is shared between the two sides of a loopback session: every clone
    /// sees the batches each clone reports.
    #[test]
    fn test_commit_signal_counts_the_batches_each_clone_reports() {
        let signal = CommitSignal::default();
        let clone = signal.clone();
        assert_eq!(signal.committed(), 0);
        clone.note(BATCH_EVENTS);
        signal.note(144);
        assert_eq!(signal.committed(), BATCH_EVENTS + 144);
        assert_eq!(clone.committed(), BATCH_EVENTS + 144);
    }

    /// A cut that waits for a commit is released by the commit it waits for, and a commit
    /// that already happened releases it at once.
    #[tokio::test]
    async fn test_wait_for_commit_is_released_by_the_commit_it_waits_for() {
        let signal = CommitSignal::default();
        let waiting = {
            let signal = signal.clone();
            tokio::spawn(async move {
                wait_for_commit(&signal, BATCH_EVENTS).await;
            })
        };
        signal.note(BATCH_EVENTS);
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .unwrap()
            .unwrap();
        let ready = CommitSignal::default();
        ready.note(BATCH_EVENTS);
        tokio::time::timeout(Duration::from_secs(5), async {
            wait_for_commit(&ready, BATCH_EVENTS).await;
        })
        .await
        .unwrap();
    }

    /// An interrupted session commits whole batches only. A restart from scratch sends only the
    /// missing events, with no duplicate.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_an_interrupted_session_restarts_without_duplicates() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        populate(&mut a, &[(1, 300), (2, 300)]);
        let total = ids(&a);

        // A cuts after 400 events, but the cut waits until B has committed its first
        // batch: closing the connection discards whatever B has not read yet, so a cut
        // counted in records alone can land before B reads 256 events under load, and
        // the batch then never commits (#188). B has decided one full batch of 256, and
        // the other 144 died with the session.
        let (first_a, first_b) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::AfterRecordsWhenCommitted {
                records: 400,
                signal: CommitSignal::default(),
                committed: BATCH_EVENTS,
            },
        )
        .await
        .unwrap();
        assert!(first_a.is_err(), "the cut ends the dialer's session");
        assert!(first_b.is_err(), "the acceptor sees the connection close");
        assert_eq!(
            ids(&b).len(),
            BATCH_EVENTS,
            "only the whole batch was committed"
        );

        let (second_a, second_b) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        let (second_a, second_b) = (second_a.unwrap(), second_b.unwrap());
        assert_eq!(ids(&a), total);
        assert_eq!(ids(&b), total, "the restart completes the store");
        assert_eq!(
            second_b.accepted,
            total.len() - BATCH_EVENTS,
            "only the missing events are sent"
        );
        assert_eq!(second_b.duplicates + second_a.duplicates, 0, "no duplicate");
        assert_eq!(second_a.accepted, 0);
    }

    /// One author's note events for #16789: a create, a revision on it, and a
    /// `note.set_access` scoping the note to `reader` (write) — signed as one chain,
    /// so the store log's key order is create, revision, policy: the policy event
    /// sits behind the revision it governs, the order the fix must correct.
    fn scoped_note_events(author: &SigningKey, reader: AuthorKey) -> (Event, Event, Event) {
        fn ext(kind: &str, note: NoteOp) -> ChainExt {
            ChainExt {
                kind: kind.to_owned(),
                group: None,
                after: Vec::new(),
                tag: None,
                document: None,
                removes: None,
                note: Some(note),
                link: None,
                checkpoint: None,
                rotation: None,
                chat: None,
                anchor: None,
                thread: None,
            }
        }
        let create = chain::sign(
            author,
            0,
            None,
            None,
            ext(
                CREATE_KIND,
                NoteOp::Create {
                    content: DocumentRef::for_bytes("text/plain", b"first").unwrap(),
                },
            ),
        )
        .unwrap();
        let note = create.id;
        let revise = chain::sign(
            author,
            1,
            Some(create.id),
            None,
            ext(
                REVISE_KIND,
                NoteOp::Revise {
                    note,
                    content: DocumentRef::for_bytes("text/plain", b"second").unwrap(),
                    parents: vec![create.id],
                    proposal: None,
                },
            ),
        )
        .unwrap();
        let policy = chain::sign(
            author,
            2,
            Some(revise.id),
            None,
            ext(
                SET_ACCESS_KIND,
                NoteOp::SetAccess {
                    note,
                    access: NoteAccess::Scoped(vec![NoteGrant {
                        principal: NotePrincipal::User(reader),
                        role: NoteRole::Write,
                    }]),
                    parents: Vec::new(),
                },
            ),
        )
        .unwrap();
        (create, revise, policy)
    }

    /// #16789 (design #16717 §4): the delivered order itself is the oracle. A's log
    /// holds a scoped note's create, revision and policy events in that key order.
    /// The session is cut after the sender has written two records and the receiver
    /// has committed one solo batch, so the receiver's state after the cut is
    /// exactly the first delivered event, decided: it must be the policy event —
    /// held waiting for its chain, not stored — and the revision must not have
    /// been delivered at all. Before the fix the first delivered event was the
    /// create and the receiver committed the revision in the second batch.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_range_sync_delivers_a_notes_policy_before_its_revisions_16789() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        let author = signer(41);
        let reader = *signer(42).verifying_key().as_bytes();
        let (create, revise, policy) = scoped_note_events(&author, reader);
        fill(&mut a, &[create.clone(), revise.clone(), policy.clone()]);
        // The premise, checked against the store log: key order is create,
        // revision, policy.
        let log: Vec<Id> = a
            .sync_entries()
            .unwrap()
            .into_iter()
            .map(|entry| entry.1)
            .collect();
        assert_eq!(
            log,
            vec![
                *create.id.as_bytes(),
                *revise.id.as_bytes(),
                *policy.id.as_bytes()
            ],
            "the fixture's log order is create, revision, policy"
        );
        // A batch bound under one record: every event is decided alone, so the
        // receiver's commits mark the delivered sequence one event at a time.
        let bound = [create.bytes.len(), revise.bytes.len(), policy.bytes.len()]
            .into_iter()
            .min()
            .unwrap()
            - 1;
        let (first_a, first_b) = loopback_gated_bounded(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::AfterRecordsWhenCommitted {
                records: 2,
                signal: CommitSignal::default(),
                committed: 1,
            },
            &testing::open_gate(),
            testing::key(0xd9),
            bound,
        )
        .await
        .unwrap();
        assert!(first_a.is_err(), "the cut ends the dialer's session");
        assert!(first_b.is_err(), "the acceptor sees the connection close");
        assert!(
            b.is_waiting(&policy.id),
            "the first delivered event is the policy event, held for its chain"
        );
        assert!(
            !ids(&b).contains(policy.id.as_bytes()),
            "a waiting policy event is held, not stored"
        );
        assert!(
            !ids(&b).contains(revise.id.as_bytes()) && !b.is_waiting(&revise.id),
            "no revision of the note was delivered before the cut"
        );

        // The session then completes: the receiver ends with the whole note, and
        // its fold reads the scoped policy the delivery carried first.
        let (done_a, done_b) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        done_a.unwrap();
        done_b.unwrap();
        assert_eq!(ids(&b), ids(&a), "the restart completes the store");
        let records = folded_notes(&b);
        let record = records
            .iter()
            .find(|record| record.id == create.id)
            .expect("the note folded on the receiver");
        assert_eq!(
            record.policy,
            Some(NoteAccess::Scoped(vec![NoteGrant {
                principal: NotePrincipal::User(reader),
                role: NoteRole::Write,
            }])),
            "the receiver folds the note under its scoped policy"
        );
    }

    /// The note events a store holds, folded: the receiver-side read the delivery
    /// order protects (#16789). Built from the store's own entries and bytes, so
    /// the fold runs over what sync actually delivered.
    fn folded_notes(store: &EventStore) -> Vec<id_store::notes::NoteRecord> {
        let applied: Vec<AppliedNote> = store
            .sync_entries()
            .unwrap()
            .into_iter()
            .filter_map(|(_, id)| {
                let bytes = store.sync_bytes(&id).unwrap()?;
                let event = chain::decode(&bytes).ok()?;
                let op = event.header.extensions.note.clone()?;
                Some(AppliedNote {
                    id: event.id,
                    author: *event.header.verifying_key.as_bytes(),
                    op,
                })
            })
            .collect();
        fold_notes(&applied).unwrap()
    }

    /// #16789: `delivery_order` is a stable partition of the offers — every note
    /// policy event ahead of everything else, key order kept within each class —
    /// checked against the positions the events hold in the store log.
    #[test]
    fn test_delivery_order_puts_note_policy_events_first_16789() {
        let (_dir, mut store) = open();
        let author = signer(43);
        let reader = *signer(44).verifying_key().as_bytes();
        let (create, revise, policy) = scoped_note_events(&author, reader);
        let mut other = chain_of(9, 2, b"body");
        let mut events = vec![create.clone(), revise.clone(), policy.clone()];
        events.append(&mut other);
        fill(&mut store, &events);
        // Offers in the order the session computes them: the sync set's key order.
        let offers: Vec<Id> = store
            .sync_entries()
            .unwrap()
            .into_iter()
            .map(|entry| entry.1)
            .collect();
        let ordered = delivery_order(&store, offers.clone()).unwrap();
        let policy_at = ordered
            .iter()
            .position(|id| id == policy.id.as_bytes())
            .unwrap();
        let revise_at = ordered
            .iter()
            .position(|id| id == revise.id.as_bytes())
            .unwrap();
        assert!(
            policy_at < revise_at,
            "the policy event is delivered before the revision it governs"
        );
        assert_eq!(policy_at, 0, "the policy event leads the delivery");
        let mut sorted = ordered.clone();
        sorted.sort_unstable();
        let mut input = offers;
        input.sort_unstable();
        assert_eq!(sorted, input, "the delivery is a permutation of the offers");
        let rest: Vec<Id> = ordered
            .into_iter()
            .filter(|id| id != policy.id.as_bytes())
            .collect();
        let expected_rest: Vec<Id> = store
            .sync_entries()
            .unwrap()
            .into_iter()
            .map(|entry| entry.1)
            .filter(|id| id != policy.id.as_bytes())
            .collect();
        assert_eq!(rest, expected_rest, "key order is kept behind the policy");
    }

    /// #16789, the resumed range: B already holds a note's create and first
    /// revision — the state an interrupted sync under the old order leaves,
    /// revisions folded under the default public policy — while A has since
    /// scoped the note and added two revisions. The resumed session's offers
    /// are the two new revisions and the policy event; checked against A's
    /// store log, the reviser's key sorts ahead of the owner's, so key order
    /// alone would deliver both revisions before the policy. A cut after the
    /// first committed batch shows the resume still delivers the policy first:
    /// it is stored on B (its chain is already satisfied there), and the last
    /// revision has not been delivered. The session then completes, and B's
    /// fold ends scoped, with every revision present.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_range_sync_restates_policy_before_new_revisions_on_resume_16789() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        // The reviser's key must sort ahead of the owner's, or key order already
        // puts the owner's policy event first and the test proves nothing.
        let (reviser, owner) = {
            let one = signer(51);
            let two = signer(52);
            if one.verifying_key().as_bytes() < two.verifying_key().as_bytes() {
                (one, two)
            } else {
                (two, one)
            }
        };
        let reviser_key: AuthorKey = *reviser.verifying_key().as_bytes();
        let content = |text: &[u8]| DocumentRef::for_bytes("text/plain", text).unwrap();
        let ext = |kind: &str, note: NoteOp| ChainExt {
            kind: kind.to_owned(),
            group: None,
            after: Vec::new(),
            tag: None,
            document: None,
            removes: None,
            note: Some(note),
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        };
        let create = chain::sign(
            &owner,
            0,
            None,
            None,
            ext(
                CREATE_KIND,
                NoteOp::Create {
                    content: content(b"first"),
                },
            ),
        )
        .unwrap();
        let note = create.id;
        let revise1 = chain::sign(
            &reviser,
            0,
            None,
            None,
            ext(
                REVISE_KIND,
                NoteOp::Revise {
                    note,
                    content: content(b"second"),
                    parents: vec![create.id],
                    proposal: None,
                },
            ),
        )
        .unwrap();
        let revise2 = chain::sign(
            &reviser,
            1,
            Some(revise1.id),
            None,
            ext(
                REVISE_KIND,
                NoteOp::Revise {
                    note,
                    content: content(b"third"),
                    parents: vec![revise1.id],
                    proposal: None,
                },
            ),
        )
        .unwrap();
        let revise3 = chain::sign(
            &reviser,
            2,
            Some(revise2.id),
            None,
            ext(
                REVISE_KIND,
                NoteOp::Revise {
                    note,
                    content: content(b"fourth"),
                    parents: vec![revise2.id],
                    proposal: None,
                },
            ),
        )
        .unwrap();
        let access = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::User(reviser_key),
            role: NoteRole::Write,
        }]);
        let policy = chain::sign(
            &owner,
            1,
            Some(create.id),
            None,
            ext(
                SET_ACCESS_KIND,
                NoteOp::SetAccess {
                    note,
                    access: access.clone(),
                    parents: Vec::new(),
                },
            ),
        )
        .unwrap();
        // B's pre-state: the create and the first revision, no policy — folded
        // public.
        fill(&mut b, &[create.clone(), revise1.clone()]);
        let before = folded_notes(&b);
        assert_eq!(
            before
                .iter()
                .find(|record| record.id == note)
                .map(|record| record.policy.clone()),
            Some(None),
            "before the resume, B folds the note with no recorded policy"
        );
        fill(
            &mut a,
            &[
                create.clone(),
                revise1.clone(),
                revise2.clone(),
                revise3.clone(),
                policy.clone(),
            ],
        );
        // The premise, checked against A's store log: the two new revisions and
        // the policy are A's only offers to B, and key order puts both revisions
        // before the policy.
        let log: Vec<Id> = a
            .sync_entries()
            .unwrap()
            .into_iter()
            .map(|entry| entry.1)
            .filter(|id| !ids(&b).contains(id))
            .collect();
        assert_eq!(
            log,
            vec![
                *revise2.id.as_bytes(),
                *revise3.id.as_bytes(),
                *policy.id.as_bytes()
            ],
            "key order alone would deliver both revisions before the policy"
        );
        // Cut the resumed session after its first committed solo batch: the
        // policy must be that batch — stored, since B already holds its chain —
        // and the last revision must not have been delivered at all.
        let bound = [
            create.bytes.len(),
            revise1.bytes.len(),
            revise2.bytes.len(),
            revise3.bytes.len(),
            policy.bytes.len(),
        ]
        .into_iter()
        .min()
        .unwrap()
            - 1;
        let (first_a, first_b) = loopback_gated_bounded(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::AfterRecordsWhenCommitted {
                records: 2,
                signal: CommitSignal::default(),
                committed: 1,
            },
            &testing::open_gate(),
            testing::key(0xd9),
            bound,
        )
        .await
        .unwrap();
        assert!(first_a.is_err(), "the cut ends the dialer's session");
        assert!(first_b.is_err(), "the acceptor sees the connection close");
        assert!(
            ids(&b).contains(policy.id.as_bytes()),
            "the resumed session delivered the policy event first"
        );
        assert!(
            !ids(&b).contains(revise3.id.as_bytes()) && !b.is_waiting(&revise3.id),
            "the last revision was not delivered before the cut"
        );
        let (done_a, done_b) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        let done_b = done_b.unwrap();
        done_a.unwrap();
        assert_eq!(done_b.sent, 0, "B had nothing A lacked");
        assert_eq!(ids(&b), ids(&a), "the resume completes the store");
        let after = folded_notes(&b);
        let record = after
            .iter()
            .find(|record| record.id == note)
            .expect("the note still folds on the receiver");
        assert_eq!(
            record.policy,
            Some(access),
            "after the resume, B folds the note under its scoped policy"
        );
        assert_eq!(
            record.revisions.len(),
            4,
            "the create and all three revisions folded on the receiver"
        );
    }

    /// #180: the data phase decides batches bounded by bytes as well as by count.
    /// A signed event's record is small: the body is committed by hash, not
    /// carried, and the largest record a valid fixture can build is about
    /// 10 KiB, far under the production byte bound -- so this test names a
    /// bound of two records through the test plumbing. Batches then fill
    /// after two events while the count bound (256) is nowhere near. A batch
    /// flushes when the record that would overflow it arrives, so the cut
    /// comes after five records: the fifth record's arrival flushes the
    /// second batch, and the cut, waiting until the receiver has committed
    /// four, leaves exactly those four in the receiving store -- two whole
    /// byte-bound batches, where a count-only receiver would have committed
    /// nothing at all (its one partial batch dies with the session, as in
    /// the interruption test above).
    #[tokio::test(flavor = "multi_thread")]
    async fn test_data_phase_batches_are_bounded_by_bytes_as_well_as_count() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        for n in 1..=6u64 {
            fill(&mut a, &chain_of(n, 1, b"body"));
        }
        let record_len = chain_of(1, 1, b"body")[0].bytes.len();
        let (first_a, first_b) = loopback_gated_bounded(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::AfterRecordsWhenCommitted {
                records: 5,
                signal: CommitSignal::default(),
                committed: 4,
            },
            &testing::open_gate(),
            testing::key(0xd9),
            2 * record_len,
        )
        .await
        .unwrap();
        assert!(first_a.is_err(), "the cut ends the dialer's session");
        assert!(first_b.is_err(), "the acceptor sees the connection close");
        assert_eq!(
            ids(&b).len(),
            4,
            "two byte-bound batches of two events each were committed"
        );
    }

    /// #180: a single event larger than the byte bound is decided alone and
    /// does not error: with a bound smaller than one record, every event
    /// forms a solo batch, the session completes, and every event arrives.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_an_event_larger_than_the_byte_bound_is_decided_alone() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        populate(&mut a, &[(1, 2), (2, 2)]);
        let total = ids(&a);
        let record_len = chain_of(1, 1, b"body")[0].bytes.len();
        let (out_a, out_b) = loopback_gated_bounded(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
            &testing::open_gate(),
            testing::key(0xd9),
            record_len - 1,
        )
        .await
        .unwrap();
        out_a.unwrap();
        let out_b = out_b.unwrap();
        assert_eq!(ids(&b), total, "every oversize event arrives");
        assert_eq!(out_b.accepted, total.len());
    }

    /// P3.1c: a peer that never clears `more` must not make the reader buffer without bound. This
    /// peer sends 4 MiB of flights with `more` set, then goes silent. Against a 256 KiB session
    /// budget, the session must end with [`BudgetExceeded`] before it buffers past the budget, and
    /// the store must be unchanged.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_an_unbounded_flight_ends_at_the_session_budget() {
        const PEER_BYTES: usize = 4 << 20;
        const BUDGET: usize = 256 << 10;
        let (_dir, mut store) = open();
        populate(&mut store, &[(1, 3)]);
        let before = ids(&store);
        let server = endpoint(vec![ALPN.to_vec()]).await.unwrap();
        let client = endpoint(vec![]).await.unwrap();
        let target = loopback_addr(&server);
        // One frame with `more` set and 1,000 unbounded skip entries: two bytes each on the wire.
        let mut frame = vec![1u8, 0xE8, 0x07];
        frame.extend(std::iter::repeat_n(0u8, 2000));
        let peer = tokio::spawn(async move {
            let incoming = server.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            let (mut send, _recv) = conn.accept_bi().await.unwrap();
            let mut written = 0;
            while written < PEER_BYTES {
                let len = u32::try_from(frame.len()).unwrap().to_be_bytes();
                if send.write_all(&len).await.is_err() || send.write_all(&frame).await.is_err() {
                    return;
                }
                written += 4 + frame.len();
            }
            // Silent from here on. The connection stays open until the session gives up.
            tokio::time::sleep(Duration::from_secs(120)).await;
            drop(conn);
        });
        let conn = client.connect(target, ALPN).await.unwrap();
        let params = Params::default().with_session_budget(BUDGET).unwrap();
        let outcome = sync_over(
            &mut store,
            &conn,
            true,
            params,
            NOW,
            Duration::from_secs(5),
            &testing::open_gate(),
        )
        .await;
        conn.close(0u32.into(), b"done");
        peer.abort();
        client.close().await;
        let err = outcome.expect_err("an unbounded flight gave a session");
        let budget = err
            .downcast_ref::<BudgetExceeded>()
            .copied()
            .expect("the error is not a BudgetExceeded");
        assert_eq!(budget.budget, BUDGET);
        assert!(
            budget.read <= BUDGET,
            "the reader buffered {} bytes past its budget",
            budget.read
        );
        assert_eq!(
            ids(&store),
            before,
            "a refused session leaves the store unchanged"
        );
    }

    /// A charge that passes the budget is refused and charges nothing, so `read` stays at or under
    /// the budget. A charge that lands exactly on the budget is accepted.
    #[test]
    fn test_read_budget_refuses_the_charge_that_passes_the_budget() {
        let mut budget = ReadBudget {
            budget: 100,
            read: 0,
        };
        assert!(budget.charge(60).is_ok());
        assert!(
            budget.charge(40).is_ok(),
            "landing on the budget is allowed"
        );
        let err = budget.charge(1).unwrap_err();
        assert_eq!(
            err,
            BudgetExceeded {
                budget: 100,
                read: 100
            }
        );
        assert_eq!(budget.read, 100, "a refused charge is not counted");
    }

    /// A peer that opens a connection and then says nothing holds a range session forever, unless
    /// the session has a deadline of its own. The session must end at that deadline.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_a_silent_peer_ends_the_session_at_its_deadline() {
        let (_dir, mut store) = open();
        let server = endpoint(vec![ALPN.to_vec()]).await.unwrap();
        let client = endpoint(vec![]).await.unwrap();
        let target = loopback_addr(&server);
        // The peer accepts, then holds the connection open and never reads or writes.
        let silent = tokio::spawn(async move {
            let incoming = server.accept().await.unwrap();
            let conn = incoming.await.unwrap();
            tokio::time::sleep(Duration::from_secs(120)).await;
            drop(conn);
        });
        let conn = client.connect(target, ALPN).await.unwrap();
        let gate = testing::open_gate();
        let session = sync_over(
            &mut store,
            &conn,
            true,
            Params::default(),
            NOW,
            Duration::from_secs(2),
            &gate,
        );
        let outcome = tokio::time::timeout(Duration::from_secs(10), session)
            .await
            .expect("the session had no deadline of its own");
        assert!(
            outcome.is_err(),
            "a silent peer gave a session: {outcome:?}"
        );
        conn.close(0u32.into(), b"done");
        silent.abort();
        client.close().await;
    }

    /// P3.1c on a real store: a store above the 524,288-event limit bootstraps into an empty one
    /// in both directions. The ID reply alone is 17.6 MB, over the 16 MiB frame cap, so it has to
    /// be chunked. Signing 550,000 events is slow in debug builds, so run it on demand:
    /// `cargo test --release -- --ignored test_bootstrap_above_the_frame_limit`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "signs 550,000 events; run with --release --ignored"]
    async fn test_bootstrap_above_the_frame_limit_on_a_real_store() {
        let chains: Vec<(u64, u32)> = (1..=1100).map(|c| (c, 500)).collect();
        for full_dials in [true, false] {
            let (_df, mut full) = open();
            let (_de, mut empty) = open();
            populate(&mut full, &chains);
            let total = ids(&full);
            assert_eq!(total.len(), 550_000);
            let params = Params::default();
            let (dialer, acceptor) = if full_dials {
                loopback(&mut full, &mut empty, params, params, Cut::Never)
                    .await
                    .unwrap()
            } else {
                loopback(&mut empty, &mut full, params, params, Cut::Never)
                    .await
                    .unwrap()
            };
            let (dialer, acceptor) = (dialer.unwrap(), acceptor.unwrap());
            let label = if full_dials {
                "full dials empty"
            } else {
                "empty dials full"
            };
            assert_eq!(ids(&empty), total, "{label}");
            assert_eq!(ids(&full), total, "{label}");
            assert!(
                dialer.control_bytes + acceptor.control_bytes > range::FRAME_CAP,
                "{label}: the reply is above one frame"
            );
            assert_eq!(dialer.duplicates + acceptor.duplicates, 0, "{label}");
        }
    }

    /// Bootstraps an empty store from a full one, and the other way round, under `budget`. Each
    /// direction must converge, and the ID replies must be split into more than `frames` bytes of
    /// frames, so the chunking is exercised.
    async fn bootstrap_both_ways(budget: Params, chains: &[(u64, u32)], split_above: usize) {
        for full_dials in [true, false] {
            let (_df, mut full) = open();
            let (_de, mut empty) = open();
            populate(&mut full, chains);
            let total = ids(&full);
            let (dialer, acceptor) = if full_dials {
                loopback(&mut full, &mut empty, budget, budget, Cut::Never)
                    .await
                    .unwrap()
            } else {
                loopback(&mut empty, &mut full, budget, budget, Cut::Never)
                    .await
                    .unwrap()
            };
            let (dialer, acceptor) = (dialer.unwrap(), acceptor.unwrap());
            let label = if full_dials {
                "full dials empty"
            } else {
                "empty dials full"
            };
            assert_eq!(ids(&empty), total, "{label}");
            assert_eq!(ids(&full), total, "{label}");
            // Chunking adds frames, not messages, so the control bytes show the split.
            assert!(
                dialer.control_bytes + acceptor.control_bytes > split_above,
                "{label}: the ID replies were split into frames"
            );
            assert_eq!(dialer.duplicates + acceptor.duplicates, 0, "{label}");
        }
    }

    /// Bootstrap of a store whose sync set needs many frames: 1,200 events under a 4 KiB budget. The
    /// ID replies are 38 KB, which is many 4 KiB frames. This takes about 100 s in a debug build,
    /// so it runs on demand. `test_bootstrap_over_many_frames_on_small_stores` is the always-on
    /// version of the same check.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "1,200 events take about 100 s in debug; run with: cargo test --release --lib -- --ignored test_bootstrap_over_many_frames_in_both_directions_on_real_stores"]
    async fn test_bootstrap_over_many_frames_in_both_directions_on_real_stores() {
        let budget = Params::default().with_frame_budget(4096).unwrap();
        let chains: Vec<(u64, u32)> = (1..=30).map(|c| (c, 40)).collect();
        bootstrap_both_ways(budget, &chains, 4 * 4096).await;
    }

    /// The always-on version of the test above: 60 events under a 1 KiB budget. Each ID reply is
    /// still several frames, and the run takes a few seconds in a debug build.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_bootstrap_over_many_frames_on_small_stores() {
        let budget = Params::default().with_frame_budget(1024).unwrap();
        let chains: Vec<(u64, u32)> = (1..=2).map(|c| (c, 30)).collect();
        bootstrap_both_ways(budget, &chains, 2 * 1024).await;
    }

    /// P6.5: open pull is today's behaviour. A peer outside the world still pulls every event.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_pull_policy_open_range_session_serves_a_non_member() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        populate(&mut a, &[(1, 4), (2, 3)]);
        let (dialer, acceptor) = loopback_gated(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
            &testing::open_gate(),
            testing::key(0xd9),
        )
        .await
        .unwrap();
        dialer.unwrap();
        acceptor.unwrap();
        assert_eq!(ids(&b), ids(&a), "a stranger pulled every event");
    }

    /// P6.5: the members option refuses a stranger before any event is sent. Both sides end with
    /// an error, and neither store changes.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_pull_policy_members_range_refuses_a_non_member_and_sends_no_event() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        populate(&mut a, &[(1, 4)]);
        let (before_a, before_b) = (ids(&a), ids(&b));
        // The founder is the only member. The dialer is a stranger.
        let world = testing::docs_world(
            testing::key(0xd0).public(),
            testing::key(0xd2).public(),
            false,
        );
        let gate = PullGate::new(PullPolicy::Members, testing::WORLD, testing::live(world));
        let (dialer, acceptor) = loopback_gated(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
            &gate,
            testing::key(0xd1),
        )
        .await
        .unwrap();
        let refused = acceptor.expect_err("a stranger was served events");
        assert!(
            refused.downcast_ref::<PullRefused>().is_some(),
            "{refused:#}"
        );
        assert!(
            dialer.is_err(),
            "the dialer's session ends with the refusal"
        );
        assert_eq!(ids(&b), before_b, "no event crossed to the stranger");
        assert_eq!(ids(&a), before_a, "the server's store is unchanged");
    }

    /// #2245: a peer blocked by key is refused by the acceptor's gate
    /// before any event is sent, under the open policy included. Both
    /// sides end with an error, and neither store changes.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_blocked_peer_range_session_is_refused_and_sends_no_event() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        populate(&mut a, &[(1, 4)]);
        let (before_a, before_b) = (ids(&a), ids(&b));
        let gate = testing::open_gate().with_blocks(testing::stub_blocks(
            &[*testing::key(0xd1).public().as_bytes()],
            &[],
        ));
        let (dialer, acceptor) = loopback_gated(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
            &gate,
            testing::key(0xd1),
        )
        .await
        .unwrap();
        let refused = acceptor.expect_err("a blocked peer was served events");
        assert!(
            refused.downcast_ref::<PullRefused>().is_some(),
            "{refused:#}"
        );
        assert!(
            dialer.is_err(),
            "the dialer's session ends with the refusal"
        );
        assert_eq!(ids(&b), before_b, "no event crossed to the blocked peer");
        assert_eq!(ids(&a), before_a, "the server's store is unchanged");
    }

    /// P6.5: a member gets every event under the members option.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_pull_policy_members_range_serves_a_member_everything() {
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        populate(&mut a, &[(1, 4), (2, 3)]);
        let world = testing::docs_world(
            testing::key(0xd0).public(),
            testing::key(0xd1).public(),
            false,
        );
        let gate = PullGate::new(PullPolicy::Members, testing::WORLD, testing::live(world));
        let (dialer, acceptor) = loopback_gated(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
            &gate,
            testing::key(0xd1),
        )
        .await
        .unwrap();
        dialer.unwrap();
        acceptor.unwrap();
        assert_eq!(ids(&b), ids(&a), "the member pulled every event");
    }

    /// P6.5: membership is read when each session starts. A member removed from the fold is refused
    /// on the next pull, and the events it pulled before stay.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_pull_policy_members_range_refuses_a_removed_member_on_the_next_pull() {
        let (founder, member) = (testing::key(0xd0).public(), testing::key(0xd1).public());
        let access = testing::live(testing::docs_world(founder, member, false));
        let gate = PullGate::new(PullPolicy::Members, testing::WORLD, Arc::clone(&access));
        let (_da, mut a) = open();
        let (_db, mut b) = open();
        populate(&mut a, &[(1, 3)]);
        let (dialer, acceptor) = loopback_gated(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
            &gate,
            testing::key(0xd1),
        )
        .await
        .unwrap();
        dialer.unwrap();
        acceptor.unwrap();
        assert_eq!(ids(&b), ids(&a), "the member pulled while it was a member");

        // The removal lands, and the server has new events for the member to pull.
        access.set(testing::docs_world(founder, member, true));
        populate(&mut a, &[(2, 3)]);
        let before = ids(&b);
        let (_dialer, acceptor) = loopback_gated(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
            &gate,
            testing::key(0xd1),
        )
        .await
        .unwrap();
        let refused = acceptor.expect_err("the removed member was served again");
        assert!(
            refused.downcast_ref::<PullRefused>().is_some(),
            "{refused:#}"
        );
        assert_eq!(ids(&b), before, "the refused pull sent nothing");
    }

    /// Oracle (#13401): the advertised sync set is exactly the set whose
    /// bytes `sync_bytes` can serve. After compaction the compacted IDs are
    /// absent from the advertisement and unservable, the surviving stored
    /// event is advertised and servable, and the store's invariants hold.
    #[test]
    fn test_compacted_events_are_not_advertised() {
        let (_dir, mut store) = open();
        let events = chain_of(1, 6, b"body");
        fill(&mut store, &events);
        let policy = crate::event_store::CompactionPolicy {
            live_kinds: ["message".to_owned()].into_iter().collect(),
            retain_recent: 1,
        };
        assert_eq!(store.compact(&policy).unwrap(), 5);
        let advertised = ids(&store);
        assert_eq!(
            advertised,
            HashSet::from([*events[5].id.as_bytes()]),
            "only the surviving stored event is advertised"
        );
        for id in &advertised {
            assert!(
                store.sync_bytes(id).unwrap().is_some(),
                "an advertised ID has no servable bytes"
            );
        }
        for event in &events[..5] {
            assert!(
                store.sync_bytes(event.id.as_bytes()).unwrap().is_none(),
                "a compacted event still has servable bytes"
            );
        }
        store.check_invariants().unwrap();
    }

    /// Oracle (#13401): the two session outcomes and the receiver's tally.
    /// A compacted store completes a session with a peer that lacks the
    /// compacted events (before the fix the session died on the first
    /// unservable offer): the one servable event crosses and waits at the
    /// receiver on its reclaimed backlink, and nothing else moves.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_compacted_store_syncs_with_peer_missing_compacted_events() {
        let (_dir_a, mut a) = open();
        let events = chain_of(1, 6, b"body");
        fill(&mut a, &events);
        let policy = crate::event_store::CompactionPolicy {
            live_kinds: ["message".to_owned()].into_iter().collect(),
            retain_recent: 1,
        };
        assert_eq!(a.compact(&policy).unwrap(), 5);
        let (_dir_b, mut b) = open();
        let (dialer, acceptor) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        let dialer = dialer.expect("the compacted store's session failed");
        let acceptor = acceptor.expect("the empty peer's session failed");
        assert_eq!(dialer.sent, 1, "only the servable event is offered");
        assert_eq!(acceptor.received, 1);
        assert_eq!(
            acceptor.waiting, 1,
            "the received tail waits on its reclaimed backlink"
        );
        assert!(
            ids(&b).is_empty(),
            "a waiting event is not stored at the receiver"
        );
        a.check_invariants().unwrap();
        b.check_invariants().unwrap();
    }

    /// Oracle (#13401): the session outcomes and the holder's residue. A
    /// peer that holds the events the compacted store reclaimed offers
    /// them back; ingest answers Duplicate from the `hashes` rows, no
    /// bytes are re-stored over residue positions, and both stores keep
    /// their invariants.
    #[tokio::test(flavor = "multi_thread")]
    async fn test_compacted_store_syncs_with_peer_holding_the_events() {
        let events = chain_of(1, 6, b"body");
        let (_dir_a, mut a) = open();
        fill(&mut a, &events);
        let policy = crate::event_store::CompactionPolicy {
            live_kinds: ["message".to_owned()].into_iter().collect(),
            retain_recent: 1,
        };
        assert_eq!(a.compact(&policy).unwrap(), 5);
        let (_dir_b, mut b) = open();
        fill(&mut b, &events);
        let (dialer, acceptor) = loopback(
            &mut a,
            &mut b,
            Params::default(),
            Params::default(),
            Cut::Never,
        )
        .await
        .unwrap();
        let dialer = dialer.expect("the compacted store's session failed");
        let acceptor = acceptor.expect("the full peer's session failed");
        assert_eq!(
            acceptor.sent, 5,
            "the peer offers what the holder reclaimed"
        );
        assert_eq!(dialer.received, 5);
        assert_eq!(
            dialer.duplicates, 5,
            "re-offered compacted events answer Duplicate, not a re-store"
        );
        assert_eq!(
            ids(&a),
            HashSet::from([*events[5].id.as_bytes()]),
            "the holder's advertised set is unchanged by the re-offers"
        );
        a.check_invariants().unwrap();
        b.check_invariants().unwrap();
    }
}
