//! PM-stack leg of Atlas continuous ingestion — slice E2
//! (#18760) of the continuous-ingestion design (#9097 §3/§8,
//! workstream E of #8983).
//!
//! The PM stack (sources inventory §1b) holds three
//! sub-sources with no Atlas connector: the projector's
//! Turso-backed projection (webhook intake, per-(repo,
//! stream) reconcile cursors, link registry and joined
//! views), the aggregator's own stores (dashboard comments,
//! decision events, render registry), and the boards layer
//! (Kaneo projects, `planning/roadmaps/*.md` files, and the
//! Grist mirror of those files). This module is that leg,
//! following the same shape as [`crate::github_comments`]
//! and the E1 queue leg: a source registration beside the
//! writer, a pure conversion from source rows to corpus
//! documents, and stored cursors that make every run
//! delta-only (#6028).
//!
//! The rules this module encodes, from #18760 and §1b:
//!
//! 1. **Reuse the projector's cursors, never re-poll
//!    GitHub.** Projector rows arrive already positioned by
//!    the projector's own per-(repo, stream) cursor; the leg
//!    stores that cursor and reads strictly past it.
//! 2. **Each sub-source keeps its natural cursor.**
//!    Aggregator store rows advance by `updated_at`;
//!    roadmap files advance by git commit. One cursor type
//!    ([`PmPosition`]) spells all three, and a cursor only
//!    ever moves forward for its kind.
//! 3. **A Grist-only row is a mirror, never a source
//!    object.** Mirror rows are excluded before any staging
//!    question — absence, not rejection — exactly as §1b
//!    rules ("a Grist-only row is seed/mirror, never
//!    truth"). They are counted on the plan so the exclusion
//!    is visible, never silent.
//! 4. **Internal tier.** PM rows default to the internal
//!    tier; a secret-tier row is held `secret-tier-held`
//!    (#6019 closed reason set), never staged.
//! 5. **Finalized only.** A row whose source state is not
//!    final is held, never staged half-done (design §3).
//! 6. **Delta-only, cursor advances last.** A stored cursor
//!    advances only after the run's batch manifest is
//!    durable (#6019 §6) — see
//!    [`PmLegPlan::advance_after_run`]. Re-running the same
//!    range stages nothing new.
//! 7. **Read-only.** The leg consumes a read path
//!    ([`PmReadSource`]); nothing here writes to the
//!    projector, the aggregator stores, or the boards.
//!
//! The leg's #6019 class is `reports` (design §3 table). It
//! creates and enables no schedule, timer or webhook;
//! turning schedules on stays gated on #7969.

use std::collections::BTreeMap;

use serde_json::{Value as Json, json};

use crate::shards::Tier;
use crate::sweep::{CandidateFacts, Measurements, RunOutcome, RunRequest, RunStatus, SourceClass};

/// The ingestion source class this leg registers under (the
/// #6019 class name for the PM-stack leg, design §3).
pub const PM_LEG_SOURCE_CLASS: &str = "reports";

/// The ingestion source id for the PM-stack source.
pub const PM_LEG_SOURCE_ID: &str = "pm-stack";

/// Schema stamped on every emitted PM record.
pub const PM_ROW_SCHEMA: &str = "atlas-pm-stack/v1";

/// One row of the ingestion source set: the PM-stack source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PmLegSourceRegistration {
    pub source_id: &'static str,
    pub source_class: &'static str,
    pub record_schema: &'static str,
    pub file_pattern: &'static str,
}

/// The PM-stack source registration.
pub fn pm_leg_source_registration() -> PmLegSourceRegistration {
    PmLegSourceRegistration {
        source_id: PM_LEG_SOURCE_ID,
        source_class: PM_LEG_SOURCE_CLASS,
        record_schema: PM_ROW_SCHEMA,
        file_pattern: "atlas-pm-stack-YYYY-MM-DD.jsonl",
    }
}

/// The registration's inclusion test: a record belongs to
/// the PM-stack source exactly when it is an
/// `atlas-pm-stack/v1` record.
pub fn record_included(record: &Json) -> bool {
    record.get("schema").and_then(Json::as_str) == Some(PM_ROW_SCHEMA)
}

/// Which PM sub-source a row came from (inventory §1b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PmSourceKind {
    /// The projector's projection (per-(repo, stream)
    /// cursors, link registry, joined views).
    Projector,
    /// An aggregator store (comments, decision events,
    /// render registry).
    AggregatorStore,
    /// A board object: a Kaneo task or a roadmap file row.
    Board,
}

impl PmSourceKind {
    /// All sub-sources, in inventory order.
    pub const ALL: [PmSourceKind; 3] = [
        PmSourceKind::Projector,
        PmSourceKind::AggregatorStore,
        PmSourceKind::Board,
    ];

    /// The sub-source spelling.
    pub fn as_str(&self) -> &'static str {
        match self {
            PmSourceKind::Projector => "projector",
            PmSourceKind::AggregatorStore => "aggregator-store",
            PmSourceKind::Board => "board",
        }
    }

    /// Parse the sub-source spelling, if it is one.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "projector" => Some(PmSourceKind::Projector),
            "aggregator-store" => Some(PmSourceKind::AggregatorStore),
            "board" => Some(PmSourceKind::Board),
            _ => None,
        }
    }
}

/// A row's position in its sub-source's natural cursor
/// order. The three spellings are never compared across
/// kinds: a cursor and the rows it bounds always share a
/// kind, and [`PmPosition::is_after`] is only meaningful
/// within one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PmPosition {
    /// Projector cursor value (the projector's own
    /// per-(repo, stream) sequence).
    Seq(u64),
    /// Aggregator `updated_at` timestamp (ISO-8601, so
    /// lexicographic order is chronological order).
    UpdatedAt(String),
    /// Git commit a roadmap file version belongs to.
    Commit(String),
}

impl PmPosition {
    /// The persisted spelling: `seq:<n>`, `at:<iso>`, or
    /// `commit:<sha>`.
    pub fn encode(&self) -> String {
        match self {
            PmPosition::Seq(seq) => format!("seq:{seq}"),
            PmPosition::UpdatedAt(at) => format!("at:{at}"),
            PmPosition::Commit(sha) => format!("commit:{sha}"),
        }
    }

    /// Parse the persisted spelling, if it is one.
    pub fn decode(s: &str) -> Option<Self> {
        if let Some(rest) = s.strip_prefix("seq:") {
            rest.parse().ok().map(PmPosition::Seq)
        } else if let Some(rest) = s.strip_prefix("at:") {
            Some(PmPosition::UpdatedAt(rest.to_string()))
        } else if let Some(rest) = s.strip_prefix("commit:") {
            Some(PmPosition::Commit(rest.to_string()))
        } else {
            None
        }
    }

    /// True when this position is strictly past `cursor`
    /// within the same kind: a newer seq, a later
    /// `updated_at`, or a different commit (a roadmap file's
    /// delta is exactly "the file changed in a commit the
    /// cursor has not recorded"). Mismatched kinds are
    /// never after — a kind change restarts the stream
    /// rather than silently skipping it, so the caller
    /// treats the row as delta and the stored cursor is
    /// replaced on advance.
    pub fn is_after(&self, cursor: &PmPosition) -> bool {
        match (self, cursor) {
            (PmPosition::Seq(a), PmPosition::Seq(b)) => a > b,
            (PmPosition::UpdatedAt(a), PmPosition::UpdatedAt(b)) => a > b,
            (PmPosition::Commit(a), PmPosition::Commit(b)) => a != b,
            _ => true,
        }
    }
}

/// One row read from a PM sub-source through the read path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PmRow {
    pub kind: PmSourceKind,
    /// The cursor stream this row belongs to: `owner/repo`
    /// plus stream for the projector (e.g.
    /// `developing-today/code/comments`), the store name for
    /// the aggregator (`comments`, `decision-events`,
    /// `render-registry`), the file path for a roadmap row.
    pub source: String,
    /// The row's identity within its source (link id,
    /// comment id, roadmap row key, …).
    pub item_id: String,
    pub position: PmPosition,
    /// True when the source says the row is final. Open
    /// rows are held, never staged.
    pub finalized: bool,
    /// The row's own classification, when recorded. `None`
    /// = the PM default, internal.
    pub tier: Option<Tier>,
    /// True for a Grist-only board row: a mirror of a
    /// roadmap file row, never a source object. Mirror rows
    /// are excluded before staging (rule 3).
    pub mirror_only: bool,
    /// The row's text payload, staged as the document body.
    pub text: String,
    /// Row size in bytes, for the sweep's per-item slot.
    pub bytes: u64,
}

impl PmRow {
    /// The classification the leg stages this row under:
    /// the row's own tier when recorded, else internal.
    pub fn effective_tier(&self) -> Tier {
        self.tier.unwrap_or(Tier::Internal)
    }

    /// True when the row is secret-tier (held
    /// `secret-tier-held`, never staged).
    pub fn is_secret_tier(&self) -> bool {
        self.effective_tier() == Tier::Secret
    }
}

/// The idempotent upsert key for a row: sub-source, source
/// stream and item id. A re-offered row lands on the same
/// key and, being content-addressed, rejects as a
/// duplicate rather than staging twice.
pub fn upsert_key(row: &PmRow) -> String {
    format!("{}:{}/{}", row.kind.as_str(), row.source, row.item_id)
}

/// The read path the leg consumes. Implementations read the
/// projector's views, the aggregator stores and the boards
/// read-only; the leg calls exactly this one method per
/// (kind, source) stream per run.
pub trait PmReadSource {
    /// Every row in one stream with position past `after`
    /// (all rows when `after` is `None`), in position order.
    fn read_delta(
        &self,
        kind: PmSourceKind,
        source: &str,
        after: Option<&PmPosition>,
    ) -> Vec<PmRow>;
}

/// An in-memory [`PmReadSource`] over fixture rows — the
/// fixture form every leg test uses, and the shape a
/// caller's projector/store-backed source mirrors.
#[derive(Debug, Clone, Default)]
pub struct FixturePmSource {
    pub rows: Vec<PmRow>,
}

impl PmReadSource for FixturePmSource {
    fn read_delta(
        &self,
        kind: PmSourceKind,
        source: &str,
        after: Option<&PmPosition>,
    ) -> Vec<PmRow> {
        self.rows
            .iter()
            .filter(|row| {
                row.kind == kind
                    && row.source == source
                    && after.is_none_or(|cursor| row.position.is_after(cursor))
            })
            .cloned()
            .collect()
    }
}

/// Stored cursors for the PM leg, one per (kind, source)
/// stream. A cursor is the position of the newest row a
/// completed run has staged in that stream; the next run
/// reads only rows past it. Cursors advance only via
/// [`PmLegPlan::advance_after_run`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PmCursors {
    streams: BTreeMap<String, String>,
}

fn cursor_key(kind: PmSourceKind, source: &str) -> String {
    format!("{}/{source}", kind.as_str())
}

impl PmCursors {
    /// An empty state: every stream reads from the
    /// beginning.
    pub fn new() -> Self {
        Self::default()
    }

    /// The stored cursor for one stream, if a run has
    /// completed there.
    pub fn get(&self, kind: PmSourceKind, source: &str) -> Option<PmPosition> {
        self.streams
            .get(&cursor_key(kind, source))
            .and_then(|encoded| PmPosition::decode(encoded))
    }

    /// Advance one stream's cursor to `position` if that is
    /// past the stored value. Returns true when it moved.
    /// A same-position or older offer never moves it.
    pub fn observe(&mut self, kind: PmSourceKind, source: &str, position: &PmPosition) -> bool {
        let newer = match self.get(kind, source) {
            None => true,
            Some(current) => position.is_after(&current) && *position != current,
        };
        if newer {
            self.streams
                .insert(cursor_key(kind, source), position.encode());
        }
        newer
    }

    /// The delta a run must stage from `rows`: exactly the
    /// non-mirror rows past their stream's stored cursor
    /// (all of them when no cursor exists).
    pub fn select_delta<'a>(&self, rows: &'a [PmRow]) -> Vec<&'a PmRow> {
        rows.iter()
            .filter(|row| !row.mirror_only)
            .filter(|row| match self.get(row.kind, &row.source) {
                None => true,
                Some(cursor) => row.position.is_after(&cursor),
            })
            .collect()
    }

    /// Serialise the state as the JSON the sweep persists
    /// between runs.
    pub fn to_json(&self) -> Json {
        json!({ "streams": self.streams })
    }

    /// Load state persisted by [`PmCursors::to_json`];
    /// malformed state yields an empty state rather than a
    /// guess, so a corrupt file restarts the sweep instead
    /// of silently skipping rows.
    pub fn from_json(value: &Json) -> Self {
        let mut state = PmCursors::new();
        if let Some(streams) = value.get("streams").and_then(Json::as_object) {
            for (key, encoded) in streams {
                if let Some(encoded) = encoded.as_str()
                    && PmPosition::decode(encoded).is_some()
                {
                    state.streams.insert(key.clone(), encoded.to_string());
                }
            }
        }
        state
    }
}

/// One staged PM row as a searchable corpus document.
/// `text` carries the row's sub-source, stream and position
/// ahead of the payload, plus the provenance mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PmDocument {
    pub kind: PmSourceKind,
    pub source: String,
    pub item_id: String,
    pub position: String,
    pub upsert_key: String,
    pub tier: Tier,
    pub provenance: String,
    pub text: String,
}

/// The provenance mark for a staged row:
/// `pm-stack/<source> <upsert key> observed <date>`.
pub fn provenance_mark(row: &PmRow, observed_date: &str) -> String {
    format!(
        "pm-stack/{} {} observed {}",
        row.source,
        upsert_key(row),
        observed_date
    )
}

/// Build the corpus document for one row. `observed_date`
/// is the extraction date (`YYYY-MM-DD`) stamped into the
/// provenance mark.
pub fn row_document(row: &PmRow, observed_date: &str) -> PmDocument {
    let provenance = provenance_mark(row, observed_date);
    let text = format!(
        "[{provenance}]\n\
         source: {kind} {source} · item {item} · position {position}\n\
         tier: {tier}\n\
         {body}",
        kind = row.kind.as_str(),
        source = row.source,
        item = row.item_id,
        position = row.position.encode(),
        tier = row.effective_tier().name(),
        body = row.text,
    );
    PmDocument {
        kind: row.kind,
        source: row.source.clone(),
        item_id: row.item_id.clone(),
        position: row.position.encode(),
        upsert_key: upsert_key(row),
        tier: row.effective_tier(),
        provenance,
        text,
    }
}

/// Serialise a document as the schema-stamped JSONL record
/// the corpus files carry.
pub fn document_to_record(doc: &PmDocument) -> Json {
    json!({
        "schema": PM_ROW_SCHEMA,
        "kind": doc.kind.as_str(),
        "source": doc.source,
        "item_id": doc.item_id,
        "position": doc.position,
        "upsert_key": doc.upsert_key,
        "tier": doc.tier.name(),
        "provenance": doc.provenance,
        "text": doc.text,
    })
}

/// Parse a record back into a document; `None` for records
/// the inclusion test rejects or that lack required
/// fields.
pub fn document_from_record(record: &Json) -> Option<PmDocument> {
    if !record_included(record) {
        return None;
    }
    Some(PmDocument {
        kind: PmSourceKind::parse(record.get("kind")?.as_str()?)?,
        source: record.get("source")?.as_str()?.to_string(),
        item_id: record.get("item_id")?.as_str()?.to_string(),
        position: record.get("position")?.as_str()?.to_string(),
        upsert_key: record.get("upsert_key")?.as_str()?.to_string(),
        tier: Tier::parse(record.get("tier")?.as_str()?)?,
        provenance: record.get("provenance")?.as_str()?.to_string(),
        text: record.get("text")?.as_str()?.to_string(),
    })
}

/// The sweep facts for one row, in the shape
/// [`crate::sweep::filter_candidate`] consumes for the leg's
/// class (`reports`): secret-tier rows are held
/// `secret-tier-held` before any staging question, and an
/// unfinalized row is a partial write — held, never staged.
/// Mirror rows never reach this function; the plan builder
/// excludes them (rule 3).
pub fn row_facts(row: &PmRow, observed_date: &str) -> CandidateFacts {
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

/// One leg run, planned: the `run-once` request for the
/// leg's class plus the cursor bookkeeping the design
/// fixes — the positions the run may advance to once its
/// manifest is durable, and how many mirror rows it
/// excluded.
#[derive(Debug, Clone)]
pub struct PmLegPlan {
    pub request: RunRequest,
    /// Newest position offered per stream in this run; the
    /// stored cursor may advance to exactly these values,
    /// and only after the run completes.
    pub cursor_after: BTreeMap<String, PmPosition>,
    /// Grist-only mirror rows excluded from this run
    /// (rule 3). Counted, never staged, never rejected.
    pub mirrors_excluded: u64,
}

impl PmLegPlan {
    /// Advance `cursors` to this plan's positions — only
    /// when the run completed, which is the caller's proof
    /// that the batch manifest is durable (#6019 §6). Any
    /// other status leaves every cursor untouched, so the
    /// range is re-offered whole by the next run.
    pub fn advance_after_run(&self, cursors: &mut PmCursors, outcome: &RunOutcome) -> bool {
        if outcome.status != RunStatus::Completed {
            return false;
        }
        for (key, position) in &self.cursor_after {
            let Some((kind_name, source)) = key.split_once('/') else {
                continue;
            };
            let Some(kind) = PmSourceKind::parse(kind_name) else {
                continue;
            };
            cursors.observe(kind, source, position);
        }
        true
    }
}

/// Build the leg's `run-once` request for its class from
/// the delta `source` offers over `streams` (the (kind,
/// source) pairs to read), starting from the stored
/// cursors. The returned plan is what `atlas-sweep
/// run-once` consumes (its `request` field, serialised)
/// and what advances the cursors after a completed run.
#[allow(clippy::too_many_arguments)]
pub fn build_run_once_plan(
    source: &dyn PmReadSource,
    cursors: &PmCursors,
    streams: &[(PmSourceKind, &str)],
    host: &str,
    run_id: &str,
    batch_id: &str,
    at: &str,
    now_unix: u64,
    observed_date: &str,
    measurements: Measurements,
) -> PmLegPlan {
    let mut candidates = Vec::new();
    let mut cursor_after: BTreeMap<String, PmPosition> = BTreeMap::new();
    let mut mirrors_excluded = 0;
    for (kind, source_name) in streams {
        let cursor = cursors.get(*kind, source_name);
        let rows = source.read_delta(*kind, source_name, cursor.as_ref());
        for row in &rows {
            if row.mirror_only {
                mirrors_excluded += 1;
                continue;
            }
            candidates.push(row_facts(row, observed_date));
            let key = cursor_key(*kind, source_name);
            match cursor_after.get(&key) {
                Some(current) if !row.position.is_after(current) => {}
                _ => {
                    cursor_after.insert(key, row.position.clone());
                }
            }
        }
    }
    PmLegPlan {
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
        cursor_after,
        mirrors_excluded,
    }
}

/// The dry run: what a run over `rows` from `cursors`
/// would stage, hold or exclude, as printable lines. Pure
/// — it reads no store, writes nothing and advances no
/// cursor.
pub fn dry_run(rows: &[PmRow], cursors: &PmCursors, observed_date: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for row in rows {
        if row.mirror_only {
            lines.push(format!(
                "exclude mirror-only {} (Grist mirror, not a source object)",
                upsert_key(row)
            ));
            continue;
        }
        let past = match cursors.get(row.kind, &row.source) {
            None => true,
            Some(cursor) => row.position.is_after(&cursor),
        };
        if !past {
            continue;
        }
        let facts = row_facts(row, observed_date);
        let verdict = if row.is_secret_tier() {
            "hold secret-tier-held"
        } else if !row.finalized {
            "hold not-finalized"
        } else {
            "stage"
        };
        lines.push(format!(
            "{verdict} {} ({} {}, {} bytes)",
            facts.source_ref,
            row.kind.as_str(),
            row.position.encode(),
            row.bytes
        ));
    }
    if lines.is_empty() {
        lines.push("stage nothing: no delta rows".to_string());
    }
    lines
}

/// The leg-side recount for the runbook's PM steps (steps
/// 3 and 5): per-stream row counts over the rows a read
/// offered, keyed by cursor stream. A count is only ever a
/// count of rows actually read — never carried forward
/// from a prior census.
pub fn recount_counts(rows: &[PmRow]) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for row in rows {
        if row.mirror_only {
            continue;
        }
        *counts.entry(cursor_key(row.kind, &row.source)).or_insert(0) += 1;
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

    fn projector_row(item: &str, seq: u64) -> PmRow {
        PmRow {
            kind: PmSourceKind::Projector,
            source: "developing-today/code/comments".to_string(),
            item_id: item.to_string(),
            position: PmPosition::Seq(seq),
            finalized: true,
            tier: None,
            mirror_only: false,
            text: format!("projected comment {item}"),
            bytes: 96,
        }
    }

    fn store_row(item: &str, at: &str) -> PmRow {
        PmRow {
            kind: PmSourceKind::AggregatorStore,
            source: "decision-events".to_string(),
            item_id: item.to_string(),
            position: PmPosition::UpdatedAt(at.to_string()),
            finalized: true,
            tier: None,
            mirror_only: false,
            text: format!("decision event {item}"),
            bytes: 64,
        }
    }

    fn board_row(item: &str, commit: &str, mirror_only: bool) -> PmRow {
        PmRow {
            kind: PmSourceKind::Board,
            source: "planning/roadmaps/pm-stack.md".to_string(),
            item_id: item.to_string(),
            position: PmPosition::Commit(commit.to_string()),
            finalized: true,
            tier: None,
            mirror_only,
            text: format!("roadmap row {item}"),
            bytes: 48,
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
        let dir =
            std::env::temp_dir().join(format!("atlas-pm-leg-test-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp state dir");
        dir
    }

    #[test]
    fn registration_names_the_source() {
        let reg = pm_leg_source_registration();
        assert_eq!(reg.source_id, "pm-stack");
        assert_eq!(reg.source_class, "reports");
        assert_eq!(reg.record_schema, PM_ROW_SCHEMA);
    }

    #[test]
    fn positions_encode_round_trip_and_compare_within_kind() {
        for pos in [
            PmPosition::Seq(7),
            PmPosition::UpdatedAt("2026-12-03T00:00:00Z".to_string()),
            PmPosition::Commit("abc123".to_string()),
        ] {
            assert_eq!(PmPosition::decode(&pos.encode()), Some(pos));
        }
        assert!(PmPosition::Seq(8).is_after(&PmPosition::Seq(7)));
        assert!(!PmPosition::Seq(7).is_after(&PmPosition::Seq(7)));
        assert!(
            PmPosition::UpdatedAt("2026-12-04T00:00:00Z".to_string())
                .is_after(&PmPosition::UpdatedAt("2026-12-03T00:00:00Z".to_string()))
        );
        // A roadmap file's delta is a commit the cursor has
        // not recorded; the same commit is no delta.
        assert!(
            PmPosition::Commit("def456".to_string())
                .is_after(&PmPosition::Commit("abc123".to_string()))
        );
        assert!(
            !PmPosition::Commit("abc123".to_string())
                .is_after(&PmPosition::Commit("abc123".to_string()))
        );
        assert_eq!(PmPosition::decode("bogus:1"), None);
    }

    #[test]
    fn upsert_keys_name_kind_source_and_item() {
        assert_eq!(
            upsert_key(&projector_row("c-1", 1)),
            "projector:developing-today/code/comments/c-1"
        );
        assert_eq!(
            upsert_key(&store_row("d-1", "2026-12-03T00:00:00Z")),
            "aggregator-store:decision-events/d-1"
        );
    }

    /// Oracle: the §2 filter over the leg's facts — a
    /// finalized internal row accepts, an unfinalized row
    /// holds with no reason code, and a secret-tier row
    /// holds `secret-tier-held` even when finalized.
    #[test]
    fn filter_holds_open_and_secret_rows_and_accepts_finalized() {
        let landed = HashSet::new();
        let done = projector_row("c-1", 1);
        assert_eq!(done.effective_tier(), Tier::Internal);
        assert_eq!(
            filter_candidate(
                SourceClass::Reports,
                &row_facts(&done, "2026-12-03"),
                &landed
            ),
            FilterOutcome::Accept
        );
        let mut open = projector_row("c-2", 2);
        open.finalized = false;
        assert_eq!(
            filter_candidate(
                SourceClass::Reports,
                &row_facts(&open, "2026-12-03"),
                &landed
            ),
            FilterOutcome::Hold(None)
        );
        let mut secret = store_row("d-1", "2026-12-03T00:00:00Z");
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
        let doc = row_document(&projector_row("c-9", 42), "2026-12-03");
        assert_eq!(
            doc.provenance,
            "pm-stack/developing-today/code/comments projector:developing-today/code/comments/c-9 observed 2026-12-03"
        );
        assert!(
            doc.text
                .contains("source: projector developing-today/code/comments")
        );
        assert!(doc.text.contains("position seq:42"));
        assert!(doc.text.contains("tier: internal"));
        let record = document_to_record(&doc);
        assert!(record_included(&record));
        assert_eq!(document_from_record(&record), Some(doc));
        let other = json!({ "schema": "atlas-fleet-queue/v1" });
        assert!(!record_included(&other));
        assert_eq!(document_from_record(&other), None);
    }

    #[test]
    fn cursors_select_only_delta_and_mirrors_are_absent() {
        let mut cursors = PmCursors::new();
        let rows = vec![
            projector_row("c-1", 1),
            projector_row("c-2", 2),
            board_row("r-1", "abc123", false),
            board_row("r-1", "abc123", true),
        ];
        // No cursor: every non-mirror row is delta; the
        // Grist-only row is absent, not a candidate.
        assert_eq!(cursors.select_delta(&rows).len(), 3);
        assert!(cursors.observe(
            PmSourceKind::Projector,
            "developing-today/code/comments",
            &PmPosition::Seq(1)
        ));
        assert!(!cursors.observe(
            PmSourceKind::Projector,
            "developing-today/code/comments",
            &PmPosition::Seq(1)
        ));
        let delta = cursors.select_delta(&rows);
        assert_eq!(delta.len(), 2);
        assert!(delta.iter().all(|row| !row.mirror_only));
        let loaded = PmCursors::from_json(&cursors.to_json());
        assert_eq!(loaded, cursors);
        assert_eq!(
            PmCursors::from_json(&json!({ "streams": 42 })),
            PmCursors::new()
        );
    }

    /// Oracle: a fixture run through the sweep core stages
    /// the finalized rows of all three sub-sources, holds
    /// the secret row, excludes the mirror row from the
    /// manifest entirely, and — once its cursors advance —
    /// a replay of the same range stages nothing new.
    #[test]
    fn fixture_run_stages_delta_and_replay_stages_nothing() {
        let dir = temp_state_dir("replay");
        let source = FixturePmSource {
            rows: vec![
                projector_row("c-1", 1),
                {
                    let mut secret = projector_row("c-2", 2);
                    secret.tier = Some(Tier::Secret);
                    secret
                },
                store_row("d-1", "2026-12-03T00:00:00Z"),
                board_row("r-1", "abc123", false),
                board_row("r-1", "abc123", true),
            ],
        };
        let streams = [
            (PmSourceKind::Projector, "developing-today/code/comments"),
            (PmSourceKind::AggregatorStore, "decision-events"),
            (PmSourceKind::Board, "planning/roadmaps/pm-stack.md"),
        ];
        let mut cursors = PmCursors::new();
        let plan = build_run_once_plan(
            &source,
            &cursors,
            &streams,
            "fixture-host",
            "run-1",
            "batch-1",
            "2026-12-03T00:00:00Z",
            1_000,
            "2026-12-03",
            generous_measurements(),
        );
        assert_eq!(plan.mirrors_excluded, 1);
        assert_eq!(plan.request.candidates.len(), 4);
        let outcome = run_once(&dir, &plan.request).expect("run");
        assert_eq!(outcome.status, RunStatus::Completed);
        let report = outcome.report.as_ref().expect("report row");
        assert_eq!(report.items_accepted, 3);
        assert_eq!(report.items_held, 1);
        assert!(outcome.records.iter().all(|record| {
            record.source_ref != "board:planning/roadmaps/pm-stack.md/r-1"
                || record.outcome == "accepted"
        }));
        assert!(plan.advance_after_run(&mut cursors, &outcome));
        assert_eq!(
            cursors.get(PmSourceKind::Board, "planning/roadmaps/pm-stack.md"),
            Some(PmPosition::Commit("abc123".to_string()))
        );

        let replay = build_run_once_plan(
            &source,
            &cursors,
            &streams,
            "fixture-host",
            "run-2",
            "batch-2",
            "2026-12-03T00:15:00Z",
            2_000,
            "2026-12-03",
            generous_measurements(),
        );
        assert!(replay.request.candidates.is_empty());
        // The replay reads nothing at all: the read path
        // offers only rows past the stored cursors, so the
        // mirror row is not re-read and not re-counted. Its
        // exclusion was counted on the run that read it
        // (mirrors_excluded == 1 above).
        assert_eq!(replay.mirrors_excluded, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Oracle: a run that does not complete advances no
    /// cursor, so its range is re-offered whole.
    #[test]
    fn uncompleted_run_advances_no_cursor() {
        let dir = temp_state_dir("paused");
        crate::sweep::pause_class(&dir, SourceClass::Reports, "fixture-host").expect("pause");
        let source = FixturePmSource {
            rows: vec![projector_row("c-1", 1)],
        };
        let mut cursors = PmCursors::new();
        let plan = build_run_once_plan(
            &source,
            &cursors,
            &[(PmSourceKind::Projector, "developing-today/code/comments")],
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
            cursors.get(PmSourceKind::Projector, "developing-today/code/comments"),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dry_run_prints_stage_holds_and_mirror_exclusions() {
        let mut cursors = PmCursors::new();
        cursors.observe(
            PmSourceKind::Projector,
            "developing-today/code/comments",
            &PmPosition::Seq(1),
        );
        let rows = vec![
            projector_row("c-1", 1),
            projector_row("c-2", 2),
            board_row("r-1", "abc123", true),
        ];
        let before = cursors.clone();
        let lines = dry_run(&rows, &cursors, "2026-12-03");
        assert_eq!(lines.len(), 2, "boundary row prints nothing: {lines:?}");
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("stage projector:"))
        );
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("exclude mirror-only"))
        );
        assert_eq!(cursors, before, "dry run must not advance cursors");
    }

    #[test]
    fn recount_counts_per_stream_and_skips_mirrors() {
        let counts = recount_counts(&[
            projector_row("c-1", 1),
            projector_row("c-2", 2),
            store_row("d-1", "2026-12-03T00:00:00Z"),
            board_row("r-1", "abc123", true),
        ]);
        assert_eq!(counts["projector/developing-today/code/comments"], 2);
        assert_eq!(counts["aggregator-store/decision-events"], 1);
        assert!(!counts.contains_key("board/planning/roadmaps/pm-stack.md"));
    }
}
