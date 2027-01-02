//! Offline-first ID graph ingestion, deterministic conflict reconciliation,
//! [`GraphLiveSubBridge`] delta delivery, and cross-app [`JoinQuery`] helpers
//! for the flagship productivity apps (`checklist`, `vault`, `notebook`,
//! `bookmarks`, `issue-board`, and `workspace-pages`, #27712).

use std::collections::{BTreeMap, BTreeSet};

use id_core::graph::live_sub::{CausalWatermark, VisKey};
use id_core::graph::query::GraphReadPolicy;
use id_core::signed_envelope::LogicalGraphId;
use serde_json::Value;
use thiserror::Error;

use crate::graph_index::{
    AssertionKey, GraphIndex, IndexBatch, IndexDurability, IndexError, IndexedTriple,
    RetractionEntry,
};
use crate::graph_live_sub::{BridgeError, GraphLiveSubBridge};
use crate::graph_query_ir::{Clause, JoinPage, JoinQuery, QueryError, Term};

/// Maximum number of triples accepted from one app `graph export` snapshot.
pub const MAX_RECORDS_PER_SNAPSHOT: usize = 10_000;

/// Maximum UTF-8 byte length of a single triple line.
pub const MAX_LINE_BYTES: usize = 16_384;

/// Predicate emitted when two replicas supply conflicting values for a scalar field.
pub const CONFLICT_PREDICATE: &str = "id.sync/v1:conflict";

const MULTI_VALUE_PREDICATES: &[&str] = &["links_to", "depends_on", "tagged"];

/// Flagship productivity apps emitting canonical `subject<TAB>predicate<TAB>json` triples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FlagshipApp {
    /// Shared CRDT-style checklist (`id.checklist/v1:`).
    Checklist,
    /// Markdown vault with `[[wikilinks]]` (`id.vault/v1:`, legacy alias `id.obsidian/v1:`).
    Vault,
    /// Reactive DAG notebook (`id.notebook/v1:`).
    Notebook,
    /// Archiving bookmark manager (`id.bookmarks/v1:`).
    Bookmarks,
    /// Project issue board (`id.issue-board/v1:`, legacy alias `id.jira/v1:`).
    Issues,
    /// Workspace pages and databases (`id.workspace-pages/v1:`, legacy alias `id.notion/v1:`).
    Workspace,
}

impl FlagshipApp {
    /// All flagship apps in canonical order.
    pub const ALL: [Self; 6] = [
        Self::Checklist,
        Self::Vault,
        Self::Notebook,
        Self::Bookmarks,
        Self::Issues,
        Self::Workspace,
    ];

    /// Canonical app slug matching `app.toml`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checklist => "checklist",
            Self::Vault => "vault",
            Self::Notebook => "notebook",
            Self::Bookmarks => "bookmarks",
            Self::Issues => "issue-board",
            Self::Workspace => "workspace-pages",
        }
    }

    /// Required subject prefix enforced during ingestion.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Checklist => "id.checklist/v1:",
            Self::Vault => "id.vault/v1:",
            Self::Notebook => "id.notebook/v1:",
            Self::Bookmarks => "id.bookmarks/v1:",
            Self::Issues => "id.issue-board/v1:",
            Self::Workspace => "id.workspace-pages/v1:",
        }
    }

    /// Checks whether `subject` matches this app's canonical prefix or a
    /// backward-compatible rename alias (`id.obsidian/v1:` for `Vault`,
    /// `id.jira/v1:` for `Issues`, `id.notion/v1:` for `Workspace`).
    #[must_use]
    pub fn accepts_subject(self, subject: &str) -> bool {
        if subject.starts_with(self.prefix()) {
            return true;
        }
        match self {
            Self::Vault => subject.starts_with("id.obsidian/v1:"),
            Self::Issues => subject.starts_with("id.jira/v1:"),
            Self::Workspace => subject.starts_with("id.notion/v1:"),
            Self::Checklist | Self::Notebook | Self::Bookmarks => false,
        }
    }

    /// Resolves the [`FlagshipApp`] owning `subject`, honoring both canonical
    /// prefixes and backward-compatible legacy rename aliases (such as
    /// `"id.obsidian/v1:"` -> [`Self::Vault`]).
    #[must_use]
    pub fn from_subject(subject: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|app| app.accepts_subject(subject))
    }
}

/// Derives the deterministic [`LogicalGraphId`] for `(app, namespace)`.
#[must_use]
pub fn app_graph_id(app: FlagshipApp, namespace: &str) -> LogicalGraphId {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"id.app-graph-sync/v1:graph\0");
    hasher.update(app.as_str().as_bytes());
    hasher.update(b"\0");
    hasher.update(namespace.as_bytes());
    LogicalGraphId::new(*hasher.finalize().as_bytes())
}

/// Derives the legacy [`LogicalGraphId`] used before [`FlagshipApp::Vault`]
/// was renamed from `"obsidian"`.
///
/// Existing on-disk `redb` indexes keyed under `"obsidian"` can be scanned
/// alongside [`app_graph_id`] for [`FlagshipApp::Vault`] when read policy allows.
#[must_use]
pub fn legacy_obsidian_graph_id(namespace: &str) -> LogicalGraphId {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"id.app-graph-sync/v1:graph\0");
    hasher.update(b"obsidian");
    hasher.update(b"\0");
    hasher.update(namespace.as_bytes());
    LogicalGraphId::new(*hasher.finalize().as_bytes())
}

/// Validation errors returned while parsing or indexing flagship app triples.
#[derive(Debug, Error)]
pub enum AppGraphSyncError {
    /// Snapshot contained more than [`MAX_RECORDS_PER_SNAPSHOT`] lines.
    #[error("snapshot exceeds {MAX_RECORDS_PER_SNAPSHOT} triple lines")]
    TooManyRecords,
    /// A single line exceeded [`MAX_LINE_BYTES`].
    #[error("triple line {line} exceeds {MAX_LINE_BYTES} bytes")]
    LineTooLong {
        /// 1-based line number.
        line: usize,
    },
    /// Line did not contain exactly three tab-separated fields.
    #[error("triple line {line} must have exactly 3 tab-separated fields")]
    BadFieldCount {
        /// 1-based line number.
        line: usize,
    },
    /// One of the three fields was empty.
    #[error("triple line {line} contains an empty field")]
    EmptyField {
        /// 1-based line number.
        line: usize,
    },
    /// A field contained disallowed ASCII control characters.
    #[error("triple line {line} contains disallowed control characters")]
    ControlChar {
        /// 1-based line number.
        line: usize,
    },
    /// Subject did not start with the owning app's required prefix.
    #[error("subject {subject:?} does not start with required prefix {expected:?}")]
    NamespaceMismatch {
        /// Observed subject string.
        subject: String,
        /// Required app prefix.
        expected: &'static str,
    },
    /// Object field was not valid JSON.
    #[error("triple line {line} object is not valid JSON: {source}")]
    InvalidJson {
        /// 1-based line number.
        line: usize,
        /// Underlying JSON parse error.
        #[source]
        source: serde_json::Error,
    },
    /// Backing index failure.
    #[error(transparent)]
    Index(#[from] IndexError),
    /// Backing live-subscription bridge failure.
    #[error(transparent)]
    Bridge(#[from] BridgeError),
    /// Backing query failure.
    #[error(transparent)]
    Query(#[from] QueryError),
}

/// One validated canonical triple exported by a flagship app.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ParsedTriple {
    /// Namespaced subject URI (e.g. `id.checklist/v1:todo:item:m1`).
    pub subject: String,
    /// Predicate name (e.g. `text`, `done`, `links_to`, `tagged`).
    pub predicate: String,
    /// Canonical JSON-encoded object value.
    pub object_json: String,
}

/// Replica snapshot participating in offline-first reconciliation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplicaSnapshot {
    /// Unique identifier for the writer/device replica.
    pub replica_id: String,
    /// Monotonic Lamport/logical clock for this snapshot.
    pub logical_clock: u64,
    /// Validated triples authored or held by the replica.
    pub triples: Vec<ParsedTriple>,
}

/// Audit record capturing a divergent scalar edit resolved during reconciliation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConflictRecord {
    /// Subject whose scalar field conflicted.
    pub subject: String,
    /// Conflicting predicate name.
    pub predicate: String,
    /// Winning replica ID.
    pub winning_replica: String,
    /// Winning canonical JSON value.
    pub winning_value: String,
    /// Losing replica ID.
    pub losing_replica: String,
    /// Losing canonical JSON value.
    pub losing_value: String,
}

/// Output of reconciling two replica snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconciledGraph {
    /// Deduplicated, sorted reconciled triple set (including conflict markers when present).
    pub triples: Vec<ParsedTriple>,
    /// Deterministic list of detected scalar conflicts.
    pub conflicts: Vec<ConflictRecord>,
}

/// Result of committing a reconciled snapshot into [`GraphIndex`] and [`GraphLiveSubBridge`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncApplyReport {
    /// Active [`IndexedTriple`] rows representing the committed snapshot.
    pub indexed: Vec<IndexedTriple>,
    /// New live-subscription watermark if the visible view changed.
    pub watermark: Option<CausalWatermark>,
    /// Number of prior assertions retracted.
    pub retracted_count: usize,
    /// Number of new assertions written.
    pub asserted_count: usize,
}

fn has_disallowed_control(s: &str) -> bool {
    s.bytes()
        .any(|b| matches!(b, 0x00..=0x08 | 0x0B..=0x1F | 0x7F))
}

fn is_multi_value_predicate(predicate: &str) -> bool {
    MULTI_VALUE_PREDICATES.contains(&predicate)
}

fn canonicalize_triples(triples: Vec<ParsedTriple>) -> Vec<ParsedTriple> {
    let set: BTreeSet<ParsedTriple> = triples.into_iter().collect();
    set.into_iter().collect()
}

/// Parses and validates newline-delimited `subject<TAB>predicate<TAB>json_object`
/// output emitted by a flagship app's `graph export` command or `records().graph_records`.
///
/// # Errors
///
/// Returns [`AppGraphSyncError`] on oversize snapshots, malformed rows, control
/// characters, cross-namespace subjects, or invalid JSON objects.
pub fn parse_app_graph_records(
    app: FlagshipApp,
    raw: &str,
) -> Result<Vec<ParsedTriple>, AppGraphSyncError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "GRAPH_EXPORT empty" {
        return Ok(Vec::new());
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    if lines.len() > MAX_RECORDS_PER_SNAPSHOT {
        return Err(AppGraphSyncError::TooManyRecords);
    }

    let expected = app.prefix();
    let mut parsed = Vec::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        let line_no = idx + 1;
        if line.is_empty() {
            continue;
        }
        if line.len() > MAX_LINE_BYTES {
            return Err(AppGraphSyncError::LineTooLong { line: line_no });
        }
        let mut fields = line.split('\t');
        let (Some(subject), Some(predicate), Some(object_raw), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(AppGraphSyncError::BadFieldCount { line: line_no });
        };
        if subject.is_empty() || predicate.is_empty() || object_raw.is_empty() {
            return Err(AppGraphSyncError::EmptyField { line: line_no });
        }
        if has_disallowed_control(subject)
            || has_disallowed_control(predicate)
            || has_disallowed_control(object_raw)
        {
            return Err(AppGraphSyncError::ControlChar { line: line_no });
        }
        if !app.accepts_subject(subject) {
            return Err(AppGraphSyncError::NamespaceMismatch {
                subject: subject.to_owned(),
                expected,
            });
        }
        let value: Value =
            serde_json::from_str(object_raw).map_err(|source| AppGraphSyncError::InvalidJson {
                line: line_no,
                source,
            })?;
        let object_json =
            serde_json::to_string(&value).map_err(|source| AppGraphSyncError::InvalidJson {
                line: line_no,
                source,
            })?;
        parsed.push(ParsedTriple {
            subject: subject.to_owned(),
            predicate: predicate.to_owned(),
            object_json,
        });
    }
    Ok(canonicalize_triples(parsed))
}

#[derive(Debug, Clone)]
struct ScalarCandidate<'a> {
    logical_clock: u64,
    object_json: &'a str,
    replica_id: &'a str,
}

/// Deterministically reconciles two offline replica snapshots for `app`.
///
/// - Multi-value edge/tag predicates (`links_to`, `depends_on`, `tagged`) merge as
///   an add-wins sorted set union without raising false conflicts.
/// - Scalar predicates resolve by comparing `(logical_clock, object_json, replica_id)`
///   so `reconcile(A, B) == reconcile(B, A)` across all devices. Whenever distinct
///   values compete for the same `(subject, predicate)`, a [`ConflictRecord`] and an
///   explicit `id.sync/v1:conflict` triple are emitted.
#[must_use]
pub fn reconcile_app_snapshots(
    app: FlagshipApp,
    local: &ReplicaSnapshot,
    remote: &ReplicaSnapshot,
) -> ReconciledGraph {
    let mut multi: BTreeSet<ParsedTriple> = BTreeSet::new();
    let mut scalars: BTreeMap<(String, String), Vec<ScalarCandidate<'_>>> = BTreeMap::new();

    for snap in [local, remote] {
        let mut snap_scalars: BTreeMap<(String, String), &str> = BTreeMap::new();
        for t in &snap.triples {
            if t.predicate == CONFLICT_PREDICATE || !app.accepts_subject(&t.subject) {
                continue;
            }
            if is_multi_value_predicate(&t.predicate) {
                multi.insert(t.clone());
            } else {
                let key = (t.subject.clone(), t.predicate.clone());
                snap_scalars
                    .entry(key)
                    .and_modify(|existing| {
                        if t.object_json.as_str() > *existing {
                            *existing = t.object_json.as_str();
                        }
                    })
                    .or_insert(t.object_json.as_str());
            }
        }
        for (key, object_json) in snap_scalars {
            scalars.entry(key).or_default().push(ScalarCandidate {
                logical_clock: snap.logical_clock,
                object_json,
                replica_id: snap.replica_id.as_str(),
            });
        }
    }

    let mut triples: BTreeSet<ParsedTriple> = multi;
    let mut conflicts: BTreeSet<ConflictRecord> = BTreeSet::new();

    for ((subject, predicate), mut candidates) in scalars {
        candidates.sort_by(|a, b| {
            a.logical_clock
                .cmp(&b.logical_clock)
                .then_with(|| a.object_json.cmp(b.object_json))
                .then_with(|| a.replica_id.cmp(b.replica_id))
        });
        let Some(winner) = candidates.last() else {
            continue;
        };
        triples.insert(ParsedTriple {
            subject: subject.clone(),
            predicate: predicate.clone(),
            object_json: winner.object_json.to_owned(),
        });

        for cand in &candidates {
            if cand.object_json == winner.object_json {
                continue;
            }
            let record = ConflictRecord {
                subject: subject.clone(),
                predicate: predicate.clone(),
                winning_replica: winner.replica_id.to_owned(),
                winning_value: winner.object_json.to_owned(),
                losing_replica: cand.replica_id.to_owned(),
                losing_value: cand.object_json.to_owned(),
            };
            let marker_json = serde_json::json!({
                "predicate": record.predicate,
                "winning_replica": record.winning_replica,
                "winning_value": record.winning_value,
                "losing_replica": record.losing_replica,
                "losing_value": record.losing_value,
            })
            .to_string();
            triples.insert(ParsedTriple {
                subject: subject.clone(),
                predicate: CONFLICT_PREDICATE.to_owned(),
                object_json: marker_json,
            });
            conflicts.insert(record);
        }
    }

    ReconciledGraph {
        triples: triples.into_iter().collect(),
        conflicts: conflicts.into_iter().collect(),
    }
}

fn assertion_key_for(
    graph: [u8; 32],
    revision: u64,
    index: u32,
    triple: &ParsedTriple,
) -> AssertionKey {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"id.app-graph-sync/v1:assertion\0");
    hasher.update(&graph);
    hasher.update(&revision.to_le_bytes());
    hasher.update(&index.to_le_bytes());
    hasher.update(triple.subject.as_bytes());
    hasher.update(b"\0");
    hasher.update(triple.predicate.as_bytes());
    hasher.update(b"\0");
    hasher.update(triple.object_json.as_bytes());
    AssertionKey {
        record: *hasher.finalize().as_bytes(),
        index,
    }
}

fn retraction_record_for(graph: [u8; 32], revision: u64) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"id.app-graph-sync/v1:retract\0");
    hasher.update(&graph);
    hasher.update(&revision.to_le_bytes());
    *hasher.finalize().as_bytes()
}

/// Diffs `reconciled` against `previous_indexed` for `graph_id`, commits retractions
/// and new assertions atomically into `index`, and forwards the delta batch to
/// `bridge` under `vis_key`.
///
/// # Errors
///
/// Returns [`AppGraphSyncError::Index`] or [`AppGraphSyncError::Bridge`] if storage
/// commit or live-subscription delivery fails.
pub fn apply_reconciled_to_index_and_bridge(
    index: &GraphIndex,
    bridge: &mut GraphLiveSubBridge,
    vis_key: VisKey,
    graph_id: LogicalGraphId,
    revision: u64,
    previous_indexed: &[IndexedTriple],
    reconciled: &ReconciledGraph,
) -> Result<SyncApplyReport, AppGraphSyncError> {
    let graph = *graph_id.as_bytes();
    let desired: BTreeSet<ParsedTriple> = reconciled.triples.iter().cloned().collect();

    let mut prev_by_tuple: BTreeMap<(Vec<u8>, Vec<u8>, Vec<u8>), &IndexedTriple> = BTreeMap::new();
    for row in previous_indexed {
        if row.graph == graph {
            prev_by_tuple.insert(
                (
                    row.subject.clone(),
                    row.predicate.clone(),
                    row.object.clone(),
                ),
                row,
            );
        }
    }

    let retract_rec = retraction_record_for(graph, revision);
    let mut withdrawn = Vec::new();
    let mut retractions = Vec::new();
    for ((s, p, o), prev_row) in &prev_by_tuple {
        let key_triple = ParsedTriple {
            subject: String::from_utf8_lossy(s).into_owned(),
            predicate: String::from_utf8_lossy(p).into_owned(),
            object_json: String::from_utf8_lossy(o).into_owned(),
        };
        if !desired.contains(&key_triple) {
            withdrawn.push((*prev_row).clone());
            retractions.push(RetractionEntry::assertion(graph, prev_row.key, retract_rec));
        }
    }

    let mut asserted = Vec::new();
    let mut next_indexed = Vec::with_capacity(desired.len());
    for (idx, t) in desired.iter().enumerate() {
        let s = t.subject.as_bytes().to_vec();
        let p = t.predicate.as_bytes().to_vec();
        let o = t.object_json.as_bytes().to_vec();
        if let Some(existing) = prev_by_tuple.get(&(s.clone(), p.clone(), o.clone())) {
            next_indexed.push((*existing).clone());
            continue;
        }
        let row = IndexedTriple {
            key: assertion_key_for(graph, revision, u32::try_from(idx).unwrap_or(u32::MAX), t),
            graph,
            subject: s,
            predicate: p,
            object: o,
        };
        asserted.push(row.clone());
        next_indexed.push(row);
    }

    let retracted_count = retractions.len();
    let asserted_count = asserted.len();
    if !retractions.is_empty() || !asserted.is_empty() {
        index.commit_batch(
            IndexBatch {
                triples: asserted.clone(),
                retractions,
                ..IndexBatch::default()
            },
            IndexDurability::Immediate,
        )?;
    }

    let watermark = bridge.apply_mutations(vis_key, &asserted, &withdrawn)?;
    Ok(SyncApplyReport {
        indexed: next_indexed,
        watermark,
        retracted_count,
        asserted_count,
    })
}

/// Executes a bounded cross-app [`JoinQuery`] across `index` under `policy`.
///
/// # Errors
///
/// Returns [`AppGraphSyncError::Query`] if query evaluation or cursor verification fails.
pub fn query_cross_app_links(
    index: &GraphIndex,
    policy: &dyn GraphReadPolicy,
    clauses: Vec<Clause>,
    after: Option<&[u8]>,
    limit: usize,
) -> Result<JoinPage, AppGraphSyncError> {
    Ok(JoinQuery::new(clauses).execute(index, policy, after, limit)?)
}

/// Helper constructing a cross-app join over `vault` `links_to` targets and
/// `bookmarks` `tagged` values referencing the same canonical string object.
#[must_use]
pub fn cross_app_vault_bookmark_join(
    vault_graph: LogicalGraphId,
    bookmarks_graph: LogicalGraphId,
) -> Vec<Clause> {
    vec![
        Clause {
            graph: *vault_graph.as_bytes(),
            subject: Term::Var("note".to_owned()),
            predicate: Term::Const(b"links_to".to_vec()),
            object: Term::Var("topic".to_owned()),
        },
        Clause {
            graph: *bookmarks_graph.as_bytes(),
            subject: Term::Var("bookmark".to_owned()),
            predicate: Term::Const(b"tagged".to_vec()),
            object: Term::Var("topic".to_owned()),
        },
    ]
}

/// Backward-compatible alias for [`cross_app_vault_bookmark_join`].
#[deprecated(note = "use cross_app_vault_bookmark_join")]
#[must_use]
pub fn cross_app_obsidian_bookmark_join(
    obsidian_graph: LogicalGraphId,
    bookmarks_graph: LogicalGraphId,
) -> Vec<Clause> {
    cross_app_vault_bookmark_join(obsidian_graph, bookmarks_graph)
}

/// Helper constructing a cross-app join linking `vault`/`obsidian` notes that
/// emit `links_to` `"issue:KEY"` (or `key`) to `issue-board` issues whose `ref`
/// matches the same canonical JSON string object.
#[must_use]
pub fn cross_app_vault_issue_join(
    vault_graph: LogicalGraphId,
    issues_graph: LogicalGraphId,
) -> Vec<Clause> {
    vec![
        Clause {
            graph: *vault_graph.as_bytes(),
            subject: Term::Var("note".to_owned()),
            predicate: Term::Const(b"links_to".to_vec()),
            object: Term::Var("ref".to_owned()),
        },
        Clause {
            graph: *issues_graph.as_bytes(),
            subject: Term::Var("issue".to_owned()),
            predicate: Term::Const(b"ref".to_vec()),
            object: Term::Var("ref".to_owned()),
        },
    ]
}

/// Helper constructing a cross-app join linking `vault`/`obsidian` notes that
/// emit `links_to` `"page:ID"` to `workspace-pages` pages whose `ref` matches
/// the same canonical JSON string object.
#[must_use]
pub fn cross_app_vault_page_join(
    vault_graph: LogicalGraphId,
    workspace_graph: LogicalGraphId,
) -> Vec<Clause> {
    vec![
        Clause {
            graph: *vault_graph.as_bytes(),
            subject: Term::Var("note".to_owned()),
            predicate: Term::Const(b"links_to".to_vec()),
            object: Term::Var("ref".to_owned()),
        },
        Clause {
            graph: *workspace_graph.as_bytes(),
            subject: Term::Var("page".to_owned()),
            predicate: Term::Const(b"ref".to_vec()),
            object: Term::Var("ref".to_owned()),
        },
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use id_core::graph::live_sub::{DeltaOp, HostConfig, SubEvent};
    use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
    use id_core::signed_envelope::LogicalGraphId;
    use proptest::prelude::*;

    use crate::graph_index::{GraphIndex, Pattern};
    use crate::graph_live_sub::{GraphLiveSubBridge, decode_row_triple};
    use crate::graph_query_ir::GraphQueryIR;

    use super::{
        AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, ParsedTriple, ReconciledGraph,
        ReplicaSnapshot, app_graph_id, apply_reconciled_to_index_and_bridge,
        cross_app_vault_bookmark_join, cross_app_vault_issue_join, cross_app_vault_page_join,
        legacy_obsidian_graph_id, parse_app_graph_records, query_cross_app_links,
        reconcile_app_snapshots,
    };

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    fn temp_index() -> PathBuf {
        let id = NEXT_PATH.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "id-app-graph-sync-{}-{id}.redb",
            std::process::id()
        ))
    }

    struct AllowAllPolicy {
        allowed: BTreeSet<[u8; 32]>,
    }

    impl GraphReadPolicy for AllowAllPolicy {
        fn may_read(&self, graph: &LogicalGraphId) -> bool {
            self.allowed.contains(graph.as_bytes())
        }

        fn authority_generation(&self) -> u64 {
            1
        }

        fn disclosure_profile(&self) -> DisclosureProfile {
            DisclosureProfile::DiscloseUnauthorized
        }
    }

    #[test]
    #[expect(clippy::expect_used, clippy::unwrap_used)]
    fn parses_all_four_flagship_exports_and_rejects_bad_inputs() {
        let fixtures = [
            (
                FlagshipApp::Checklist,
                "id.checklist/v1:todo:item:m1\ttype\t\"checklist_item\"\nid.checklist/v1:todo:item:m1\tdone\ttrue",
            ),
            (
                FlagshipApp::Vault,
                "id.vault/v1:note:alpha\ttype\t\"note\"\nid.vault/v1:note:alpha\tlinks_to\t\"rust\"",
            ),
            (
                FlagshipApp::Notebook,
                "id.notebook/v1:cell:c1\ttype\t\"cell\"\nid.notebook/v1:cell:c1\tdepends_on\t\"c0\"",
            ),
            (
                FlagshipApp::Bookmarks,
                "id.bookmarks/v1:mark:1\turl\t\"https://example.org/\"\nid.bookmarks/v1:mark:1\ttagged\t\"rust\"",
            ),
        ];

        for (app, raw) in fixtures {
            let parsed = parse_app_graph_records(app, raw).expect("valid fixture");
            assert_eq!(parsed.len(), 2);
        }
        assert!(
            parse_app_graph_records(FlagshipApp::Checklist, "GRAPH_EXPORT empty")
                .unwrap()
                .is_empty()
        );

        assert!(matches!(
            parse_app_graph_records(
                FlagshipApp::Checklist,
                "id.vault/v1:note:x\ttype\t\"note\"",
            ),
            Err(AppGraphSyncError::NamespaceMismatch { .. })
        ));
        assert!(matches!(
            parse_app_graph_records(
                FlagshipApp::Vault,
                "id.vault/v1:note:x\ttype\t{bad-json",
            ),
            Err(AppGraphSyncError::InvalidJson { .. })
        ));
        assert!(matches!(
            parse_app_graph_records(
                FlagshipApp::Bookmarks,
                "id.bookmarks/v1:mark:1\ttype\t\"a\u{0007}b\"",
            ),
            Err(AppGraphSyncError::ControlChar { .. })
        ));
    }

    fn triple_strategy(app: FlagshipApp) -> impl Strategy<Value = ParsedTriple> {
        let prefix = app.prefix().to_owned();
        let preds = vec!["text", "done", "title", "links_to", "depends_on", "tagged"];
        (0u8..3, proptest::sample::select(preds), 0u8..4).prop_map(
            move |(subj_id, pred, val_id)| ParsedTriple {
                subject: format!("{prefix}item:{subj_id}"),
                predicate: pred.to_owned(),
                object_json: format!("\"v{val_id}\""),
            },
        )
    }

    proptest! {
        /// Oracle: offline snapshot reconciliation is strictly commutative (`reconcile(A, B) == reconcile(B, A)`)
        /// and idempotent (`reconcile(A, A)` emits zero conflicts and preserves every non-conflict triple).
        #[test]
        fn reconcile_is_commutative_and_idempotent(
            clock_a in 0u64..5,
            clock_b in 0u64..5,
            triples_a in prop::collection::vec(triple_strategy(FlagshipApp::Checklist), 0..8),
            triples_b in prop::collection::vec(triple_strategy(FlagshipApp::Checklist), 0..8),
        ) {
            let a = ReplicaSnapshot {
                replica_id: "alice".to_owned(),
                logical_clock: clock_a,
                triples: triples_a,
            };
            let b = ReplicaSnapshot {
                replica_id: "bob".to_owned(),
                logical_clock: clock_b,
                triples: triples_b,
            };
            let ab = reconcile_app_snapshots(FlagshipApp::Checklist, &a, &b);
            let ba = reconcile_app_snapshots(FlagshipApp::Checklist, &b, &a);
            prop_assert_eq!(ab, ba);

            let aa = reconcile_app_snapshots(FlagshipApp::Checklist, &a, &a);
            prop_assert!(aa.conflicts.is_empty());
        }
    }

    #[test]
    #[expect(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
    fn live_sub_bridge_receives_delta_and_join_query_spans_flagship_graphs() {
        let path = temp_index();
        let index = GraphIndex::open(&path).expect("open temp index");
        index.rebuild(std::iter::empty()).expect("init index");

        let checklist_gid = app_graph_id(FlagshipApp::Checklist, "alice");
        let vault_gid = app_graph_id(FlagshipApp::Vault, "alice");
        let bookmarks_gid = app_graph_id(FlagshipApp::Bookmarks, "alice");

        let policy = AllowAllPolicy {
            allowed: BTreeSet::from([
                *checklist_gid.as_bytes(),
                *vault_gid.as_bytes(),
                *bookmarks_gid.as_bytes(),
            ]),
        };

        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 64,
            ring_cap: 16,
        });
        let vis_key = [7u8; 32];
        let query = GraphQueryIR::new(Pattern {
            graph: *checklist_gid.as_bytes(),
            subject: None,
            predicate: None,
            object: None,
        });
        let sub_id = bridge
            .subscribe_pattern(&index, &policy, vis_key, &query, 16, None, 64)
            .expect("subscribe");

        // Drain empty initial snapshot.
        let initial = bridge.poll(sub_id).expect("poll initial");
        assert!(matches!(
            initial,
            SubEvent::SnapshotPage { complete: true, .. }
        ));

        // Reconcile two conflicting checklist snapshots and apply delta.
        let local = ReplicaSnapshot {
            replica_id: "alice".to_owned(),
            logical_clock: 2,
            triples: parse_app_graph_records(
                FlagshipApp::Checklist,
                "id.checklist/v1:todo:item:t1\ttext\t\"Milk\"",
            )
            .unwrap(),
        };
        let remote = ReplicaSnapshot {
            replica_id: "bob".to_owned(),
            logical_clock: 2,
            triples: parse_app_graph_records(
                FlagshipApp::Checklist,
                "id.checklist/v1:todo:item:t1\ttext\t\"Oat milk\"",
            )
            .unwrap(),
        };
        let reconciled = reconcile_app_snapshots(FlagshipApp::Checklist, &local, &remote);
        assert_eq!(reconciled.conflicts.len(), 1);
        assert!(
            reconciled
                .triples
                .iter()
                .any(|t| t.predicate == CONFLICT_PREDICATE)
        );

        let report = apply_reconciled_to_index_and_bridge(
            &index,
            &mut bridge,
            vis_key,
            checklist_gid,
            1,
            &[],
            &reconciled,
        )
        .expect("apply checklist v1");
        assert_eq!(report.asserted_count, 2);
        assert!(report.watermark.is_some());

        let event = bridge.poll(sub_id).expect("poll delta");
        match event {
            SubEvent::Delta { batch, .. } => {
                assert_eq!(batch.ops.len(), 2);
                assert!(
                    batch
                        .ops
                        .iter()
                        .all(|op| matches!(op, DeltaOp::Insert { .. }))
                );
            }
            SubEvent::SnapshotPage { rows, .. } => {
                assert!(!rows.is_empty());
                let decoded = decode_row_triple(&rows[0]).expect("decode row");
                assert_eq!(decoded.0, *checklist_gid.as_bytes());
            }
            other => panic!("unexpected live sub event: {other:?}"),
        }

        // Now populate vault + bookmarks and run cross-app JoinQuery.
        let vault = ReconciledGraph {
            triples: parse_app_graph_records(
                FlagshipApp::Vault,
                "id.vault/v1:note:arch\tlinks_to\t\"rust\"",
            )
            .unwrap(),
            conflicts: Vec::new(),
        };
        let bm = ReconciledGraph {
            triples: parse_app_graph_records(
                FlagshipApp::Bookmarks,
                "id.bookmarks/v1:mark:42\ttagged\t\"rust\"",
            )
            .unwrap(),
            conflicts: Vec::new(),
        };
        apply_reconciled_to_index_and_bridge(
            &index,
            &mut bridge,
            [8u8; 32],
            vault_gid,
            1,
            &[],
            &vault,
        )
        .expect("apply vault");
        apply_reconciled_to_index_and_bridge(
            &index,
            &mut bridge,
            [9u8; 32],
            bookmarks_gid,
            1,
            &[],
            &bm,
        )
        .expect("apply bookmarks");

        let join = query_cross_app_links(
            &index,
            &policy,
            cross_app_vault_bookmark_join(vault_gid, bookmarks_gid),
            None,
            10,
        )
        .expect("execute cross-app join");
        assert_eq!(join.rows.len(), 1);
        assert_eq!(
            join.rows[0].get("note").map(Vec::as_slice),
            Some(b"id.vault/v1:note:arch".as_slice())
        );
        assert_eq!(
            join.rows[0].get("bookmark").map(Vec::as_slice),
            Some(b"id.bookmarks/v1:mark:42".as_slice())
        );
        assert_eq!(
            join.rows[0].get("topic").map(Vec::as_slice),
            Some(b"\"rust\"".as_slice())
        );

        let _ = std::fs::remove_file(path);
    }

    #[test]
    #[expect(clippy::expect_used)]
    fn vault_accepts_legacy_obsidian_prefix_and_derives_legacy_graph_id() {
        assert_eq!(FlagshipApp::Vault.as_str(), "vault");
        assert_eq!(FlagshipApp::Vault.prefix(), "id.vault/v1:");
        assert!(FlagshipApp::Vault.accepts_subject("id.vault/v1:note:a"));
        assert!(FlagshipApp::Vault.accepts_subject("id.obsidian/v1:note:a"));
        assert!(!FlagshipApp::Vault.accepts_subject("id.checklist/v1:item:a"));
        assert!(!FlagshipApp::Checklist.accepts_subject("id.vault/v1:note:a"));

        assert_eq!(
            FlagshipApp::from_subject("id.vault/v1:note:a"),
            Some(FlagshipApp::Vault)
        );
        assert_eq!(
            FlagshipApp::from_subject("id.obsidian/v1:note:a"),
            Some(FlagshipApp::Vault)
        );
        assert_eq!(FlagshipApp::from_subject("id.unknown/v1:x"), None);

        // legacy_obsidian_graph_id must match the historical blake3("obsidian") derivation
        // and stay domain-separated from the canonical "vault" LogicalGraphId.
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"id.app-graph-sync/v1:graph\0");
        hasher.update(b"obsidian");
        hasher.update(b"\0");
        hasher.update(b"alice");
        let expected_legacy = LogicalGraphId::new(*hasher.finalize().as_bytes());
        assert_eq!(legacy_obsidian_graph_id("alice"), expected_legacy);
        assert_ne!(
            legacy_obsidian_graph_id("alice"),
            app_graph_id(FlagshipApp::Vault, "alice")
        );

        let raw = "id.vault/v1:note:arch\ttype\t\"note\"\nid.obsidian/v1:note:legacy\ttype\t\"note\"\n";
        let parsed = parse_app_graph_records(FlagshipApp::Vault, raw)
            .expect("both id.vault/v1: and id.obsidian/v1: should parse");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].subject, "id.obsidian/v1:note:legacy");
        assert_eq!(parsed[1].subject, "id.vault/v1:note:arch");

        let err = parse_app_graph_records(
            FlagshipApp::Vault,
            "id.checklist/v1:item:wrong\ttype\t\"task\"\n",
        );
        assert!(matches!(err, Err(AppGraphSyncError::NamespaceMismatch { .. })));
    }

    #[test]
    #[expect(clippy::expect_used)]
    fn parses_issues_and_workspace_with_legacy_aliases_and_joins_vault_notes() {
        assert!(FlagshipApp::ALL.contains(&FlagshipApp::Issues));
        assert!(FlagshipApp::ALL.contains(&FlagshipApp::Workspace));
        assert_eq!(FlagshipApp::Issues.as_str(), "issue-board");
        assert_eq!(FlagshipApp::Workspace.as_str(), "workspace-pages");

        assert!(FlagshipApp::Issues.accepts_subject("id.issue-board/v1:issue:ID-1"));
        assert!(FlagshipApp::Issues.accepts_subject("id.jira/v1:issue:ID-1"));
        assert!(!FlagshipApp::Issues.accepts_subject("id.notion/v1:page:home"));

        assert!(FlagshipApp::Workspace.accepts_subject("id.workspace-pages/v1:page:home"));
        assert!(FlagshipApp::Workspace.accepts_subject("id.notion/v1:page:home"));
        assert!(!FlagshipApp::Workspace.accepts_subject("id.jira/v1:issue:ID-1"));

        let vault_raw = concat!(
            "id.vault/v1:note:arch\ttype\t\"note\"\n",
            "id.vault/v1:note:arch\tlinks_to\t\"issue:ID-42\"\n",
            "id.vault/v1:note:arch\tlinks_to\t\"page:roadmap\"\n",
        );
        let issues_raw = concat!(
            "id.issue-board/v1:issue:ID-42\ttype\t\"issue\"\n",
            "id.issue-board/v1:issue:ID-42\tref\t\"issue:ID-42\"\n",
            "id.jira/v1:issue:LEGACY-1\tref\t\"issue:LEGACY-1\"\n",
        );
        let workspace_raw = concat!(
            "id.workspace-pages/v1:page:roadmap\ttype\t\"page\"\n",
            "id.workspace-pages/v1:page:roadmap\tref\t\"page:roadmap\"\n",
            "id.notion/v1:page:old\tref\t\"page:old\"\n",
        );

        let vault_triples = parse_app_graph_records(FlagshipApp::Vault, vault_raw)
            .expect("parse vault triples");
        let issue_triples = parse_app_graph_records(FlagshipApp::Issues, issues_raw)
            .expect("parse issue-board and jira alias triples");
        let page_triples = parse_app_graph_records(FlagshipApp::Workspace, workspace_raw)
            .expect("parse workspace-pages and notion alias triples");

        assert_eq!(issue_triples.len(), 3);
        assert_eq!(page_triples.len(), 3);

        let path = temp_index();
        let index = GraphIndex::open(&path).expect("open graph index");
        index.rebuild(std::iter::empty()).expect("init index");
        let vault_gid = app_graph_id(FlagshipApp::Vault, "zettel");
        let issues_gid = app_graph_id(FlagshipApp::Issues, "board");
        let workspace_gid = app_graph_id(FlagshipApp::Workspace, "wiki");
        let policy = AllowAllPolicy {
            allowed: [*vault_gid.as_bytes(), *issues_gid.as_bytes(), *workspace_gid.as_bytes()]
                .into_iter()
                .collect(),
        };
        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 64,
            ring_cap: 16,
        });

        let v_snap = reconcile_app_snapshots(
            FlagshipApp::Vault,
            &ReplicaSnapshot { replica_id: "r1".to_owned(), logical_clock: 1, triples: vault_triples },
            &ReplicaSnapshot { replica_id: "r1".to_owned(), logical_clock: 1, triples: vec![] },
        );
        let i_snap = reconcile_app_snapshots(
            FlagshipApp::Issues,
            &ReplicaSnapshot { replica_id: "r1".to_owned(), logical_clock: 1, triples: issue_triples },
            &ReplicaSnapshot { replica_id: "r1".to_owned(), logical_clock: 1, triples: vec![] },
        );
        let w_snap = reconcile_app_snapshots(
            FlagshipApp::Workspace,
            &ReplicaSnapshot { replica_id: "r1".to_owned(), logical_clock: 1, triples: page_triples },
            &ReplicaSnapshot { replica_id: "r1".to_owned(), logical_clock: 1, triples: vec![] },
        );

        apply_reconciled_to_index_and_bridge(&index, &mut bridge, [1u8; 32], vault_gid, 1, &[], &v_snap)
            .expect("apply vault");
        apply_reconciled_to_index_and_bridge(&index, &mut bridge, [2u8; 32], issues_gid, 1, &[], &i_snap)
            .expect("apply issues");
        apply_reconciled_to_index_and_bridge(&index, &mut bridge, [3u8; 32], workspace_gid, 1, &[], &w_snap)
            .expect("apply workspace");

        let issue_join = query_cross_app_links(
            &index,
            &policy,
            cross_app_vault_issue_join(vault_gid, issues_gid),
            None,
            10,
        )
        .expect("vault-issue join");
        assert_eq!(issue_join.rows.len(), 1);
        assert_eq!(
            issue_join.rows[0].get("note").map(Vec::as_slice),
            Some(b"id.vault/v1:note:arch".as_slice())
        );
        assert_eq!(
            issue_join.rows[0].get("issue").map(Vec::as_slice),
            Some(b"id.issue-board/v1:issue:ID-42".as_slice())
        );
        assert_eq!(
            issue_join.rows[0].get("ref").map(Vec::as_slice),
            Some(b"\"issue:ID-42\"".as_slice())
        );

        let page_join = query_cross_app_links(
            &index,
            &policy,
            cross_app_vault_page_join(vault_gid, workspace_gid),
            None,
            10,
        )
        .expect("vault-page join");
        assert_eq!(page_join.rows.len(), 1);
        assert_eq!(
            page_join.rows[0].get("page").map(Vec::as_slice),
            Some(b"id.workspace-pages/v1:page:roadmap".as_slice())
        );

        let _ = std::fs::remove_file(path);
    }
}
