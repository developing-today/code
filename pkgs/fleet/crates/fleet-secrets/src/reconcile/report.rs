//! Ledger-derived run history, reports and mirrored run summaries
//! (reconciliation step 11, the REC-08 reporting slice; plan:
//! `planning/plans/fleet-reconciliation-9159.md`, spec §21.2).
//!
//! Everything here is a pure fold over the canonical journal events:
//! - [`fold_runs`] gives each run's exact counts. Summary counters
//!   are never kept separately, so they always agree with the event
//!   rows (P12).
//! - [`item_history`] and [`diff_runs`] answer `history <ref>` and
//!   `diff --run A --run B` from the same events.
//! - A run summary is a deterministic document named
//!   `fleet.sync.run.<UTC-date>.<run-id>` ([`summary_name`]). Events
//!   about summary items are exempt from every count and never make
//!   a summary due, so mirroring summaries cannot start a recursive
//!   summary storm (FI21).
//! - [`layout`] fits a summary into a destination's note budget. A
//!   summary that does not fit spills into named, digest-indexed
//!   sidecars; it is never truncated.
//! - [`mirror_summary`] upserts the summary by its deterministic name
//!   into each store and verifies it by reading it back. A retry
//!   therefore leaves exactly one logical summary per run per store,
//!   and only a summary every store verified counts as mirrored. A
//!   failed store gives a partial result, never a false dual
//!   receipt.
//!
//! Summary text uses an allowlist: run IDs, event IDs, event kinds,
//! logical item IDs and counts. Store failures are kept as a
//! classification only; their raw messages never reach a report
//! (FI22). This module performs no real store writes: [`SummaryStore`]
//! is the port, and its in-memory fake is synthetic only.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use sha2::{Digest, Sha256};

use crate::reconcile::contract::{EventKind, EventRecord};

/// The plan step that owns this module.
pub const OWNING_STEP: u32 = 11;

/// The name prefix of every run-summary item.
pub const SUMMARY_PREFIX: &str = "fleet.sync.run.";

/// The scheme of a permanent ledger reference.
pub const LEDGER_SCHEME: &str = "ledger://";

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn is_utc_date(date: &str) -> bool {
    let b = date.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

fn is_opaque(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// The deterministic summary name for one run, or `None` when the
/// date is not `YYYY-MM-DD` or the run ID is not an opaque reference.
pub fn summary_name(utc_date: &str, run_id: &str) -> Option<String> {
    if !is_utc_date(utc_date) || !is_opaque(run_id) {
        return None;
    }
    let name = format!("{SUMMARY_PREFIX}{utc_date}.{run_id}");
    is_opaque(&name).then_some(name)
}

/// Whether a logical item ID names a run-summary item (or one of its
/// sidecars). Events about such items are exempt from every count.
pub fn is_summary_item(item: &str) -> bool {
    item.starts_with(SUMMARY_PREFIX)
}

fn is_exempt(event: &EventRecord) -> bool {
    event
        .item
        .as_ref()
        .is_some_and(|i| is_summary_item(i.as_str()))
}

// ---------------------------------------------------------------
// The ledger fold
// ---------------------------------------------------------------

/// Per-kind event counts of one run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunCounts {
    pub events: u64,
    pub observed: u64,
    pub plans_approved: u64,
    pub history_intents: u64,
    pub history_created: u64,
    pub history_verified: u64,
    pub write_intents: u64,
    pub writes_accepted: u64,
    pub readbacks_verified: u64,
    pub items_checkpointed: u64,
    pub outbox_delivered: u64,
}

/// One run, folded from the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    pub run_id: String,
    pub counts: RunCounts,
    /// The run journaled `run_completed`.
    pub completed: bool,
    /// Items this run checkpointed.
    pub checkpointed: BTreeSet<String>,
    /// Items with a write intent in this run and no verified
    /// readback after it in this run: unknown outcomes, never
    /// counted as failures or successes.
    pub unresolved: BTreeSet<String>,
    /// This run's (non-exempt) event IDs, in ledger order.
    pub event_ids: Vec<String>,
}

impl RunSummary {
    fn new(run_id: &str) -> RunSummary {
        RunSummary {
            run_id: run_id.to_string(),
            counts: RunCounts::default(),
            completed: false,
            checkpointed: BTreeSet::new(),
            unresolved: BTreeSet::new(),
            event_ids: Vec::new(),
        }
    }

    /// SHA-256 over the run's event IDs: a reader can check the
    /// summary against the ledger.
    pub fn ledger_digest(&self) -> String {
        let mut s = String::from("fleet-recon-run-events/1\n");
        for id in &self.event_ids {
            s.push_str(&format!("{}:{id}\n", id.len()));
        }
        sha256_hex(s.as_bytes())
    }

    /// The concise human line, from actual counts only.
    pub fn human_line(&self) -> String {
        let c = &self.counts;
        format!(
            "{}: {} write intents, {} accepted, {} verified, {} checkpointed, {} unresolved, {} history verified; {}",
            self.run_id,
            c.write_intents,
            c.writes_accepted,
            c.readbacks_verified,
            c.items_checkpointed,
            self.unresolved.len(),
            c.history_verified,
            if self.completed {
                "run completed"
            } else {
                "run incomplete"
            }
        )
    }

    /// The full summary text: header, ledger reference, counts and
    /// one line per event. Allowlisted content only.
    pub fn render(&self, journal_id: &str, events: &[EventRecord]) -> String {
        let c = &self.counts;
        let mut out = String::new();
        out.push_str(&format!("summary: {}\n", self.human_line()));
        out.push_str(&format!(
            "ledger: {LEDGER_SCHEME}{journal_id}/{}\n",
            self.run_id
        ));
        out.push_str(&format!("ledger-digest: {}\n", self.ledger_digest()));
        out.push_str(&format!(
            "counts: events={} observed={} plans_approved={} history_intents={} history_created={} history_verified={} write_intents={} writes_accepted={} readbacks_verified={} items_checkpointed={} outbox_delivered={}\n",
            c.events,
            c.observed,
            c.plans_approved,
            c.history_intents,
            c.history_created,
            c.history_verified,
            c.write_intents,
            c.writes_accepted,
            c.readbacks_verified,
            c.items_checkpointed,
            c.outbox_delivered
        ));
        for item in &self.unresolved {
            out.push_str(&format!("unresolved: {item}\n"));
        }
        for e in events
            .iter()
            .filter(|e| e.run_id == self.run_id && !is_exempt(e))
        {
            let item = e.item.as_ref().map_or("-", |i| i.as_str());
            out.push_str(&format!(
                "event: {} {} {item}\n",
                e.event_id,
                e.kind.as_str()
            ));
        }
        out
    }
}

/// Fold every run in the ledger. Events about summary items are
/// skipped entirely.
pub fn fold_runs(events: &[EventRecord]) -> BTreeMap<String, RunSummary> {
    let mut runs: BTreeMap<String, RunSummary> = BTreeMap::new();
    let mut open_intents: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for e in events.iter().filter(|e| !is_exempt(e)) {
        let run = runs
            .entry(e.run_id.clone())
            .or_insert_with(|| RunSummary::new(&e.run_id));
        run.counts.events += 1;
        run.event_ids.push(e.event_id.clone());
        let item = e.item.as_ref().map(|i| i.as_str().to_string());
        let intents = open_intents.entry(e.run_id.clone()).or_default();
        match e.kind {
            EventKind::RunCreated => {}
            EventKind::ItemObserved => run.counts.observed += 1,
            EventKind::PlanApproved => run.counts.plans_approved += 1,
            EventKind::HistoryIntent => run.counts.history_intents += 1,
            EventKind::HistoryCreated => run.counts.history_created += 1,
            EventKind::HistoryVerified => run.counts.history_verified += 1,
            EventKind::WriteIntent => {
                run.counts.write_intents += 1;
                if let Some(item) = item {
                    intents.insert(item);
                }
            }
            EventKind::WriteAccepted => run.counts.writes_accepted += 1,
            EventKind::ReadbackVerified => {
                run.counts.readbacks_verified += 1;
                if let Some(item) = item {
                    intents.remove(&item);
                }
            }
            EventKind::ItemCheckpointed => {
                run.counts.items_checkpointed += 1;
                if let Some(item) = item {
                    run.checkpointed.insert(item);
                }
            }
            EventKind::OutboxDelivered => run.counts.outbox_delivered += 1,
            EventKind::RunCompleted => run.completed = true,
        }
    }
    for (run_id, intents) in open_intents {
        if let Some(run) = runs.get_mut(&run_id) {
            run.unresolved = intents;
        }
    }
    runs
}

/// One ledger line about an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLine {
    pub event_id: String,
    pub run_id: String,
    pub kind: EventKind,
}

/// `history <ref>`: every ledger event about `item`, in order.
pub fn item_history(events: &[EventRecord], item: &str) -> Vec<HistoryLine> {
    events
        .iter()
        .filter(|e| e.item.as_ref().is_some_and(|i| i.as_str() == item))
        .map(|e| HistoryLine {
            event_id: e.event_id.clone(),
            run_id: e.run_id.clone(),
            kind: e.kind,
        })
        .collect()
}

/// `diff --run A --run B`, over checkpointed and unresolved items.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunDiff {
    pub checkpointed_only_in_a: BTreeSet<String>,
    pub checkpointed_only_in_b: BTreeSet<String>,
    /// Unresolved in A, checkpointed in B.
    pub resolved_by_b: BTreeSet<String>,
    /// Unresolved in B but not in A.
    pub newly_unresolved_in_b: BTreeSet<String>,
}

pub fn diff_runs(a: &RunSummary, b: &RunSummary) -> RunDiff {
    RunDiff {
        checkpointed_only_in_a: a
            .checkpointed
            .difference(&b.checkpointed)
            .cloned()
            .collect(),
        checkpointed_only_in_b: b
            .checkpointed
            .difference(&a.checkpointed)
            .cloned()
            .collect(),
        resolved_by_b: a
            .unresolved
            .intersection(&b.checkpointed)
            .cloned()
            .collect(),
        newly_unresolved_in_b: b.unresolved.difference(&a.unresolved).cloned().collect(),
    }
}

/// Runs that need a summary: runs with at least one non-exempt
/// event and no summary yet. Summary-only activity never makes a
/// summary due.
pub fn summaries_due(events: &[EventRecord], summarized: &BTreeSet<String>) -> Vec<String> {
    fold_runs(events)
        .into_keys()
        .filter(|run| !summarized.contains(run))
        .collect()
}

/// `report`: totals over the given runs, from their folds.
pub fn report(runs: &BTreeMap<String, RunSummary>) -> RunCounts {
    let mut total = RunCounts::default();
    for r in runs.values() {
        let c = &r.counts;
        total.events += c.events;
        total.observed += c.observed;
        total.plans_approved += c.plans_approved;
        total.history_intents += c.history_intents;
        total.history_created += c.history_created;
        total.history_verified += c.history_verified;
        total.write_intents += c.write_intents;
        total.writes_accepted += c.writes_accepted;
        total.readbacks_verified += c.readbacks_verified;
        total.items_checkpointed += c.items_checkpointed;
        total.outbox_delivered += c.outbox_delivered;
    }
    total
}

// ---------------------------------------------------------------
// Layout: note budget and sidecars
// ---------------------------------------------------------------

/// One spilled part of a summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sidecar {
    pub name: String,
    pub body: String,
    pub sha256: String,
}

/// A summary laid out for a note budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryDocument {
    pub name: String,
    pub note: String,
    pub sidecars: Vec<Sidecar>,
}

impl SummaryDocument {
    /// The full summary text, rebuilt from the note and sidecars.
    pub fn full_text(&self) -> String {
        if self.sidecars.is_empty() {
            return self.note.clone();
        }
        self.sidecars.iter().map(|s| s.body.as_str()).collect()
    }
}

/// Why a summary cannot be laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutError {
    /// Even the sidecar index does not fit the note budget.
    BudgetTooSmall,
    InvalidName,
}

fn split_at_budget(text: &str, budget: usize) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if current.len() + ch.len_utf8() > budget {
            parts.push(std::mem::take(&mut current));
        }
        current.push(ch);
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

/// The sidecar name for part `k` of `n`.
pub fn sidecar_name(summary: &str, k: usize, n: usize) -> String {
    format!("{summary}.sidecar.{k}-of-{n}")
}

/// Fit `full_text` into a note of at most `budget` bytes. If it does
/// not fit, the note holds the first summary line and a digest index
/// of sidecars, each at most `budget` bytes, that together hold the
/// whole text. Nothing is truncated.
pub fn layout(name: &str, full_text: &str, budget: usize) -> Result<SummaryDocument, LayoutError> {
    if !is_summary_item(name) || !is_opaque(name) {
        return Err(LayoutError::InvalidName);
    }
    if full_text.len() <= budget {
        return Ok(SummaryDocument {
            name: name.to_string(),
            note: full_text.to_string(),
            sidecars: Vec::new(),
        });
    }
    if budget == 0 {
        return Err(LayoutError::BudgetTooSmall);
    }
    let parts = split_at_budget(full_text, budget);
    let n = parts.len();
    let sidecars: Vec<Sidecar> = parts
        .into_iter()
        .enumerate()
        .map(|(i, body)| Sidecar {
            name: sidecar_name(name, i + 1, n),
            sha256: sha256_hex(body.as_bytes()),
            body,
        })
        .collect();
    let mut note = String::new();
    if let Some(first) = full_text.lines().next() {
        note.push_str(first);
        note.push('\n');
    }
    note.push_str(&format!(
        "spilled: {} bytes in {n} sidecars, sha256 {}\n",
        full_text.len(),
        sha256_hex(full_text.as_bytes())
    ));
    for s in &sidecars {
        note.push_str(&format!(
            "sidecar: {} {} {}\n",
            s.name,
            s.body.len(),
            s.sha256
        ));
    }
    if note.len() > budget {
        return Err(LayoutError::BudgetTooSmall);
    }
    Ok(SummaryDocument {
        name: name.to_string(),
        note,
        sidecars,
    })
}

// ---------------------------------------------------------------
// Mirroring
// ---------------------------------------------------------------

/// A store failure, as a classification only. Raw provider messages
/// are never carried (FI22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreFailure {
    /// No answer in time: the write may or may not have landed.
    Timeout,
    Unavailable,
    /// The body exceeds the store's note budget.
    TooLarge,
}

/// A summary destination: one authorized store. Items are addressed
/// by their deterministic name, so a repeated upsert replaces the
/// same logical item instead of adding one.
pub trait SummaryStore {
    /// The largest note body the store accepts, in bytes.
    fn note_budget(&self) -> usize;
    fn upsert(&self, name: &str, body: &str) -> Result<(), StoreFailure>;
    fn read(&self, name: &str) -> Result<Option<String>, StoreFailure>;
}

/// Why one store's mirror is not verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorFailure {
    Write(StoreFailure),
    Readback(StoreFailure),
    /// The read-back body differs from what was written, or is gone.
    Mismatch,
}

/// One store's result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorOutcome {
    Verified,
    Failed(MirrorFailure),
}

/// The result of mirroring one summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorReport {
    pub name: String,
    pub stores: BTreeMap<String, MirrorOutcome>,
}

impl MirrorReport {
    /// Verified only when every store verified the readback.
    pub fn is_verified(&self) -> bool {
        !self.stores.is_empty() && self.stores.values().all(|o| *o == MirrorOutcome::Verified)
    }

    /// The stores that verified.
    pub fn verified_stores(&self) -> BTreeSet<String> {
        self.stores
            .iter()
            .filter(|(_, o)| **o == MirrorOutcome::Verified)
            .map(|(s, _)| s.clone())
            .collect()
    }
}

fn mirror_one(doc: &SummaryDocument, store: &dyn SummaryStore) -> MirrorOutcome {
    let budget = store.note_budget();
    if doc.note.len() > budget || doc.sidecars.iter().any(|s| s.body.len() > budget) {
        return MirrorOutcome::Failed(MirrorFailure::Write(StoreFailure::TooLarge));
    }
    // Sidecars first, so the note never indexes a missing part.
    let bodies = doc
        .sidecars
        .iter()
        .map(|s| (s.name.as_str(), s.body.as_str()))
        .chain(std::iter::once((doc.name.as_str(), doc.note.as_str())));
    for (name, body) in bodies.clone() {
        if let Err(e) = store.upsert(name, body) {
            return MirrorOutcome::Failed(MirrorFailure::Write(e));
        }
    }
    for (name, body) in bodies {
        match store.read(name) {
            Ok(Some(read)) if read == body => {}
            Ok(_) => return MirrorOutcome::Failed(MirrorFailure::Mismatch),
            Err(e) => return MirrorOutcome::Failed(MirrorFailure::Readback(e)),
        }
    }
    // The sidecar digests in the note match what was read back.
    for s in &doc.sidecars {
        if sha256_hex(s.body.as_bytes()) != s.sha256 {
            return MirrorOutcome::Failed(MirrorFailure::Mismatch);
        }
    }
    MirrorOutcome::Verified
}

/// Mirror a laid-out summary to every store and verify each by
/// readback. Retrying is safe: names are deterministic.
pub fn mirror_summary(doc: &SummaryDocument, stores: &[(&str, &dyn SummaryStore)]) -> MirrorReport {
    MirrorReport {
        name: doc.name.clone(),
        stores: stores
            .iter()
            .map(|(label, store)| (label.to_string(), mirror_one(doc, *store)))
            .collect(),
    }
}

/// Fold, render, lay out for the smallest store budget and mirror
/// one run's summary.
pub fn mirror_run_summary(
    events: &[EventRecord],
    journal_id: &str,
    utc_date: &str,
    run_id: &str,
    stores: &[(&str, &dyn SummaryStore)],
) -> Result<(SummaryDocument, MirrorReport), LayoutError> {
    let name = summary_name(utc_date, run_id).ok_or(LayoutError::InvalidName)?;
    let runs = fold_runs(events);
    let run = runs.get(run_id).ok_or(LayoutError::InvalidName)?;
    let budget = stores
        .iter()
        .map(|(_, s)| s.note_budget())
        .min()
        .unwrap_or(0);
    let doc = layout(&name, &run.render(journal_id, events), budget)?;
    let report = mirror_summary(&doc, stores);
    Ok((doc, report))
}

// ---------------------------------------------------------------
// Fake store
// ---------------------------------------------------------------

/// An in-memory summary store with a note budget and fault hooks.
/// Synthetic only: no real store is ever written.
pub struct FakeSummaryStore {
    budget: usize,
    inner: Mutex<FakeStoreInner>,
}

#[derive(Default)]
struct FakeStoreInner {
    items: BTreeMap<String, String>,
    upserts: usize,
    /// Upserts that apply but answer `Timeout`.
    lose_replies: usize,
    down: bool,
    tamper: Option<String>,
}

impl FakeSummaryStore {
    pub fn new(budget: usize) -> FakeSummaryStore {
        FakeSummaryStore {
            budget,
            inner: Mutex::new(FakeStoreInner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FakeStoreInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The next `n` upserts apply but their replies are lost.
    pub fn lose_next_replies(&self, n: usize) {
        self.lock().lose_replies = n;
    }

    pub fn set_down(&self, down: bool) {
        self.lock().down = down;
    }

    /// Reads of `name` return altered bytes.
    pub fn tamper_reads_of(&self, name: &str) {
        self.lock().tamper = Some(name.to_string());
    }

    /// Stored item names.
    pub fn names(&self) -> BTreeSet<String> {
        self.lock().items.keys().cloned().collect()
    }

    pub fn get(&self, name: &str) -> Option<String> {
        self.lock().items.get(name).cloned()
    }

    pub fn upsert_count(&self) -> usize {
        self.lock().upserts
    }
}

impl SummaryStore for FakeSummaryStore {
    fn note_budget(&self) -> usize {
        self.budget
    }

    fn upsert(&self, name: &str, body: &str) -> Result<(), StoreFailure> {
        let mut inner = self.lock();
        if inner.down {
            return Err(StoreFailure::Unavailable);
        }
        if body.len() > self.budget {
            return Err(StoreFailure::TooLarge);
        }
        inner.upserts += 1;
        inner.items.insert(name.to_string(), body.to_string());
        if inner.lose_replies > 0 {
            inner.lose_replies -= 1;
            return Err(StoreFailure::Timeout);
        }
        Ok(())
    }

    fn read(&self, name: &str) -> Result<Option<String>, StoreFailure> {
        let inner = self.lock();
        if inner.down {
            return Err(StoreFailure::Unavailable);
        }
        let mut body = inner.items.get(name).cloned();
        if inner.tamper.as_deref() == Some(name) {
            body = body.map(|b| format!("{b}x"));
        }
        Ok(body)
    }
}
