//! The ID event-log leg (#18764): slice E6 of the continuous-ingestion
//! design (`doc/2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/`
//! §3 and §8; sources inventory §5a).
//!
//! An `id serve` node keeps a signed, append-only event log. Every
//! author has a chain (the next sequence number to be written), and one
//! event is read by `(author, seq)`. This leg tails that log with one
//! cursor per author, so each run reads only what is new and a replay of
//! the same range stages nothing new.
//!
//! The leg reads through [`IdEventSource`], the two calls the node's
//! store already answers (`EventStore::chains()` and
//! `EventStore::event(author, seq)`). [`IdFeed`] is the file form of
//! those answers (one JSON object per line) for a read-only export or a
//! node API that serves ranges; the running service holds the redb file
//! open, so the leg never opens it for writing.
//!
//! Rules this module enforces:
//!
//! - **Gate (inventory §5a).** Only events by the owner's own identities
//!   are staged, and an event in a group is staged only when every member
//!   of that group's roster is one of those identities. Anything else is
//!   absent, not rejected: it gets no manifest record, and the cursor
//!   moves past it. Widening the gate waits on #13583 and a human
//!   decision.
//! - **Finalized only.** An event that is not applied yet (it waits on a
//!   dependency) is held, and so is a secret-tier event. Held events are
//!   kept on a re-offer list, so the cursor never has to stall behind
//!   them.
//! - **Cursor behind a cut.** `prune_behind_cut` can drop events behind
//!   a cut. A cursor that falls behind the oldest stored event, or meets
//!   a missing position, records the gap and goes on. It never invents
//!   the missing events.
//! - **Blobs.** A blob is staged only when an event that is staged in
//!   this run references it, and only when it has text. The blob store
//!   is never swept on its own.
//! - **Delta only.** [`plan`] reads from the stored cursors and changes
//!   nothing. [`commit_plan`] advances them, and only once the sweep
//!   state holds the batch's manifest records (#6019 §6).
//!
//! This module creates and enables no schedule, timer or webhook; that
//! stays gated on #7969.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::shards::Tier;
use crate::sweep::{
    CandidateFacts, EnvelopeLine, Measurements, RunOutcome, RunRequest, RunStatus, SourceClass,
    load_state, run_once_with_landing,
};
use crate::sweep_adapters::DiscoveredItem;

mod ownership;
pub use ownership::staged_owner_labels;

/// The #6019 class this leg runs under (design §3: ID is a session-log
/// source, so a staged event must be final and carry substance).
pub const ID_SOURCE_CLASS: SourceClass = SourceClass::SessionLogs;

/// The cursor file kept beside the sweep state, one per host.
fn cursor_path(state_dir: &Path, host: &str) -> PathBuf {
    let host_part: String = host
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    state_dir.join(format!("id-leg-cursor-{host_part}.json"))
}

/// One author's chain as the store reports it.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct IdChain {
    /// The author key, as lowercase hex.
    pub author: String,
    /// The next sequence number the author will write (exclusive end).
    pub next_seq: u64,
    /// The oldest sequence still stored. Anything below it was pruned
    /// behind a cut.
    #[serde(default)]
    pub oldest_seq: u64,
}

/// A blob an event references.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct IdBlobRef {
    /// The blob hash, as lowercase hex.
    pub hash: String,
    /// The blob's text, when it is text. Binary blobs carry none and are
    /// never staged.
    #[serde(default)]
    pub text: Option<String>,
}

/// One stored event at `(author, seq)`.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct IdEvent {
    pub author: String,
    pub seq: u64,
    /// The event ID (BLAKE3 over the signed bytes), as lowercase hex.
    pub id: String,
    /// The group the event belongs to, if any.
    #[serde(default)]
    pub group: Option<String>,
    /// Whether the event applies in the resolved state. An event that
    /// still waits on a dependency is not final.
    pub applied: bool,
    /// The event's kind, for the staged text and the dry run.
    #[serde(default)]
    pub kind: String,
    /// The event's own text, if it has any.
    #[serde(default)]
    pub text: Option<String>,
    /// Blobs the event references.
    #[serde(default)]
    pub blobs: Vec<IdBlobRef>,
    /// Classified secret-tier by the exporter.
    #[serde(default)]
    pub secret: bool,
}

/// The two reads the leg needs from a node's event store.
pub trait IdEventSource {
    /// Every author's chain.
    ///
    /// # Errors
    ///
    /// Returns the source's read error.
    fn chains(&self) -> Result<Vec<IdChain>>;

    /// The event stored at `(author, seq)`, or `None` when that position
    /// holds nothing (pruned or never written).
    ///
    /// # Errors
    ///
    /// Returns the source's read error.
    fn event(&self, author: &str, seq: u64) -> Result<Option<IdEvent>>;
}

/// One line of an [`IdFeed`] file.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum FeedLine {
    Chain(IdChain),
    Event(IdEvent),
}

/// An in-memory event source read from a JSON-lines export: each line
/// is `{"chain": {...}}` or `{"event": {...}}`.
#[derive(Clone, Debug, Default)]
pub struct IdFeed {
    chains: Vec<IdChain>,
    events: BTreeMap<(String, u64), IdEvent>,
}

impl IdFeed {
    /// Parse a JSON-lines export. Blank lines are ignored.
    ///
    /// # Errors
    ///
    /// Returns an error naming the line when a line does not parse, or
    /// when an author's chain or event position is listed twice.
    pub fn from_jsonl(text: &str) -> Result<Self> {
        let mut feed = IdFeed::default();
        let mut seen = BTreeSet::new();
        for (index, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let parsed: FeedLine = serde_json::from_str(line)
                .map_err(|e| Error::backend(format!("id leg: feed line {}: {e}", index + 1)))?;
            match parsed {
                FeedLine::Chain(chain) => {
                    if !seen.insert(chain.author.clone()) {
                        return Err(Error::backend(format!(
                            "id leg: feed line {}: chain for {} listed twice",
                            index + 1,
                            chain.author
                        )));
                    }
                    feed.chains.push(chain);
                }
                FeedLine::Event(event) => {
                    let key = (event.author.clone(), event.seq);
                    if feed.events.insert(key, event).is_some() {
                        return Err(Error::backend(format!(
                            "id leg: feed line {}: duplicate event position",
                            index + 1
                        )));
                    }
                }
            }
        }
        Ok(feed)
    }

    /// Read a JSON-lines export from a file.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be read or does not parse.
    pub fn from_path(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::backend(format!("id leg: read {}: {e}", path.display())))?;
        Self::from_jsonl(&text)
    }
}

impl IdEventSource for IdFeed {
    fn chains(&self) -> Result<Vec<IdChain>> {
        Ok(self.chains.clone())
    }

    fn event(&self, author: &str, seq: u64) -> Result<Option<IdEvent>> {
        Ok(self.events.get(&(author.to_string(), seq)).cloned())
    }
}

/// The staging gate (inventory §5a): the owner's own identities, and
/// the rosters of the groups the source knows.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct IdGate {
    /// The owner's own identity keys, as lowercase hex.
    pub owners: BTreeSet<String>,
    /// Group roster by group ID. A group missing here is treated as
    /// having an unknown roster and stays out.
    #[serde(default)]
    pub group_rosters: BTreeMap<String, BTreeSet<String>>,
}

impl IdGate {
    /// Whether the event may be staged at all.
    #[must_use]
    pub fn admits(&self, event: &IdEvent) -> bool {
        if !self.owners.contains(&event.author) {
            return false;
        }
        match &event.group {
            None => true,
            Some(group) => self.group_rosters.get(group).is_some_and(|roster| {
                !roster.is_empty() && roster.iter().all(|member| self.owners.contains(member))
            }),
        }
    }
}

/// A run of positions the leg could not read, recorded instead of
/// invented.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct IdGap {
    pub author: String,
    /// First missing sequence.
    pub from_seq: u64,
    /// One past the last missing sequence.
    pub to_seq: u64,
    pub noted_at: String,
}

/// The leg's own state: one cursor per author (the next sequence to
/// read), the held events to re-offer, and every gap seen.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct IdCursorState {
    #[serde(default)]
    pub cursors: BTreeMap<String, u64>,
    /// Held positions, re-read on every run until they stage or leave
    /// the gate.
    #[serde(default)]
    pub held: BTreeSet<(String, u64)>,
    #[serde(default)]
    pub gaps: Vec<IdGap>,
}

/// Load the leg's cursor state for a host (absent file: a fresh start).
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed.
pub fn load_cursor_state(state_dir: &Path, host: &str) -> Result<IdCursorState> {
    let path = cursor_path(state_dir, host);
    if !path.exists() {
        return Ok(IdCursorState::default());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| Error::backend(format!("id leg: read {}: {e}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|e| Error::backend(format!("id leg: parse {}: {e}", path.display())))
}

fn save_cursor_state(state_dir: &Path, host: &str, state: &IdCursorState) -> Result<()> {
    std::fs::create_dir_all(state_dir)
        .map_err(|e| Error::backend(format!("id leg: create {}: {e}", state_dir.display())))?;
    let path = cursor_path(state_dir, host);
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(state)
        .map_err(|e| Error::backend(format!("id leg: serialize cursor state: {e}")))?;
    std::fs::write(&tmp, text)
        .map_err(|e| Error::backend(format!("id leg: write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| Error::backend(format!("id leg: rename to {}: {e}", path.display())))
}

/// What one run would do: the candidates to hand the sweep, and the
/// cursor state to store once the batch's manifest is durable.
#[derive(Clone, Debug, Default)]
pub struct IdPlan {
    pub items: Vec<DiscoveredItem>,
    /// The cursor state after this run commits.
    pub next: IdCursorState,
    /// Gaps first noted by this run.
    pub new_gaps: Vec<IdGap>,
    /// Events read but outside the gate (no manifest record).
    pub skipped: usize,
    /// Events read in this run, gated or not.
    pub read: usize,
}

/// The source reference for an event.
#[must_use]
pub fn event_ref(author: &str, seq: u64) -> String {
    format!("id:event:{author}/{seq}")
}

/// The source reference for a blob.
#[must_use]
pub fn blob_ref(hash: &str) -> String {
    format!("id:blob:{hash}")
}

fn event_text(event: &IdEvent) -> String {
    let mut text = String::new();
    if !event.kind.is_empty() {
        text.push_str(&event.kind);
        text.push('\n');
    }
    if let Some(body) = &event.text {
        text.push_str(body);
    }
    text
}

fn blob_has_text(blob: &IdBlobRef) -> bool {
    blob.text.as_deref().is_some_and(|t| !t.trim().is_empty())
}

/// What the leg decides for one admitted event, before the sweep filter.
fn event_item(event: &IdEvent) -> DiscoveredItem {
    let text = event_text(event);
    let has_substance = event.text.as_deref().is_some_and(|t| !t.trim().is_empty())
        || event.blobs.iter().any(blob_has_text);
    let secret = event.secret;
    let sensitivity = if secret { Tier::Secret } else { Tier::Internal };
    DiscoveredItem {
        facts: CandidateFacts {
            source_ref: event_ref(&event.author, event.seq),
            bytes: text.len() as u64,
            content_address: (!secret)
                .then(|| blake3::hash(format!("{}\n{text}", event.id).as_bytes()))
                .map(|h| h.to_hex().to_string()),
            secret_tier: secret,
            terminal: event.applied,
            has_substance,
            ..CandidateFacts::default()
        },
        text: if secret { String::new() } else { text },
        sensitivity,
    }
}

/// Whether an admitted event is held (not final, or secret-tier).
fn is_held(event: &IdEvent) -> bool {
    event.secret || !event.applied
}

/// Plan one run: read every author from its cursor to its chain head,
/// re-read the held positions, and decide each event. Reads only; the
/// stored state does not change.
///
/// # Errors
///
/// Returns the source's read error.
pub fn plan(
    source: &dyn IdEventSource,
    gate: &IdGate,
    state: &IdCursorState,
    at: &str,
) -> Result<IdPlan> {
    plan_with_owners(source, gate, state, at, |_, _| {})
}

fn plan_with_owners(
    source: &dyn IdEventSource,
    gate: &IdGate,
    state: &IdCursorState,
    at: &str,
    mut stamp: impl FnMut(&str, &str),
) -> Result<IdPlan> {
    let mut out = IdPlan {
        next: state.clone(),
        ..IdPlan::default()
    };
    let mut staged_blobs = BTreeSet::new();
    let mut held_now = BTreeSet::new();

    let mut take = |event: IdEvent, out: &mut IdPlan, held_now: &mut BTreeSet<(String, u64)>| {
        out.read += 1;
        if !gate.admits(&event) {
            out.skipped += 1;
            return;
        }
        let item = event_item(&event);
        let held = is_held(&event);
        if held {
            held_now.insert((event.author.clone(), event.seq));
        }
        let staged = !held && item.facts.has_substance;
        if staged && ownership::graph_key(&event.author) {
            stamp(&item.facts.source_ref, &event.author);
        }
        out.items.push(item);
        if staged {
            for blob in &event.blobs {
                if blob_has_text(blob) && staged_blobs.insert(blob.hash.clone()) {
                    let text = blob.text.clone().unwrap_or_default();
                    out.items.push(DiscoveredItem {
                        facts: CandidateFacts {
                            source_ref: blob_ref(&blob.hash),
                            bytes: text.len() as u64,
                            content_address: Some(
                                blake3::hash(text.as_bytes()).to_hex().to_string(),
                            ),
                            terminal: true,
                            has_substance: true,
                            ..CandidateFacts::default()
                        },
                        text,
                        sensitivity: Tier::Internal,
                    });
                }
            }
        }
    };

    // The source supplies the signed log (or a trusted export). Never
    // credit a response to another chain or a different cursor position.
    let read = |author: &str, seq: u64| -> Result<Option<IdEvent>> {
        let event = source.event(author, seq)?;
        if event
            .as_ref()
            .is_some_and(|e| e.author != author || e.seq != seq)
        {
            return Err(Error::backend(
                "id leg: event does not match chain position",
            ));
        }
        Ok(event)
    };

    // Held positions first, so a re-offered event lands in the same
    // batch order every time.
    for (author, seq) in &state.held {
        if let Some(event) = read(author, *seq)? {
            take(event, &mut out, &mut held_now);
        }
    }

    let mut chains = source.chains()?;
    chains.sort_by(|a, b| a.author.cmp(&b.author));
    for chain in chains {
        let mut seq = state.cursors.get(&chain.author).copied().unwrap_or(0);
        if seq < chain.oldest_seq {
            out.new_gaps.push(IdGap {
                author: chain.author.clone(),
                from_seq: seq,
                to_seq: chain.oldest_seq,
                noted_at: at.to_string(),
            });
            seq = chain.oldest_seq;
        }
        let mut missing_from: Option<u64> = None;
        while seq < chain.next_seq {
            match read(&chain.author, seq)? {
                Some(event) => {
                    if let Some(from) = missing_from.take() {
                        out.new_gaps.push(IdGap {
                            author: chain.author.clone(),
                            from_seq: from,
                            to_seq: seq,
                            noted_at: at.to_string(),
                        });
                    }
                    take(event, &mut out, &mut held_now);
                }
                None => {
                    missing_from.get_or_insert(seq);
                }
            }
            seq += 1;
        }
        if let Some(from) = missing_from {
            out.new_gaps.push(IdGap {
                author: chain.author.clone(),
                from_seq: from,
                to_seq: chain.next_seq,
                noted_at: at.to_string(),
            });
        }
        out.next.cursors.insert(chain.author.clone(), seq);
    }

    out.next.held = held_now;
    out.next.gaps.extend(out.new_gaps.iter().cloned());
    Ok(out)
}

/// Build the `atlas-sweep run-once` request for a plan. Measurements
/// and the plan envelope are the caller's; the defaults here are an
/// empty envelope and no measurements, as a fixture or dry run uses.
#[must_use]
pub fn build_run_request(
    plan: &IdPlan,
    run_id: &str,
    batch_id: &str,
    host: &str,
    at: &str,
    now_unix: u64,
    measurements: Measurements,
    envelope: Vec<EnvelopeLine>,
) -> RunRequest {
    RunRequest {
        run_id: run_id.to_string(),
        batch_id: batch_id.to_string(),
        source_class: ID_SOURCE_CLASS,
        host: host.to_string(),
        at: at.to_string(),
        now_unix,
        candidates: plan.items.iter().map(|item| item.facts.clone()).collect(),
        item_failures: Vec::new(),
        measurements,
        envelope,
        embed_usd: 0.0,
        embedding_ledger_ref: None,
        embedding_ledger: None,
        embed_usd_median: None,
    }
}

/// The dry run: what a run would stage, hold and skip, as JSON. It
/// reads the stored cursors and changes nothing.
///
/// # Errors
///
/// Returns the source's read error, or a cursor-state read error.
pub fn dry_run(
    source: &dyn IdEventSource,
    gate: &IdGate,
    state_dir: &Path,
    host: &str,
    at: &str,
) -> Result<serde_json::Value> {
    let state = load_cursor_state(state_dir, host)?;
    let plan = plan(source, gate, &state, at)?;
    let items: Vec<serde_json::Value> = plan
        .items
        .iter()
        .map(|item| {
            serde_json::json!({
                "source_ref": item.facts.source_ref,
                "bytes": item.facts.bytes,
                "terminal": item.facts.terminal,
                "has_substance": item.facts.has_substance,
                "secret_tier": item.facts.secret_tier,
            })
        })
        .collect();
    Ok(serde_json::json!({
        "source_class": ID_SOURCE_CLASS.name(),
        "host": host,
        "read": plan.read,
        "skipped_outside_gate": plan.skipped,
        "candidates": items,
        "held": plan.next.held.iter().map(|(a, s)| event_ref(a, *s)).collect::<Vec<_>>(),
        "new_gaps": plan.new_gaps,
        "cursors_after_commit": plan.next.cursors,
    }))
}

/// Store the plan's cursor state, but only once the sweep state holds
/// the batch's manifest records. A plan with no candidates commits
/// directly: there is nothing to make durable first.
///
/// # Errors
///
/// Returns an error when the batch has candidates but its manifest is
/// not in the sweep state yet, or when a state file cannot be written.
pub fn commit_plan(state_dir: &Path, host: &str, batch_id: &str, plan: &IdPlan) -> Result<()> {
    if !plan.items.is_empty() {
        let sweep = load_state(state_dir)?;
        // A dead-lettered ref gets no record (the sweep stops offering
        // it), so it must not hold the cursors back forever.
        let recorded: BTreeSet<&str> = sweep
            .manifest
            .iter()
            .filter(|record| record.batch_id == batch_id)
            .map(|record| record.source_ref.as_str())
            .chain(sweep.dead_letters.iter().map(String::as_str))
            .collect();
        let missing = plan
            .items
            .iter()
            .find(|item| !recorded.contains(item.facts.source_ref.as_str()));
        if let Some(item) = missing {
            return Err(Error::fatal(format!(
                "id leg: batch {batch_id} has no durable manifest record for {}; cursors not advanced",
                item.facts.source_ref
            )));
        }
    }
    save_cursor_state(state_dir, host, &plan.next)
}

/// Plan, run through the sweep with staging, and commit the cursors
/// when the run completed. A run that did not complete (overlap, pause,
/// guardrail) leaves the cursors where they were.
///
/// # Errors
///
/// Returns a source, sweep, staging or state error.
#[allow(clippy::too_many_arguments)]
pub fn run_and_stage(
    source: &dyn IdEventSource,
    gate: &IdGate,
    state_dir: &Path,
    conn: &Connection,
    unit_id: &str,
    run_id: &str,
    batch_id: &str,
    host: &str,
    at: &str,
    now_unix: u64,
    measurements: Measurements,
    envelope: Vec<EnvelopeLine>,
) -> Result<RunOutcome> {
    let state = load_cursor_state(state_dir, host)?;
    let mut owners = BTreeMap::new();
    let plan = plan_with_owners(source, gate, &state, at, |key, author| {
        owners.insert(key.to_owned(), author.to_owned());
    })?;
    let req = build_run_request(
        &plan,
        run_id,
        batch_id,
        host,
        at,
        now_unix,
        measurements,
        envelope,
    );
    let items: BTreeMap<_, _> = plan
        .items
        .iter()
        .map(|item| (item.facts.source_ref.as_str(), item))
        .collect();
    // Never choose the first or last body for an ambiguous source key.
    // Reject before any item lands or the sweep advances a cursor.
    if items.len() != plan.items.len() {
        return Err(Error::backend("id leg: duplicate source in plan"));
    }
    let outcome = run_once_with_landing(state_dir, &req, |facts| {
        let key = facts.source_ref.as_str();
        let item = items
            .get(key)
            .filter(|item| item.facts.content_address == facts.content_address)
            .ok_or_else(|| Error::fatal("id leg: missing accepted item"))?;
        let address = facts
            .content_address
            .as_deref()
            .ok_or_else(|| Error::fatal("id leg: accepted item without content address"))?;
        crate::stage::stage_sweep_item_with_owner(
            conn,
            unit_id,
            req.source_class.name(),
            key,
            address,
            &item.text,
            item.sensitivity,
            at,
            owners.get(key).map(String::as_str),
        )?;
        Ok(())
    })?;
    if outcome.status == RunStatus::Completed {
        commit_plan(state_dir, host, batch_id, &plan)?;
    }
    Ok(outcome)
}

#[cfg(test)]
#[path = "id_leg_tests.rs"]
mod tests;
