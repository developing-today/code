//! The fan-out query path: exact cosine scan on every selected
//! shard in parallel (top-k each), merged by distance.
//!
//! Exactness: each shard returns its own exact top-k, so the global
//! top-k is contained in the union and the merge is exact — the
//! property the restore parity run checked live (7/7 held-out
//! queries identical to the monolith). Tests re-prove it offline
//! against a single-store oracle.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use rusqlite::Connection;

use super::content::ContentStores;
use super::{ShardInfo, ShardSet, Tier, TierCeiling};
use crate::backend::SearchBackend;
use crate::embed::ModelQueryEmbedder;
use crate::error::{Error, Result};
use crate::filters::{Filters, turso_vector_scan_stmt};
use crate::turso::qvec_json;
use crate::types::{
    BranchHit, BranchPools, BranchQuery, ChunkDetail, MessageRow, NeighborRow, Stmt, VectorBackend,
};

/// One merged hit with its provenance.
#[derive(Debug, Clone, PartialEq)]
pub struct ShardHit {
    pub chunk_id: i64,
    pub dist: f64,
    pub tier: Tier,
    pub shard: String,
    /// The corpus (staging unit) the hit's shard was promoted
    /// from, from the shard manifest's `source_unit` (#16880).
    /// `None` for an unattributed shard.
    pub corpus: Option<String>,
}

pub struct FanoutQuery<'a> {
    pub qvec: &'a [f32],
    pub shard_top_k: usize,
    pub global_top_k: usize,
    pub filters: &'a Filters,
    /// Manifest topics to scope to (`None` = every topic).
    pub topics: Option<&'a [String]>,
    pub ceiling: TierCeiling,
}

/// One vector branch of a fan-out: the shards scanned in one
/// embedding space and the hits that branch contributed before
/// fusion (#18634). The query trace records each branch's model
/// through the per-candidate provenance (`BranchPools::
/// candidate_models`); this summary is the branch-level record.
#[derive(Debug, Clone, PartialEq)]
pub struct FanoutBranch {
    pub model: String,
    pub shards: Vec<String>,
    pub hits: usize,
}

#[derive(Debug, Clone)]
pub struct FanoutResult {
    pub hits: Vec<ShardHit>,
    /// Names of the shards that were scanned (selection order).
    pub scanned: Vec<String>,
    /// The vector branches the hits came from, in the order their
    /// models first appear in the scanned set. A single-model
    /// fan-out has exactly one branch.
    pub branches: Vec<FanoutBranch>,
}

/// Merge per-shard hits: ascending distance; ties by tier merge rank
/// (internal first), then shard name, then chunk id. A chunk id seen
/// twice (a re-shard in flight) is kept once, at its best position.
/// Hits without a finite distance are dropped.
pub fn merge_top_k(hits: Vec<ShardHit>, k: usize) -> Vec<ShardHit> {
    let mut hits: Vec<ShardHit> = hits.into_iter().filter(|h| h.dist.is_finite()).collect();
    hits.sort_by(|a, b| {
        a.dist
            .total_cmp(&b.dist)
            .then(a.tier.merge_rank().cmp(&b.tier.merge_rank()))
            .then_with(|| a.shard.cmp(&b.shard))
            .then(a.chunk_id.cmp(&b.chunk_id))
    });
    let mut seen = BTreeSet::new();
    hits.retain(|h| seen.insert(h.chunk_id));
    hits.truncate(k);
    hits
}

/// Scan one shard. The last line of defence for the tier ceiling:
/// even a caller that hands in a shard it should not have refuses
/// here, before any statement is sent.
fn scan_one(
    set: &ShardSet,
    shard: &ShardInfo,
    ceiling: TierCeiling,
    stmt: &Stmt,
) -> Result<Vec<ShardHit>> {
    if !ceiling.admits(shard.tier) {
        return Err(Error::fatal(format!(
            "shard fan-out: refusing to scan {} (tier {} above ceiling {})",
            shard.name, shard.tier, ceiling.0
        )));
    }
    let t = set.transport(&shard.name).ok_or_else(|| {
        Error::backend(format!(
            "shard fan-out: {} has no open transport",
            shard.name
        ))
    })?;
    let rows = t
        .pipeline(std::slice::from_ref(stmt))
        .map_err(|e| Error::backend(format!("shard {}: {e}", shard.name)))?
        .into_iter()
        .next()
        .unwrap_or_default();
    Ok(rows
        .iter()
        .filter_map(|r| {
            Some(ShardHit {
                chunk_id: r.get_i64("cid")?,
                dist: r.get_f64("dist")?,
                tier: shard.tier,
                shard: shard.name.clone(),
                corpus: shard.source_unit.clone(),
            })
        })
        .collect())
}

/// The session-filter gate for the fan-out (#34290): the scan
/// statement's session-filter subquery joins messages / sessions /
/// session_labels *inside each shard*, so every selected shard
/// must carry the per-shard session metadata. A shard without it
/// fails the query loudly, naming the shard — before #34290 no
/// shard carried the tables and every filtered query was refused
/// here, which is what kept the filtered path on the monolith
/// (blocker B2 of the monolith-retirement preflight).
fn require_session_metadata(shards: &[&ShardInfo], filters: &Filters) -> Result<()> {
    let (session_clauses, _) = filters.session_clauses("s2", "l2");
    if session_clauses.is_empty() {
        return Ok(());
    }
    for s in shards {
        if !s.session_metadata {
            return Err(Error::fatal(format!(
                "shard fan-out: shard {} carries no session metadata \
                 (messages/sessions/session_labels), so it cannot evaluate \
                 session-level filters ({}); the shard pipeline's metadata \
                 step (#34290) has not reached it",
                s.name,
                filters.describe()
            )));
        }
    }
    Ok(())
}

/// Fan the exact scan out to the caller's shards in parallel and
/// merge. A failing shard fails the query: a partial answer that
/// silently omits a shard is worse than an error.
pub fn fanout_scan(set: &ShardSet, q: &FanoutQuery<'_>) -> Result<FanoutResult> {
    if q.qvec.is_empty() {
        return Err(Error::fatal("shard fan-out: empty query vector"));
    }
    // Corpus scope (#16880) rides `filters`, like the ceiling:
    // enforced at shard selection, before any branch query runs.
    let corpora = (!q.filters.corpora.is_empty()).then_some(q.filters.corpora.as_slice());
    let shards = set.select_scoped(q.ceiling, q.topics, corpora)?;
    require_session_metadata(&shards, q.filters)?;
    // M1 (#7646): never merge across embedding models. Discovery
    // already refused shards that disagree with the consumer, but
    // the scanned set itself is checked here so a set assembled
    // from more than one discovery still cannot mix identities.
    if let Some(first) = shards.first() {
        for s in &shards[1..] {
            if s.embedding_model != first.embedding_model {
                return Err(Error::fatal(format!(
                    "shard fan-out: scanned set mixes embedding models — shard {} records `{}` but shard {} records `{}`; vectors from different embedding models are not comparable, refusing to merge",
                    first.name, first.embedding_model, s.name, s.embedding_model
                )));
            }
        }
    }
    let stmt = turso_vector_scan_stmt(
        set.vec_table(),
        q.filters,
        &qvec_json(q.qvec),
        q.shard_top_k,
    );
    let per_shard: Vec<Result<Vec<ShardHit>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = shards
            .iter()
            .map(|s| scope.spawn(|| scan_one(set, s, q.ceiling, &stmt)))
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(Error::backend("shard scan worker panicked")))
            })
            .collect()
    });
    let mut all = Vec::new();
    for r in per_shard {
        all.extend(r?);
    }
    let hits = merge_top_k(all, q.global_top_k);
    let branches = match shards.first() {
        Some(first) => vec![FanoutBranch {
            model: first.embedding_model.clone(),
            shards: shards.iter().map(|s| s.name.clone()).collect(),
            hits: hits.len(),
        }],
        None => Vec::new(),
    };
    Ok(FanoutResult {
        hits,
        scanned: shards.iter().map(|s| s.name.clone()).collect(),
        branches,
    })
}

pub struct MultiFanoutQuery<'a> {
    /// One query vector per embedding model, embedded in that
    /// model's own space. Every model present in the scanned set
    /// must have an entry; a missing one is a fatal error, never a
    /// substitution.
    pub vectors: &'a [(String, Vec<f32>)],
    pub shard_top_k: usize,
    pub global_top_k: usize,
    pub filters: &'a Filters,
    /// Manifest topics to scope to (`None` = every topic).
    pub topics: Option<&'a [String]>,
    pub ceiling: TierCeiling,
    /// The RRF constant for fusing the per-model branches by rank.
    pub rrf_k: usize,
}

/// Fuse per-model branch rankings by reciprocal rank: each branch
/// contributes `1 / (rrf_k + rank)` to a chunk's score, and the
/// fused order is (-score, best rank, chunk_id) — the same sort
/// key as the FTS/vector fusion in `crate::fusion`. Raw distances
/// are never compared across branches: scores from different
/// embedding spaces are not comparable (design #9092 section 6).
/// A chunk appearing in two branches (a re-shard in flight) sums
/// both contributions and keeps its best rank for the tie-break.
pub fn fuse_model_branches(branches: &[Vec<ShardHit>], rrf_k: usize, k: usize) -> Vec<ShardHit> {
    use std::collections::HashMap;
    struct Acc {
        hit: ShardHit,
        score: f64,
        best_rank: usize,
    }
    let mut by_id: HashMap<i64, Acc> = HashMap::new();
    let mut order: Vec<i64> = Vec::new();
    for branch in branches {
        for (i, hit) in branch.iter().enumerate() {
            let rank = i + 1;
            match by_id.get_mut(&hit.chunk_id) {
                Some(acc) => {
                    acc.score += 1.0 / (rrf_k + rank) as f64;
                    acc.best_rank = acc.best_rank.min(rank);
                }
                None => {
                    order.push(hit.chunk_id);
                    by_id.insert(
                        hit.chunk_id,
                        Acc {
                            hit: hit.clone(),
                            score: 1.0 / (rrf_k + rank) as f64,
                            best_rank: rank,
                        },
                    );
                }
            }
        }
    }
    let mut accs: Vec<Acc> = order
        .into_iter()
        .map(|id| by_id.remove(&id).unwrap())
        .collect();
    accs.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.best_rank.cmp(&b.best_rank))
            .then(a.hit.chunk_id.cmp(&b.hit.chunk_id))
    });
    accs.truncate(k);
    accs.into_iter().map(|a| a.hit).collect()
}

/// The mixed-model fan-out (#18634, design #9092 section 6): group
/// the selected shards by their recorded `embedding_model`, scan
/// each group with that model's own query vector, and fuse the
/// per-model branches by rank. A set whose shards all share one
/// model takes exactly the [`fanout_scan`] path, so single-model
/// output is unchanged.
pub fn fanout_scan_multi(set: &ShardSet, q: &MultiFanoutQuery<'_>) -> Result<FanoutResult> {
    let corpora = (!q.filters.corpora.is_empty()).then_some(q.filters.corpora.as_slice());
    let shards = set.select_scoped(q.ceiling, q.topics, corpora)?;
    require_session_metadata(&shards, q.filters)?;
    // Group by model, preserving selection order within and across
    // groups (first appearance).
    let mut groups: Vec<(String, Vec<&ShardInfo>)> = Vec::new();
    for s in &shards {
        match groups.iter_mut().find(|(m, _)| *m == s.embedding_model) {
            Some((_, members)) => members.push(s),
            None => groups.push((s.embedding_model.clone(), vec![s])),
        }
    }
    if groups.len() <= 1 {
        // Single-model (or empty): the existing path, byte-identical.
        let model = groups.first().map(|(m, _)| m.clone());
        let qvec: &[f32] = match &model {
            Some(m) => q
                .vectors
                .iter()
                .find(|(vm, _)| vm == m)
                .map(|(_, v)| v.as_slice())
                .ok_or_else(|| {
                    Error::fatal(format!(
                        "shard fan-out: no query vector supplied for embedding model `{m}`"
                    ))
                })?,
            None => &[],
        };
        if model.is_none() {
            return Ok(FanoutResult {
                hits: Vec::new(),
                scanned: Vec::new(),
                branches: Vec::new(),
            });
        }
        return fanout_scan(
            set,
            &FanoutQuery {
                qvec,
                shard_top_k: q.shard_top_k,
                global_top_k: q.global_top_k,
                filters: q.filters,
                topics: q.topics,
                ceiling: q.ceiling,
            },
        );
    }
    let mut branch_hits: Vec<Vec<ShardHit>> = Vec::with_capacity(groups.len());
    let mut branches: Vec<FanoutBranch> = Vec::with_capacity(groups.len());
    let mut scanned: Vec<String> = Vec::new();
    for (model, members) in &groups {
        let qvec = q
            .vectors
            .iter()
            .find(|(vm, _)| vm == model)
            .map(|(_, v)| v.as_slice())
            .ok_or_else(|| {
                Error::fatal(format!(
                    "shard fan-out: no query vector supplied for embedding model `{model}`; \
                     refusing to scan its shards with another space's vector"
                ))
            })?;
        if qvec.is_empty() {
            return Err(Error::fatal("shard fan-out: empty query vector"));
        }
        let stmt =
            turso_vector_scan_stmt(set.vec_table(), q.filters, &qvec_json(qvec), q.shard_top_k);
        let per_shard: Vec<Result<Vec<ShardHit>>> = std::thread::scope(|scope| {
            let handles: Vec<_> = members
                .iter()
                .map(|s| scope.spawn(|| scan_one(set, s, q.ceiling, &stmt)))
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err(Error::backend("shard scan worker panicked")))
                })
                .collect()
        });
        let mut all = Vec::new();
        for r in per_shard {
            all.extend(r?);
        }
        let merged = merge_top_k(all, q.global_top_k);
        branches.push(FanoutBranch {
            model: model.clone(),
            shards: members.iter().map(|s| s.name.clone()).collect(),
            hits: merged.len(),
        });
        scanned.extend(members.iter().map(|s| s.name.clone()));
        branch_hits.push(merged);
    }
    Ok(FanoutResult {
        hits: fuse_model_branches(&branch_hits, q.rrf_k, q.global_top_k),
        scanned,
        branches,
    })
}

/// Periodic shard re-discovery for a serving [`ShardedBackend`]
/// (#6666 slice 1): re-open the shard set from `spec` on an
/// interval and swap it in atomically when its snapshot changes,
/// so new shards and promotion batches are observed without a
/// restart. The swap is the whole mechanism: the result cache is
/// snapshot-bound (#9943), so a changed `snapshot_id()` invalidates
/// cached results on the next query.
pub struct ShardRefresh {
    spec: String,
    ceiling: TierCeiling,
    interval: Duration,
    /// Mixed-model discovery opt-in (#18703): re-discovery must
    /// re-open the set with the same opt-in the initial discovery
    /// used, or a mixed set that was admitted at startup would be
    /// refused at the first refresh and silently keep serving the
    /// stale set forever.
    allow_mixed_models: bool,
    last_check: Mutex<Instant>,
}

/// A [`SearchBackend`] that serves the **vector** branch from the
/// shard core and delegates the rest (details, neighbors,
/// messages, notes) to the wrapped backend — the libSQL monolith
/// until cutover — or to the tier content stores when they are
/// attached and the successor switch is on (#6664). Chunk ids are
/// the monolith's (the shards were restored from it with ids
/// preserved), so either side hydrates what the shards ranked.
///
/// The keyword branch is served by the tier keyword stores when
/// they are attached (#34290): each store answers the monolith's
/// own FTS statement over its own chunks and the rankings merge
/// by rank interleave. Without keyword stores the branch stays on
/// the wrapped monolith, exactly as before (the MVCC scan shards
/// and content stores can hold no `chunks_fts` — #5669 deviation,
/// #5755 FTS gap; see [`super::keyword`]). Session-level filters
/// (--kind/--topic/--project/--client/--since/--until) are served
/// by the fan-out itself: shards carry per-shard session metadata
/// (messages link rows, sessions, session_labels) since #34290,
/// and a filtered query that selects a shard without it fails
/// loudly, naming the shard (see [`require_session_metadata`]).
pub struct ShardedBackend<B> {
    inner: B,
    set: RwLock<Arc<ShardSet>>,
    refresh: Option<ShardRefresh>,
    topics: Option<Vec<String>>,
    /// Per-query diagnostics recorded during `branch_pools` (the
    /// monolith-fallback notices, #6665). `notes()` surfaces them;
    /// `run_search` folds late notes in after the branches run, so
    /// a fallback taken mid-search is reported in the envelope.
    fallback_notes: Mutex<Vec<String>>,
    /// Tier content stores for hydration (#6664), when attached.
    content: Option<Arc<ContentStores>>,
    /// Tier keyword stores for the FTS branch (#34290), when
    /// attached.
    keyword: Option<Arc<super::keyword::KeywordStores>>,
    /// Per-model query embedder for mixed-model sets (#18634),
    /// when attached. Without it a mixed-model scanned set is
    /// refused, exactly as before this slice.
    model_embedder: Option<Arc<dyn ModelQueryEmbedder>>,
    /// Source registry for occurrence attribution (#3125 slice 6),
    /// when attached: `lookup_by_hash` resolves each occurrence's
    /// source locator to its registered root. Absent, occurrence
    /// rows are unattributed exactly as before.
    source_registry: Mutex<Option<Connection>>,
    /// Stage registry for the corpus watermark (#18630, design
    /// #9092 section 5.1), when attached: `branch_pools` reads the
    /// watermark the promote gate maintains and carries it into
    /// the pools, so every search response reports
    /// `versions.corpus_watermark`. Absent, the envelope reports
    /// null — absence is not an observation.
    stage_registry: Mutex<Option<Connection>>,
    /// The successor switch (#6664): serve hydration from
    /// `content` instead of the wrapped monolith. The service's
    /// successor protocol field (coordination issue #5668) maps
    /// onto this flag; shipped `--expand` semantics are unchanged.
    hydrate_from_content: bool,
}

impl<B: SearchBackend> ShardedBackend<B> {
    pub fn new(inner: B, set: Arc<ShardSet>) -> ShardedBackend<B> {
        ShardedBackend {
            inner,
            set: RwLock::new(set),
            refresh: None,
            topics: None,
            fallback_notes: Mutex::new(Vec::new()),
            model_embedder: None,
            content: None,
            keyword: None,
            source_registry: Mutex::new(None),
            stage_registry: Mutex::new(None),
            hydrate_from_content: false,
        }
    }

    /// Attach tier content stores and choose whether hydration
    /// (chunk details, neighbors, message) is served from them
    /// (#6664) instead of the wrapped monolith. With `enabled`
    /// false the stores are inert: hydration stays on the monolith
    /// exactly as before.
    pub fn with_content_stores(
        mut self,
        stores: Arc<ContentStores>,
        enabled: bool,
    ) -> ShardedBackend<B> {
        self.content = Some(stores);
        self.hydrate_from_content = enabled;
        self
    }

    fn content_if_enabled(&self) -> Option<&ContentStores> {
        if self.hydrate_from_content {
            self.content.as_deref()
        } else {
            None
        }
    }

    /// Attach tier keyword stores (#34290): the FTS branch is
    /// served from them whenever a store admitted by the query's
    /// ceiling is connected. Without them the branch stays on the
    /// wrapped monolith, exactly as before.
    pub fn with_keyword_stores(
        mut self,
        stores: Arc<super::keyword::KeywordStores>,
    ) -> ShardedBackend<B> {
        self.keyword = Some(stores);
        self
    }

    /// Scope vector scans to these manifest topics.
    pub fn with_topics(mut self, topics: Vec<String>) -> ShardedBackend<B> {
        self.topics = Some(topics);
        self
    }

    /// Attach the per-model query embedder for mixed-model shard
    /// sets (#18634): when the scanned set carries more than one
    /// `embedding_model`, the query is embedded once per model
    /// through this embedder and the branches are fused by rank.
    /// Without it, a mixed set is refused.
    pub fn with_model_embedder(
        mut self,
        embedder: Arc<dyn ModelQueryEmbedder>,
    ) -> ShardedBackend<B> {
        self.model_embedder = Some(embedder);
        self
    }

    /// Attach a source registry for occurrence attribution (#3125
    /// slice 6). The connection is the caller's — typically the
    /// phase-4 catalog database holding `source_registry`'s tables —
    /// and is used read-only by occurrence lookups (resolution never
    /// creates or alters rows beyond the registry's own additive
    /// `ensure`). Without it, `occurrences` serves unattributed rows
    /// exactly as before; serving-side wiring of the catalog path is
    /// the named next slice.
    pub fn with_source_registry(self, conn: Connection) -> ShardedBackend<B> {
        *self
            .source_registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(conn);
        self
    }

    /// Attach a stage registry for the corpus watermark (#18630).
    /// The connection is the caller's — typically the staging
    /// registry database the promote gate writes — and is used
    /// read-only by `branch_pools`: each fan-out reads the current
    /// watermark, so a promotion is reflected on the next search
    /// (the design's "reads it at start and on shard refresh",
    /// #9092 section 5.1, with fan-out as the read point). Without
    /// it, pools carry no watermark and the envelope reports null
    /// exactly as before.
    pub fn with_stage_registry(self, conn: Connection) -> ShardedBackend<B> {
        *self
            .stage_registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(conn);
        self
    }

    /// The corpus watermark from the attached stage registry, if
    /// any (#18630). A read failure leaves the pools without a
    /// watermark and records a diagnostic note — a watermark read
    /// must never fail a search, and absence is not an observation.
    fn current_watermark(&self) -> Option<i64> {
        let guard = self
            .stage_registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let conn = guard.as_ref()?;
        match crate::stage::corpus_watermark_value(conn) {
            Ok(value) => Some(value),
            Err(e) => {
                if let Ok(mut notes) = self.fallback_notes.lock() {
                    let note = format!("corpus watermark read failed; versions report null: {e}");
                    if !notes.contains(&note) {
                        notes.push(note);
                    }
                }
                None
            }
        }
    }

    pub fn inner(&self) -> &B {
        &self.inner
    }

    pub fn shard_set(&self) -> Arc<ShardSet> {
        self.set
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Enable periodic re-discovery (#6666 slice 1): every
    /// `interval`, the shard set is re-opened from `spec` at
    /// `ceiling` and swapped in when its snapshot changed. A
    /// zero interval disables the opportunistic checks (explicit
    /// [`ShardedBackend::refresh_shard_set`] calls still work).
    pub fn with_refresh(
        self,
        spec: String,
        ceiling: TierCeiling,
        interval: Duration,
    ) -> ShardedBackend<B> {
        self.with_refresh_options(spec, ceiling, interval, false)
    }

    /// [`ShardedBackend::with_refresh`] with the mixed-model
    /// discovery opt-in (#18703): re-discovery re-opens the set
    /// via `open_from_spec_with_options` with the same
    /// `allow_mixed_models` the caller's initial discovery used.
    pub fn with_refresh_options(
        mut self,
        spec: String,
        ceiling: TierCeiling,
        interval: Duration,
        allow_mixed_models: bool,
    ) -> ShardedBackend<B> {
        self.refresh = Some(ShardRefresh {
            spec,
            ceiling,
            interval,
            allow_mixed_models,
            // Backdate so the first query after the interval has
            // elapsed checks; construction itself just discovered.
            last_check: Mutex::new(Instant::now()),
        });
        self
    }

    /// Re-open the shard set from the refresh spec now and swap it
    /// in if its snapshot changed. Returns true when a swap
    /// happened. A discovery failure keeps the current set and
    /// records a diagnostic note; it never fails the caller.
    pub fn refresh_shard_set(&self) -> bool {
        let Some(refresh) = &self.refresh else {
            return false;
        };
        let new = match super::open_from_spec_with_options(
            &refresh.spec,
            refresh.ceiling,
            self.set
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .vec_table(),
            refresh.allow_mixed_models,
        ) {
            Ok(new) => new,
            Err(e) => {
                if let Ok(mut notes) = self.fallback_notes.lock() {
                    let note = format!("shard re-discovery failed; serving the previous set: {e}");
                    if !notes.contains(&note) {
                        notes.push(note);
                    }
                }
                return false;
            }
        };
        let mut guard = self
            .set
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.snapshot_id() == new.snapshot_id() {
            return false;
        }
        *guard = new;
        true
    }

    /// The shard set to serve from: when refresh is configured and
    /// the interval has elapsed, re-discover first (the check is
    /// cheap and at most once per interval per backend).
    fn current_set(&self) -> Arc<ShardSet> {
        if let Some(refresh) = &self.refresh
            && !refresh.interval.is_zero()
            && let Ok(mut last) = refresh.last_check.lock()
            && last.elapsed() >= refresh.interval
        {
            *last = Instant::now();
            drop(last);
            self.refresh_shard_set();
        }
        self.shard_set()
    }
}

fn vector_pool(
    set: &ShardSet,
    topics: Option<&[String]>,
    q: &BranchQuery,
    filters: &Filters,
    model_embedder: Option<&dyn ModelQueryEmbedder>,
) -> Result<(
    Vec<BranchHit>,
    std::collections::HashMap<i64, String>,
    std::collections::HashMap<i64, String>,
    Option<String>,
)> {
    let Some(qvec) = q.query_vector.as_deref() else {
        return Ok((
            Vec::new(),
            std::collections::HashMap::new(),
            std::collections::HashMap::new(),
            None,
        ));
    };
    if q.vector_backend != VectorBackend::Scan {
        return Err(Error::fatal(
            "--vector-backend index modes are not available on the shard fan-out \
             (exact-cosine scan only)",
        ));
    }
    let ceiling = TierCeiling::from_sensitivity(filters.max_sensitivity);
    // Mixed-model sets (#18634): when the selected shards record
    // more than one embedding model, embed the query once per
    // model and fuse the branches by rank. The selection mirrors
    // the one fanout_scan performs, so the models seen here are
    // the models scanned below.
    let corpora_sel = (!filters.corpora.is_empty()).then_some(filters.corpora.as_slice());
    let selected = set.select_scoped(ceiling, topics, corpora_sel)?;
    let mut models_present: Vec<&str> = Vec::new();
    for s in &selected {
        if !models_present.contains(&s.embedding_model.as_str()) {
            models_present.push(s.embedding_model.as_str());
        }
    }
    let (res, branch_note) = if models_present.len() > 1 {
        let embedder = model_embedder.ok_or_else(|| {
            Error::fatal(format!(
                "shard fan-out: scanned set mixes embedding models ({}); \
                 no per-model embedder is attached to this backend, so the \
                 query cannot be embedded per model \u{2014} refusing to merge \
                 incomparable spaces",
                models_present.join(", ")
            ))
        })?;
        let text = q.query_text.as_deref().ok_or_else(|| {
            Error::fatal(
                "shard fan-out: mixed-model set needs the query text to embed \
                 once per model, and this call carries none",
            )
        })?;
        let mut vectors = Vec::with_capacity(models_present.len());
        for m in &models_present {
            vectors.push((m.to_string(), embedder.embed_query_for_model(m, text, 0)?));
        }
        let res = fanout_scan_multi(
            set,
            &MultiFanoutQuery {
                vectors: &vectors,
                shard_top_k: q.shard_top_k,
                global_top_k: q.global_top_k,
                filters,
                topics,
                ceiling,
                rrf_k: atlas_proto::SearchParametersV1::default().rrf_k,
            },
        )?;
        let note = format!(
            "vector branch fused by rank (RRF) across {} embedding models: {}",
            res.branches.len(),
            res.branches
                .iter()
                .map(|b| format!("{} ({} shards, {} hits)", b.model, b.shards.len(), b.hits))
                .collect::<Vec<_>>()
                .join(", ")
        );
        (res, Some(note))
    } else {
        (
            fanout_scan(
                set,
                &FanoutQuery {
                    qvec,
                    shard_top_k: q.shard_top_k,
                    global_top_k: q.global_top_k,
                    filters,
                    topics,
                    ceiling,
                },
            )?,
            None,
        )
    };
    // M5 provenance (#7647): each hit's shard manifest
    // `embedding_model`, keyed by chunk id for the query trace.
    let model_by_shard: std::collections::HashMap<&str, &str> = set
        .shards()
        .iter()
        .map(|s| (s.name.as_str(), s.embedding_model.as_str()))
        .collect();
    let mut candidate_models = std::collections::HashMap::new();
    // Corpus provenance (#16880), beside the model provenance:
    // each hit's corpus is its shard's recorded `source_unit`.
    let mut candidate_corpora = std::collections::HashMap::new();
    let hits = res
        .hits
        .into_iter()
        .map(|h| {
            if let Some(m) = model_by_shard.get(h.shard.as_str()) {
                candidate_models.insert(h.chunk_id, m.to_string());
            }
            if let Some(c) = &h.corpus {
                candidate_corpora.insert(h.chunk_id, c.clone());
            }
            BranchHit {
                chunk_id: h.chunk_id,
                dist: Some(h.dist),
            }
        })
        .collect();
    Ok((hits, candidate_models, candidate_corpora, branch_note))
}

impl<B: SearchBackend> SearchBackend for ShardedBackend<B> {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn snapshot_id(&self) -> Option<String> {
        // The shard set IS the corpus state for this backend: its
        // snapshot id moves on every re-shard / promotion, which
        // is exactly the result-cache invalidation signal (#9943).
        Some(self.current_set().snapshot_id())
    }

    fn vec_table(&self) -> &str {
        self.inner.vec_table()
    }

    fn notes(&self) -> Vec<String> {
        let mut notes = self.inner.notes();
        notes.push(format!(
            "vector branch served by shard fan-out over {} shards (snapshot {})",
            self.shard_set().shards().len(),
            &self.shard_set().snapshot_id()[..12]
        ));
        if let Ok(fallback) = self.fallback_notes.lock() {
            notes.extend(fallback.iter().cloned());
        }
        if let Some(keyword) = &self.keyword {
            let names = keyword.store_names(keyword.discovery_ceiling());
            if !names.is_empty() {
                notes.push(format!(
                    "keyword branch served by tier keyword stores: {}",
                    names.join(", ")
                ));
            }
            for r in &keyword.rejections {
                notes.push(format!(
                    "keyword store {} not connected: {}",
                    r.name, r.reason
                ));
            }
        }
        if let Some(content) = &self.content {
            if self.hydrate_from_content {
                let names: Vec<&str> = content.stores().iter().map(|s| s.name.as_str()).collect();
                notes.push(format!(
                    "hydration served by tier content stores: {}",
                    names.join(", ")
                ));
            }
            for r in &content.rejections {
                notes.push(format!(
                    "content store {} not connected: {}",
                    r.name, r.reason
                ));
            }
        }
        notes
    }

    fn has_vector_store(&self) -> Option<bool> {
        self.inner.has_vector_store()
    }

    fn branch_pools(&self, q: &BranchQuery, filters: &Filters) -> Result<BranchPools> {
        // Corpus scope (#16880) is enforced at shard selection in
        // the vector fan-out — session-filtered vector queries
        // included, since #34290 gave the shards session metadata.
        // The FTS branch cannot scope by corpus (the content stores
        // carry no per-corpus branch filter), so a scoped query
        // that asks for it fails closed here rather than serving
        // unscoped hits.
        if !filters.corpora.is_empty() && q.match_expr.is_some() {
            return Err(Error::fatal(
                "corpus scoping is unavailable for the FTS branch: keyword search \
                 carries no per-corpus branch filter (#16880)",
            ));
        }
        // FTS (if asked) from the tier keyword stores when they
        // are attached (#34290), else on the wrapped backend;
        // vector on the shards, concurrently; fusion happens
        // upstream over both. Session-level filters ride both
        // branches natively now: the fan-out evaluates them per
        // shard (gated by `require_session_metadata`) and the FTS
        // statement evaluates them inside each keyword store,
        // which carries sessions + session_labels.
        let fts_query = BranchQuery {
            query_text: None,
            match_expr: q.match_expr.clone(),
            query_vector: None,
            pool: q.pool,
            shard_top_k: q.shard_top_k,
            global_top_k: q.global_top_k,
            vector_backend: q.vector_backend,
        };
        let set = self.current_set();
        let (set, topics) = (&*set, self.topics.as_deref());
        let model_embedder = self.model_embedder.as_deref();
        std::thread::scope(|scope| {
            let vec_handle = q
                .query_vector
                .is_some()
                .then(|| scope.spawn(move || vector_pool(set, topics, q, filters, model_embedder)));
            let mut pools = BranchPools::default();
            if let Some(match_expr) = q.match_expr.as_deref() {
                let fts_ceiling = TierCeiling::from_sensitivity(filters.max_sensitivity);
                match self.keyword.as_deref().filter(|k| k.any(fts_ceiling)) {
                    Some(keyword) => {
                        pools.fts = keyword.fts_pool(filters, match_expr, q.pool, fts_ceiling)?;
                    }
                    None => {
                        pools.fts = self.inner.branch_pools(&fts_query, filters)?.fts;
                    }
                }
            }
            if let Some(h) = vec_handle {
                let (hits, models, corpora, branch_note) = h
                    .join()
                    .map_err(|_| Error::backend("shard vector branch panicked"))??;
                pools.vector = hits;
                pools.candidate_models = models;
                pools.candidate_corpora = corpora;
                if let Some(note) = branch_note
                    && let Ok(mut fallback) = self.fallback_notes.lock()
                    && !fallback.contains(&note)
                {
                    fallback.push(note);
                }
            }
            pools.corpus_watermark = self.current_watermark();
            Ok(pools)
        })
    }

    fn chunk_details(&self, ids: &[i64]) -> Result<Vec<ChunkDetail>> {
        if let Some(content) = self.content_if_enabled() {
            return content.chunk_details(ids);
        }
        self.inner.chunk_details(ids)
    }

    fn chunk_owners(&self, ids: &[i64]) -> Result<std::collections::HashMap<i64, Vec<String>>> {
        if let Some(content) = self.content_if_enabled() {
            return content.chunk_owners(ids);
        }
        self.inner.chunk_owners(ids)
    }

    fn chunk_ids_by_hash(&self, canonical_hash: &str) -> Result<Vec<i64>> {
        if let Some(content) = self.content_if_enabled() {
            return content.chunk_ids_by_hash(canonical_hash);
        }
        self.inner.chunk_ids_by_hash(canonical_hash)
    }

    fn neighbors(&self, message_id: &str, chunk_idx: i64, n: i64) -> Result<Vec<NeighborRow>> {
        if let Some(content) = self.content_if_enabled() {
            return content.neighbors(message_id, chunk_idx, n);
        }
        self.inner.neighbors(message_id, chunk_idx, n)
    }

    fn message(&self, message_id: &str) -> Result<Option<MessageRow>> {
        if let Some(content) = self.content_if_enabled() {
            return content.message(message_id);
        }
        self.inner.message(message_id)
    }

    /// #3125 rule 3 read side: resolve a canonical content hash
    /// against every shard the caller's ceiling admits. Occurrence
    /// rows live in the scan shards themselves (written at
    /// promotion, aggregate.rs), so this is one indexed lookup per
    /// shard — no content-store or monolith involvement. The
    /// ceiling is the caller's, enforced inside
    /// [`lookup_by_hash`] exactly as the vector fan-out enforces
    /// it in [`ShardSet::select`].
    fn occurrences(
        &self,
        canonical_hash: &str,
        tier_ceiling: TierCeiling,
        caller_ceiling: crate::filters::Sensitivity,
    ) -> Result<Vec<crate::occurrences::ChunkOccurrence>> {
        let guard = self
            .source_registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        crate::occurrences::lookup_by_hash(
            &self.current_set(),
            tier_ceiling,
            caller_ceiling,
            canonical_hash,
            guard.as_ref(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shards::{ShardEndpoint, ShardLocation, ShardTransport};
    use crate::types::Row;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Counting(Arc<AtomicUsize>);
    impl crate::turso::PipelineTransport for Counting {
        fn pipeline(&self, _s: &[Stmt]) -> Result<Vec<Vec<Row>>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(vec![vec![]])
        }
    }

    #[test]
    fn scan_one_refuses_a_shard_above_the_ceiling_before_sending_anything() {
        let calls = Arc::new(AtomicUsize::new(0));
        let info = ShardInfo {
            name: "atlas-core-secret-main-01".into(),
            tier: Tier::Secret,
            topic: "main".into(),
            part: 1,
            expected_chunks: None,
            embedding_model: crate::shards::EMBEDDING_MODEL_ID.to_string(),
            source_unit: None,
            chunks: 0,
            session_metadata: false,
            endpoint: ShardEndpoint {
                name: "atlas-core-secret-main-01".into(),
                location: ShardLocation::File("/nonexistent".into()),
            },
        };
        let t: Arc<dyn ShardTransport> = Arc::new(Counting(calls.clone()));
        let set = ShardSet {
            shards: vec![info.clone()],
            transports: BTreeMap::from([(info.name.clone(), t)]),
            vec_table: "v".into(),
            discovery_ceiling: TierCeiling(Tier::Secret),
            rejections: vec![],
            catalog: None,
        };
        let stmt = Stmt::new("SELECT 1", vec![]);
        let err = scan_one(&set, &info, TierCeiling(Tier::Internal), &stmt).unwrap_err();
        assert!(err.to_string().contains("above ceiling"), "{err}");
        assert_eq!(calls.load(Ordering::SeqCst), 0, "nothing was sent");
        // The same shard under a secret ceiling is scanned.
        scan_one(&set, &info, TierCeiling(Tier::Secret), &stmt).unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    fn hit(id: i64, dist: f64, tier: Tier, shard: &str) -> ShardHit {
        ShardHit {
            chunk_id: id,
            dist,
            tier,
            shard: shard.to_string(),
            corpus: None,
        }
    }

    #[test]
    fn merge_orders_by_distance_then_internal_first() {
        let merged = merge_top_k(
            vec![
                hit(1, 0.30, Tier::Secret, "s"),
                hit(2, 0.10, Tier::Internal, "b"),
                hit(3, 0.10, Tier::Secret, "a"),
                hit(4, 0.10, Tier::Internal, "a"),
                hit(5, 0.05, Tier::Public, "p"),
            ],
            4,
        );
        let ids: Vec<i64> = merged.iter().map(|h| h.chunk_id).collect();
        // 0.05 first; the 0.10 tie: internal (a, b) before secret.
        assert_eq!(ids, [5, 4, 2, 3]);
    }

    #[test]
    fn merge_dedupes_ids_drops_nan_and_truncates() {
        let merged = merge_top_k(
            vec![
                hit(1, 0.2, Tier::Internal, "b"),
                hit(1, 0.1, Tier::Internal, "a"),
                hit(2, f64::NAN, Tier::Internal, "a"),
                hit(3, 0.3, Tier::Internal, "a"),
            ],
            2,
        );
        assert_eq!(
            merged
                .iter()
                .map(|h| (h.chunk_id, h.shard.as_str()))
                .collect::<Vec<_>>(),
            [(1, "a"), (3, "a")]
        );
        assert!(merge_top_k(vec![hit(1, 0.1, Tier::Internal, "a")], 0).is_empty());
    }
}
