//! Fleet-queue leg of Atlas continuous ingestion — slice E1
//! (#18759) of the continuous-ingestion design (#9097 §3/§8,
//! workstream E of #8983).
//!
//! The queue broker's Turso store (`fleet-queue`, sources
//! inventory §1a) holds the fleet's task history: `tasks`,
//! `events` and `checkpoints`. No queue→Atlas connector existed;
//! this module is that leg, following the same shape as
//! [`crate::github_comments`]: a source registration beside the
//! writer, a pure conversion from source rows to corpus
//! documents, and a per-(queue, stream) cursor that makes every
//! run delta-only (#6028).
//!
//! The rules this module encodes, from #18759 and the design:
//!
//! 1. **Delta-only, cursor advances last.** A run reads rows
//!    strictly newer than its stored per-(queue, stream) cursor
//!    and the cursor advances only after the run's batch
//!    manifest is durable (#6019 §6) — see
//!    [`QueueLegPlan::advance_after_run`]. Re-running the same
//!    range stages nothing new.
//! 2. **Idempotent upserts.** A staged row's identity is its
//!    upsert key: task id for `tasks`/`checkpoints` rows, task
//!    id plus event seq for `events` rows ([`upsert_key`]).
//!    Landing is content-addressed by the sweep core, so a
//!    re-offered row rejects as `duplicate-content`.
//! 3. **Classification.** Queue rows default to the internal
//!    tier; a row carrying a task-attached session transcript
//!    inherits that session's classification; a secret-tier row
//!    is held `secret-tier-held` (#6019 closed reason set),
//!    never staged.
//! 4. **Finalized only.** A row whose source state is not
//!    terminal is held, never staged half-done (design §3).
//! 5. **Read-only.** The leg's source is a read path
//!    ([`QueueReadSource`]); nothing here writes to the queue
//!    store. The live broker read path is supplied by the
//!    caller; fixtures supply rows in memory.
//! 6. **Cursor behind a cut.** When the source has pruned rows
//!    the cursor has not reached, the leg records the gap
//!    ([`QueueGap`]) and continues from the oldest available
//!    position; it never invents the missing rows (design §6).
//! 7. **Recount.** [`recount_counts`] is the leg-side half of
//!    the corpus recount runbook's fleet-queue step (step 2):
//!    per-table counts over the leg's three streams. The full
//!    store recount still needs store credentials and stays
//!    with the runbook.
//!
//! The leg's #6019 class is `reports` (design §3 table). It
//! creates and enables no schedule, timer or webhook; turning
//! schedules on stays gated on #7969.

use std::collections::BTreeMap;

use serde_json::{Value as Json, json};

use crate::shards::Tier;
use crate::sweep::{CandidateFacts, Measurements, RunOutcome, RunRequest, RunStatus, SourceClass};

/// The ingestion source class this leg registers under (the
/// #6019 class name for the queue leg, design §3).
pub const QUEUE_LEG_SOURCE_CLASS: &str = "reports";

/// The ingestion source id for the fleet-queue source.
pub const QUEUE_LEG_SOURCE_ID: &str = "fleet-queue";

/// Schema stamped on every emitted queue record.
pub const QUEUE_ROW_SCHEMA: &str = "atlas-fleet-queue/v1";

/// One row of the ingestion source set: the fleet-queue source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueLegSourceRegistration {
    pub source_id: &'static str,
    pub source_class: &'static str,
    pub record_schema: &'static str,
    pub file_pattern: &'static str,
}

/// The fleet-queue source registration.
pub fn queue_leg_source_registration() -> QueueLegSourceRegistration {
    QueueLegSourceRegistration {
        source_id: QUEUE_LEG_SOURCE_ID,
        source_class: QUEUE_LEG_SOURCE_CLASS,
        record_schema: QUEUE_ROW_SCHEMA,
        file_pattern: "atlas-fleet-queue-YYYY-MM-DD.jsonl",
    }
}

/// The registration's inclusion test: a record belongs to the
/// fleet-queue source exactly when it is an
/// `atlas-fleet-queue/v1` record.
pub fn record_included(record: &Json) -> bool {
    record.get("schema").and_then(Json::as_str) == Some(QUEUE_ROW_SCHEMA)
}

/// One of the queue store's three staged streams (inventory
/// §1a). `leases`, `lanes` and the outbox tables are
/// coordination state, not task history, and are not staged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum QueueStream {
    Tasks,
    Events,
    Checkpoints,
}

impl QueueStream {
    /// All streams, in inventory order.
    pub const ALL: [QueueStream; 3] = [
        QueueStream::Tasks,
        QueueStream::Events,
        QueueStream::Checkpoints,
    ];

    /// The store table / stream spelling.
    pub fn as_str(&self) -> &'static str {
        match self {
            QueueStream::Tasks => "tasks",
            QueueStream::Events => "events",
            QueueStream::Checkpoints => "checkpoints",
        }
    }

    /// Parse the stream spelling, if it is one.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "tasks" => Some(QueueStream::Tasks),
            "events" => Some(QueueStream::Events),
            "checkpoints" => Some(QueueStream::Checkpoints),
            _ => None,
        }
    }
}

/// One row read from the queue store through the read path,
/// normalised across the three streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueRow {
    /// Queue (project) name, e.g. `repo-health-code-pilot`.
    pub queue: String,
    pub stream: QueueStream,
    /// The task this row belongs to.
    pub task_id: String,
    /// Per-(queue, stream) sequence: the row's position in its
    /// stream. The cursor tracks the highest staged seq.
    pub seq: u64,
    /// The row's state in the store (`done`, `cancelled`,
    /// `parked`, a transition name, a checkpoint kind, …),
    /// carried verbatim for the staged text.
    pub state: String,
    /// True when the source says the row is final: a task in a
    /// terminal state, an appended event, a written checkpoint.
    /// Open rows are held, never staged.
    pub finalized: bool,
    /// The row's own classification, when the store records
    /// one. `None` = no row-level classification.
    pub tier: Option<Tier>,
    /// Classification of the task-attached session transcript,
    /// when this row carries one; the row inherits it.
    pub transcript_tier: Option<Tier>,
    /// The row's text payload (task title/body, event detail,
    /// checkpoint note), staged as the document body.
    pub text: String,
    /// Row size in bytes, for the sweep's per-item slot.
    pub bytes: u64,
}

impl QueueRow {
    /// The classification the leg stages this row under: the
    /// row's own tier when recorded, else the attached
    /// transcript's, else the queue default — internal.
    pub fn effective_tier(&self) -> Tier {
        self.tier.or(self.transcript_tier).unwrap_or(Tier::Internal)
    }

    /// True when the row is secret-tier under its effective
    /// classification (held `secret-tier-held`, never staged).
    pub fn is_secret_tier(&self) -> bool {
        self.effective_tier() == Tier::Secret
    }
}

/// The idempotent upsert key for a row: task id for `tasks`
/// and `checkpoints` rows (one current row per task), task id
/// plus event seq for `events` rows (an append-only stream).
pub fn upsert_key(row: &QueueRow) -> String {
    match row.stream {
        QueueStream::Events => format!("{}:{}#{}", row.queue, row.task_id, row.seq),
        QueueStream::Tasks | QueueStream::Checkpoints => {
            format!("{}:{}", row.queue, row.task_id)
        }
    }
}

/// The read path the leg consumes. Implementations read the
/// queue store through the broker's read path and never write
/// to it; the leg calls exactly this one method per run.
pub trait QueueReadSource {
    /// Every row in `queue`'s `stream` with seq newer than
    /// `after_seq` (all rows when `after_seq` is `None`),
    /// in seq order.
    fn read_delta(&self, queue: &str, stream: QueueStream, after_seq: Option<u64>)
    -> Vec<QueueRow>;
}

/// An in-memory [`QueueReadSource`] over fixture rows — the
/// fixture form every leg test uses, and the shape a caller's
/// broker-backed source mirrors.
#[derive(Debug, Clone, Default)]
pub struct FixtureQueueSource {
    pub rows: Vec<QueueRow>,
}

impl QueueReadSource for FixtureQueueSource {
    fn read_delta(
        &self,
        queue: &str,
        stream: QueueStream,
        after_seq: Option<u64>,
    ) -> Vec<QueueRow> {
        let mut rows: Vec<QueueRow> = self
            .rows
            .iter()
            .filter(|row| {
                row.queue == queue
                    && row.stream == stream
                    && after_seq.is_none_or(|after| row.seq > after)
            })
            .cloned()
            .collect();
        rows.sort_by_key(|row| row.seq);
        rows
    }
}

/// Per-(queue, stream) cursors for the recurring sweep. A
/// cursor is the highest seq a completed run has staged in
/// that stream; the next run reads only rows newer than it.
/// Cursors never move backwards, and they advance only via
/// [`QueueLegPlan::advance_after_run`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueCursors {
    streams: BTreeMap<String, u64>,
}

fn cursor_key(queue: &str, stream: QueueStream) -> String {
    format!("{queue}/{}", stream.as_str())
}

impl QueueCursors {
    /// An empty state: every stream reads from the beginning.
    pub fn new() -> Self {
        Self::default()
    }

    /// The stored cursor for one (queue, stream), if a run
    /// has completed there.
    pub fn get(&self, queue: &str, stream: QueueStream) -> Option<u64> {
        self.streams.get(&cursor_key(queue, stream)).copied()
    }

    /// Advance one stream's cursor to `seq` if that is newer
    /// than the stored value. Returns true when it moved.
    pub fn observe(&mut self, queue: &str, stream: QueueStream, seq: u64) -> bool {
        let key = cursor_key(queue, stream);
        let newer = self.streams.get(&key).is_none_or(|current| seq > *current);
        if newer {
            self.streams.insert(key, seq);
        }
        newer
    }

    /// The delta a run must read: exactly the rows newer than
    /// the stored cursor (all rows when none exists). This is
    /// the local guarantee behind the read path's `after_seq`
    /// bound — a boundary row is never staged twice.
    pub fn select_delta<'a>(&self, rows: &'a [QueueRow]) -> Vec<&'a QueueRow> {
        rows.iter()
            .filter(|row| match self.get(&row.queue, row.stream) {
                None => true,
                Some(cursor) => row.seq > cursor,
            })
            .collect()
    }

    /// Serialise the state as the JSON the sweep persists
    /// between runs.
    pub fn to_json(&self) -> Json {
        json!({ "streams": self.streams })
    }

    /// Load state persisted by [`QueueCursors::to_json`];
    /// malformed state yields an empty state rather than a
    /// guess, so a corrupt file restarts the sweep instead of
    /// silently skipping rows.
    pub fn from_json(value: &Json) -> Self {
        let mut state = QueueCursors::new();
        if let Some(streams) = value.get("streams").and_then(Json::as_object) {
            for (key, seq) in streams {
                if let Some(seq) = seq.as_u64() {
                    state.streams.insert(key.clone(), seq);
                }
            }
        }
        state
    }
}

/// A cursor-behind-a-cut gap (design §6): the source pruned
/// rows the cursor had not reached. The gap is recorded on
/// the run's plan and the leg continues from the oldest
/// available seq; the missing rows are never invented.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueGap {
    pub queue: String,
    pub stream: QueueStream,
    /// First missing seq (cursor + 1).
    pub from_seq: u64,
    /// First available seq (the run continues from here).
    pub to_seq: u64,
}

/// Detect the gap for one stream: a gap exists exactly when
/// the oldest available seq is more than one past the cursor.
pub fn detect_gap(
    cursors: &QueueCursors,
    queue: &str,
    stream: QueueStream,
    oldest_available: u64,
) -> Option<QueueGap> {
    let cursor = cursors.get(queue, stream)?;
    if oldest_available > cursor + 1 {
        Some(QueueGap {
            queue: queue.to_string(),
            stream,
            from_seq: cursor + 1,
            to_seq: oldest_available,
        })
    } else {
        None
    }
}

/// One staged queue row as a searchable corpus document.
/// `text` carries the row's queue, task, stream and state
/// ahead of the payload, plus the provenance mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueDocument {
    pub queue: String,
    pub stream: QueueStream,
    pub task_id: String,
    pub seq: u64,
    pub upsert_key: String,
    pub tier: Tier,
    pub provenance: String,
    pub text: String,
}

/// The provenance mark for a staged row:
/// `fleet-queue/<queue> <upsert key> observed <date>`.
pub fn provenance_mark(row: &QueueRow, observed_date: &str) -> String {
    format!(
        "fleet-queue/{} {} observed {}",
        row.queue,
        upsert_key(row),
        observed_date
    )
}

/// Build the corpus document for one row. `observed_date` is
/// the extraction date (`YYYY-MM-DD`) stamped into the
/// provenance mark.
pub fn row_document(row: &QueueRow, observed_date: &str) -> QueueDocument {
    let provenance = provenance_mark(row, observed_date);
    let text = format!(
        "[{provenance}]\n\
         queue: {queue} · stream: {stream} · task {task} · seq {seq}\n\
         state: {state} · tier: {tier}\n\
         {body}",
        queue = row.queue,
        stream = row.stream.as_str(),
        task = row.task_id,
        seq = row.seq,
        state = row.state,
        tier = row.effective_tier().name(),
        body = row.text,
    );
    QueueDocument {
        queue: row.queue.clone(),
        stream: row.stream,
        task_id: row.task_id.clone(),
        seq: row.seq,
        upsert_key: upsert_key(row),
        tier: row.effective_tier(),
        provenance,
        text,
    }
}

/// Serialise a document as the schema-stamped JSONL record
/// the corpus files carry.
pub fn document_to_record(doc: &QueueDocument) -> Json {
    json!({
        "schema": QUEUE_ROW_SCHEMA,
        "queue": doc.queue,
        "stream": doc.stream.as_str(),
        "task_id": doc.task_id,
        "seq": doc.seq,
        "upsert_key": doc.upsert_key,
        "tier": doc.tier.name(),
        "provenance": doc.provenance,
        "text": doc.text,
    })
}

/// Parse a record back into a document; `None` for records
/// the inclusion test rejects or that lack required fields.
pub fn document_from_record(record: &Json) -> Option<QueueDocument> {
    if !record_included(record) {
        return None;
    }
    let tier = match record.get("tier")?.as_str()? {
        "public" => Tier::Public,
        "internal" => Tier::Internal,
        "secret" => Tier::Secret,
        _ => return None,
    };
    Some(QueueDocument {
        queue: record.get("queue")?.as_str()?.to_string(),
        stream: QueueStream::parse(record.get("stream")?.as_str()?)?,
        task_id: record.get("task_id")?.as_str()?.to_string(),
        seq: record.get("seq")?.as_u64()?,
        upsert_key: record.get("upsert_key")?.as_str()?.to_string(),
        tier,
        provenance: record.get("provenance")?.as_str()?.to_string(),
        text: record.get("text")?.as_str()?.to_string(),
    })
}

/// The sweep facts for one row, in the shape
/// [`crate::sweep::filter_candidate`] consumes for the leg's
/// class (`reports`): secret-tier rows are held
/// `secret-tier-held` before any staging question, and an
/// unfinalized row is a partial write — held, never staged.
pub fn row_facts(row: &QueueRow, observed_date: &str) -> CandidateFacts {
    let doc = row_document(row, observed_date);
    CandidateFacts {
        source_ref: upsert_key(row),
        bytes: row.bytes,
        content_address: Some(blake3::hash(doc.text.as_bytes()).to_hex().to_string()),
        secret_tier: row.is_secret_tier(),
        terminal: row.finalized,
        has_substance: !row.text.trim().is_empty(),
        partial_write: !row.finalized,
        ..CandidateFacts::default()
    }
}

/// One leg run, planned: the `run-once` request for the leg's
/// class plus the cursor bookkeeping the design fixes — the
/// range the run reads, any gap it records, and the cursor
/// positions it may advance to once its manifest is durable.
#[derive(Debug, Clone)]
pub struct QueueLegPlan {
    pub request: RunRequest,
    /// Cursor per (queue, stream) before the run.
    pub cursor_before: BTreeMap<String, u64>,
    /// Highest seq offered per (queue, stream) in this run;
    /// the cursor may advance to exactly these values, and
    /// only after the run completes.
    pub cursor_after: BTreeMap<String, u64>,
    pub gaps: Vec<QueueGap>,
}

impl QueueLegPlan {
    /// Advance `cursors` to this plan's positions — only when
    /// the run completed, which is the caller's proof that
    /// the batch manifest is durable (#6019 §6). Any other
    /// status leaves every cursor untouched, so the range is
    /// re-offered whole by the next run.
    pub fn advance_after_run(&self, cursors: &mut QueueCursors, outcome: &RunOutcome) -> bool {
        if outcome.status != RunStatus::Completed {
            return false;
        }
        for row_key in self.cursor_after.keys() {
            let Some((queue, stream_name)) = row_key.rsplit_once('/') else {
                continue;
            };
            let Some(stream) = QueueStream::parse(stream_name) else {
                continue;
            };
            if let Some(seq) = self.cursor_after.get(row_key) {
                cursors.observe(queue, stream, *seq);
            }
        }
        true
    }
}

/// Build the leg's `run-once` request for its class from the
/// delta `source` offers over `queues`, reading each queue's
/// three streams from the stored cursors. The returned plan
/// is what `atlas-sweep run-once` consumes (its `request`
/// field, serialised) and what advances the cursors after a
/// completed run.
#[allow(clippy::too_many_arguments)]
pub fn build_run_once_plan(
    source: &dyn QueueReadSource,
    cursors: &QueueCursors,
    queues: &[&str],
    host: &str,
    run_id: &str,
    batch_id: &str,
    at: &str,
    now_unix: u64,
    observed_date: &str,
    measurements: Measurements,
) -> QueueLegPlan {
    let mut candidates = Vec::new();
    let mut cursor_before = BTreeMap::new();
    let mut cursor_after = BTreeMap::new();
    let mut gaps = Vec::new();
    for queue in queues {
        for stream in QueueStream::ALL {
            let key = cursor_key(queue, stream);
            if let Some(cursor) = cursors.get(queue, stream) {
                cursor_before.insert(key.clone(), cursor);
            }
            let rows = source.read_delta(queue, stream, cursors.get(queue, stream));
            if let Some(oldest) = rows.first().map(|row| row.seq)
                && let Some(gap) = detect_gap(cursors, queue, stream, oldest)
            {
                gaps.push(gap);
            }
            for row in &rows {
                candidates.push(row_facts(row, observed_date));
                let entry = cursor_after.entry(key.clone()).or_insert(0);
                *entry = (*entry).max(row.seq);
            }
        }
    }
    QueueLegPlan {
        request: RunRequest {
            run_id: run_id.to_string(),
            batch_id: batch_id.to_string(),
            source_class: SourceClass::Reports,
            host: host.to_string(),
            at: at.to_string(),
            now_unix,
            candidates,
            item_failures: Vec::new(),
            measurements,
            envelope: Vec::new(),
            embed_usd: 0.0,
            embedding_ledger_ref: None,
            embedding_ledger: None,
            embed_usd_median: None,
        },
        cursor_before,
        cursor_after,
        gaps,
    }
}

/// The dry run: what a run over `rows` from `cursors` would
/// stage, hold or skip, as printable lines. Pure — it reads
/// no store, writes nothing and advances no cursor, so the
/// cursors it is given are exactly the cursors the real run
/// would start from.
pub fn dry_run(rows: &[QueueRow], cursors: &QueueCursors, observed_date: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for gap_queue in rows
        .iter()
        .map(|row| (row.queue.clone(), row.stream))
        .collect::<std::collections::BTreeSet<_>>()
    {
        let (queue, stream) = gap_queue;
        if let Some(oldest) = rows
            .iter()
            .filter(|row| row.queue == queue && row.stream == stream)
            .map(|row| row.seq)
            .min()
            && let Some(gap) = detect_gap(cursors, &queue, stream, oldest)
        {
            lines.push(format!(
                "gap {} {}: seq {}..{} pruned before staging; continuing from {}",
                gap.queue,
                gap.stream.as_str(),
                gap.from_seq,
                gap.to_seq,
                gap.to_seq
            ));
        }
    }
    for row in cursors.select_delta(rows) {
        let facts = row_facts(row, observed_date);
        let verdict = if row.is_secret_tier() {
            "hold secret-tier-held"
        } else if !row.finalized {
            "hold not-finalized"
        } else {
            "stage"
        };
        lines.push(format!(
            "{verdict} {} ({} seq {}, {} bytes)",
            facts.source_ref,
            row.stream.as_str(),
            row.seq,
            row.bytes
        ));
    }
    if lines.is_empty() {
        lines.push("stage nothing: no delta rows".to_string());
    }
    lines
}

/// The leg-side recount for the runbook's fleet-queue step:
/// per-stream row counts over the rows a read offered, keyed
/// by store table name. A count is only ever a count of rows
/// actually read — never carried forward from a prior census.
pub fn recount_counts(rows: &[QueueRow]) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for stream in QueueStream::ALL {
        counts.insert(stream.as_str().to_string(), 0);
    }
    for row in rows {
        *counts.entry(row.stream.as_str().to_string()).or_insert(0) += 1;
    }
    counts
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::sweep::{FilterOutcome, ReasonCode, filter_candidate, run_once};
    use std::collections::HashSet;
    use std::path::PathBuf;

    fn row(stream: QueueStream, task_id: &str, seq: u64) -> QueueRow {
        QueueRow {
            queue: "repo-health-code-pilot".to_string(),
            stream,
            task_id: task_id.to_string(),
            seq,
            state: "done".to_string(),
            finalized: true,
            tier: None,
            transcript_tier: None,
            text: format!("task {task_id} concluded"),
            bytes: 128,
        }
    }

    fn generous_measurements() -> Measurements {
        const GIB: u64 = 1024 * 1024 * 1024;
        Measurements {
            src_free_bytes: 500 * GIB,
            src_volume_bytes: 1000 * GIB,
            stg_free_bytes: 500 * GIB,
            projected_batch_bytes: GIB,
            ..Measurements::default()
        }
    }

    fn temp_state_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "atlas-queue-leg-test-{}-{}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp state dir");
        dir
    }

    #[test]
    fn registration_names_the_source() {
        let reg = queue_leg_source_registration();
        assert_eq!(reg.source_id, "fleet-queue");
        assert_eq!(reg.source_class, "reports");
        assert_eq!(reg.record_schema, QUEUE_ROW_SCHEMA);
        assert_eq!(
            SourceClass::from_name(QUEUE_LEG_SOURCE_CLASS),
            Some(SourceClass::Reports)
        );
    }

    #[test]
    fn upsert_keys_are_task_id_plus_event_seq() {
        assert_eq!(
            upsert_key(&row(QueueStream::Tasks, "t-1", 7)),
            "repo-health-code-pilot:t-1"
        );
        assert_eq!(
            upsert_key(&row(QueueStream::Events, "t-1", 7)),
            "repo-health-code-pilot:t-1#7"
        );
        assert_eq!(
            upsert_key(&row(QueueStream::Checkpoints, "t-1", 7)),
            "repo-health-code-pilot:t-1"
        );
    }

    #[test]
    fn effective_tier_defaults_internal_and_transcript_inherits() {
        let plain = row(QueueStream::Tasks, "t-1", 1);
        assert_eq!(plain.effective_tier(), Tier::Internal);
        let mut with_transcript = row(QueueStream::Tasks, "t-2", 2);
        with_transcript.transcript_tier = Some(Tier::Secret);
        assert_eq!(with_transcript.effective_tier(), Tier::Secret);
        assert!(with_transcript.is_secret_tier());
        // A row-level tier wins over the transcript's.
        let mut own = row(QueueStream::Tasks, "t-3", 3);
        own.tier = Some(Tier::Public);
        own.transcript_tier = Some(Tier::Secret);
        assert_eq!(own.effective_tier(), Tier::Public);
    }

    /// Oracle: the §2 filter over the leg's facts — a finalized
    /// internal row accepts, an unfinalized row holds with no
    /// reason code, and a secret-tier row holds
    /// `secret-tier-held` even when finalized.
    #[test]
    fn filter_holds_open_and_secret_rows_and_accepts_finalized() {
        let landed = HashSet::new();
        let done = row(QueueStream::Tasks, "t-1", 1);
        assert_eq!(
            filter_candidate(
                SourceClass::Reports,
                &row_facts(&done, "2026-12-03"),
                &landed
            ),
            FilterOutcome::Accept
        );
        let mut open = row(QueueStream::Tasks, "t-2", 2);
        open.finalized = false;
        open.state = "claimed".to_string();
        assert_eq!(
            filter_candidate(
                SourceClass::Reports,
                &row_facts(&open, "2026-12-03"),
                &landed
            ),
            FilterOutcome::Hold(None)
        );
        let mut secret = row(QueueStream::Events, "t-3", 3);
        secret.tier = Some(Tier::Secret);
        assert_eq!(
            filter_candidate(
                SourceClass::Reports,
                &row_facts(&secret, "2026-12-03"),
                &landed
            ),
            FilterOutcome::Hold(Some(ReasonCode::SecretTierHeld))
        );
    }

    #[test]
    fn document_carries_context_provenance_and_round_trips() {
        let doc = row_document(&row(QueueStream::Events, "t-9", 42), "2026-12-03");
        assert_eq!(
            doc.provenance,
            "fleet-queue/repo-health-code-pilot repo-health-code-pilot:t-9#42 observed 2026-12-03"
        );
        assert!(doc.text.contains("stream: events"));
        assert!(doc.text.contains("state: done · tier: internal"));
        assert!(doc.text.contains("task t-9 concluded"));
        let record = document_to_record(&doc);
        assert!(record_included(&record));
        assert_eq!(document_from_record(&record), Some(doc));
        let other = json!({ "schema": "atlas-github-comment/v1" });
        assert!(!record_included(&other));
        assert_eq!(document_from_record(&other), None);
    }

    #[test]
    fn cursor_selects_only_newer_rows_and_never_moves_backwards() {
        let mut cursors = QueueCursors::new();
        let rows = vec![
            row(QueueStream::Events, "t-1", 1),
            row(QueueStream::Events, "t-1", 2),
            row(QueueStream::Events, "t-2", 3),
        ];
        assert_eq!(cursors.select_delta(&rows).len(), 3);
        assert!(cursors.observe("repo-health-code-pilot", QueueStream::Events, 2));
        assert!(!cursors.observe("repo-health-code-pilot", QueueStream::Events, 1));
        let delta = cursors.select_delta(&rows);
        assert_eq!(delta.len(), 1);
        assert_eq!(delta[0].seq, 3);
        // Streams are independent: the tasks cursor is untouched.
        assert_eq!(
            cursors.get("repo-health-code-pilot", QueueStream::Tasks),
            None
        );
        let loaded = QueueCursors::from_json(&cursors.to_json());
        assert_eq!(loaded, cursors);
        assert_eq!(
            QueueCursors::from_json(&json!({ "streams": 42 })),
            QueueCursors::new()
        );
    }

    /// Oracle: a fixture run through the sweep core stages the
    /// finalized rows, holds the open and secret rows, and —
    /// once its cursors advance — a replay of the same range
    /// stages nothing new.
    #[test]
    fn fixture_run_stages_delta_and_replay_stages_nothing() {
        let dir = temp_state_dir("replay");
        let source = FixtureQueueSource {
            rows: vec![
                row(QueueStream::Tasks, "t-1", 1),
                {
                    let mut open = row(QueueStream::Tasks, "t-2", 2);
                    open.finalized = false;
                    open.state = "claimed".to_string();
                    open
                },
                {
                    let mut secret = row(QueueStream::Events, "t-1", 1);
                    secret.tier = Some(Tier::Secret);
                    secret
                },
                row(QueueStream::Events, "t-1", 2),
                row(QueueStream::Checkpoints, "t-1", 1),
            ],
        };
        let mut cursors = QueueCursors::new();
        let plan = build_run_once_plan(
            &source,
            &cursors,
            &["repo-health-code-pilot"],
            "fixture-host",
            "run-1",
            "batch-1",
            "2026-12-03T00:00:00Z",
            1_000,
            "2026-12-03",
            generous_measurements(),
        );
        assert_eq!(plan.request.source_class, SourceClass::Reports);
        assert_eq!(plan.request.candidates.len(), 5);
        let outcome = run_once(&dir, &plan.request).expect("run");
        assert_eq!(outcome.status, RunStatus::Completed);
        let report = outcome.report.as_ref().expect("report row");
        assert_eq!(report.items_accepted, 3);
        assert_eq!(report.items_held, 2);
        assert!(
            outcome
                .records
                .iter()
                .any(|record| { record.reason_code.as_deref() == Some("secret-tier-held") })
        );
        assert!(plan.advance_after_run(&mut cursors, &outcome));
        assert_eq!(
            cursors.get("repo-health-code-pilot", QueueStream::Tasks),
            Some(2)
        );

        // Replay: the same source from the advanced cursors
        // offers an empty delta, so the plan has no candidates.
        let replay = build_run_once_plan(
            &source,
            &cursors,
            &["repo-health-code-pilot"],
            "fixture-host",
            "run-2",
            "batch-2",
            "2026-12-03T00:15:00Z",
            2_000,
            "2026-12-03",
            generous_measurements(),
        );
        assert!(replay.request.candidates.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: a run that does not complete advances no
    /// cursor, so its range is re-offered whole.
    #[test]
    fn uncompleted_run_advances_no_cursor() {
        let dir = temp_state_dir("paused");
        crate::sweep::pause_class(&dir, SourceClass::Reports, "fixture-host").expect("pause");
        let source = FixtureQueueSource {
            rows: vec![row(QueueStream::Tasks, "t-1", 1)],
        };
        let mut cursors = QueueCursors::new();
        let plan = build_run_once_plan(
            &source,
            &cursors,
            &["repo-health-code-pilot"],
            "fixture-host",
            "run-1",
            "batch-1",
            "2026-12-03T00:00:00Z",
            1_000,
            "2026-12-03",
            generous_measurements(),
        );
        let outcome = run_once(&dir, &plan.request).expect("run");
        assert_eq!(outcome.status, RunStatus::PausedClass);
        assert!(!plan.advance_after_run(&mut cursors, &outcome));
        assert_eq!(
            cursors.get("repo-health-code-pilot", QueueStream::Tasks),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dry_run_prints_stage_and_holds_and_changes_nothing() {
        let mut cursors = QueueCursors::new();
        cursors.observe("repo-health-code-pilot", QueueStream::Events, 5);
        let rows = vec![row(QueueStream::Events, "t-1", 8), {
            let mut secret = row(QueueStream::Tasks, "t-2", 1);
            secret.tier = Some(Tier::Secret);
            secret
        }];
        let before = cursors.clone();
        let lines = dry_run(&rows, &cursors, "2026-12-03");
        // The source's oldest available events row is seq 8
        // while the cursor sits at 5: the cut 6..8 is named
        // as a gap; the secret row is a hold line.
        assert!(
            lines
                .iter()
                .any(|line| line.contains("gap repo-health-code-pilot events: seq 6..8"))
        );
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("stage repo-health-code-pilot:t-1#8"))
        );
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("hold secret-tier-held"))
        );
        assert_eq!(cursors, before, "dry run must not advance cursors");
    }

    #[test]
    fn gap_detection_and_recount_counts() {
        let mut cursors = QueueCursors::new();
        assert_eq!(
            detect_gap(&cursors, "q", QueueStream::Tasks, 10),
            None,
            "no cursor, no gap: a first pass is a backfill, not a cut"
        );
        cursors.observe("q", QueueStream::Tasks, 3);
        assert_eq!(detect_gap(&cursors, "q", QueueStream::Tasks, 4), None);
        assert_eq!(
            detect_gap(&cursors, "q", QueueStream::Tasks, 9),
            Some(QueueGap {
                queue: "q".to_string(),
                stream: QueueStream::Tasks,
                from_seq: 4,
                to_seq: 9,
            })
        );
        let counts = recount_counts(&[
            row(QueueStream::Tasks, "t-1", 1),
            row(QueueStream::Events, "t-1", 1),
            row(QueueStream::Events, "t-1", 2),
        ]);
        assert_eq!(counts["tasks"], 1);
        assert_eq!(counts["events"], 2);
        assert_eq!(counts["checkpoints"], 0);
    }
}
