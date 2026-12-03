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

#[derive(Debug, Clone)]
pub struct FanoutResult {
    pub hits: Vec<ShardHit>,
    /// Names of the shards that were scanned (selection order).
    pub scanned: Vec<String>,
    /// The per-model branches a mixed-embedder scan ran (#18634),
    /// in first-appearance (selection) order. Empty for the
    /// single-vector `fanout_scan` path.
    pub branches: Vec<ModelBranch>,
}

/// One vector branch of a mixed-embedder scan: the shards read in
/// one embedding model's space, scanned with that model's query
/// vector and fused with the other branches by rank (#9092 §6).
#[derive(Debug, Clone, PartialEq)]
pub struct ModelBranch {
    pub embedding_model: String,
    /// Names of the shards scanned in this branch (selection order).
    pub scanned: Vec<String>,
}

/// The mixed-embedder fan-out inputs (#18634): one query vector per
/// embedding model present in the scanned set. A model present in
/// the set but missing here is a fatal error, never a skipped
/// branch — a partial answer that silently omits a space is worse
/// than an error (the `fanout_scan` doctrine, per model).
pub struct MultiFanoutQuery<'a> {
    pub qvecs: &'a [(String, Vec<f32>)],
    pub shard_top_k: usize,
    pub global_top_k: usize,
    pub filters: &'a Filters,
    /// Manifest topics to scope to (`None` = every topic).
    pub topics: Option<&'a [String]>,
    pub ceiling: TierCeiling,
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

/// The shard selection shared by both fan-out paths: the
/// session-filter refusal and corpus scoping are path-independent.
fn select_for_fanout<'a>(
    set: &'a ShardSet,
    filters: &Filters,
    ceiling: TierCeiling,
    topics: Option<&[String]>,
) -> Result<Vec<&'a ShardInfo>> {
    let (session_clauses, _) = filters.session_clauses("s2", "l2");
    if !session_clauses.is_empty() {
        return Err(Error::fatal(
            "shard fan-out does not support classification/date filters \
             (--kind/--topic/--project/--client/--since/--until): scan shards carry no \
             sessions or labels; those queries stay on the monolith",
        ));
    }
    // Corpus scope (#16880) rides `filters`, like the ceiling:
    // enforced at shard selection, before any branch query runs.
    let corpora = (!filters.corpora.is_empty()).then_some(filters.corpora.as_slice());
    set.select_scoped(ceiling, topics, corpora)
}

/// Scan `shards` in parallel with one statement built from `qvec`.
/// A failing shard fails the query: a partial answer that silently
/// omits a shard is worse than an error.
fn scan_shards(
    set: &ShardSet,
    shards: &[&ShardInfo],
    ceiling: TierCeiling,
    filters: &Filters,
    qvec: &[f32],
    shard_top_k: usize,
) -> Result<Vec<ShardHit>> {
    let stmt = turso_vector_scan_stmt(set.vec_table(), filters, &qvec_json(qvec), shard_top_k);
    let per_shard: Vec<Result<Vec<ShardHit>>> = std::thread::scope(|scope| {
        let handles: Vec<_> = shards
            .iter()
            .map(|s| scope.spawn(|| scan_one(set, s, ceiling, &stmt)))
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
    Ok(all)
}

/// Fan the exact scan out to the caller's shards in parallel and
/// merge. A failing shard fails the query: a partial answer that
/// silently omits a shard is worse than an error.
pub fn fanout_scan(set: &ShardSet, q: &FanoutQuery<'_>) -> Result<FanoutResult> {
    if q.qvec.is_empty() {
        return Err(Error::fatal("shard fan-out: empty query vector"));
    }
    let shards = select_for_fanout(set, q.filters, q.ceiling, q.topics)?;
    // M1 (#7646): never merge across embedding models. Discovery
    // already refused shards that disagree with the consumer, but
    // the scanned set itself is checked here so a set assembled
    // from more than one discovery still cannot mix identities.
    // The mixed-embedder path is `fanout_scan_multi` (#18634): it
    // keeps the spaces separate and fuses by rank instead.
    if let Some(first) = shards.first() {
        for s in &shards[1..] {
            if s.embedding_model != first.embedding_model {
                return Err(Error::fatal(format!(
                    "shard fan-out: scanned set mixes embedding models — shard {} records `{}` but shard {} records `{}`; vectors from different embedding models are not comparable, refusing to merge (use the mixed-embedder path, fanout_scan_multi)",
                    first.name, first.embedding_model, s.name, s.embedding_model
                )));
            }
        }
    }
    let all = scan_shards(set, &shards, q.ceiling, q.filters, q.qvec, q.shard_top_k)?;
    Ok(FanoutResult {
        hits: merge_top_k(all, q.global_top_k),
        scanned: shards.iter().map(|s| s.name.clone()).collect(),
        branches: Vec::new(),
    })
}

/// Fuse per-model branch rankings into one hit list by reciprocal
/// rank fusion (#9092 §6.1: fuse by rank, never by raw score —
/// scores from different embedding spaces are not comparable).
/// Each branch contributes `1 / (rrf_k + rank)` per chunk, with
/// `rrf_k` the query-parameter contract's default (the same k the
/// FTS/vector fusion uses); a chunk ranked by several branches
/// sums its contributions. Ordering is by fused score descending,
/// then best (lowest) branch rank, then the `merge_top_k`
/// tie-breaks (tier merge rank, shard name, chunk id) so the fused
/// order is fully deterministic. The surviving `ShardHit` for a
/// chunk is its best-ranked branch occurrence, whose `dist` is that
/// branch's own distance — meaningful within its space, and the
/// only distance the hit can honestly carry.
pub fn fuse_model_branches(
    branches: Vec<(String, Vec<ShardHit>)>,
    k: usize,
) -> Vec<ShardHit> {
    let rrf_k = atlas_proto::SearchParametersV1::default().rrf_k as f64;
    struct Acc {
        score: f64,
        best_rank: usize,
        hit: ShardHit,
    }
    let mut by_id: std::collections::HashMap<i64, Acc> = std::collections::HashMap::new();
    let mut order: Vec<i64> = Vec::new();
    for (_model, hits) in branches {
        for (rank, hit) in hits.into_iter().enumerate() {
            let rank1 = rank + 1;
            match by_id.get_mut(&hit.chunk_id) {
                Some(acc) => {
                    acc.score += 1.0 / (rrf_k + rank1 as f64);
                    if rank1 < acc.best_rank {
                        acc.best_rank = rank1;
                        acc.hit = hit;
                    }
                }
                None => {
                    order.push(hit.chunk_id);
                    by_id.insert(
                        hit.chunk_id,
                        Acc {
                            score: 1.0 / (rrf_k + rank1 as f64),
                            best_rank: rank1,
                            hit,
                        },
                    );
                }
            }
        }
    }
    let mut accs: Vec<Acc> = order.into_iter().map(|id| by_id.remove(&id).unwrap()).collect();
    accs.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.best_rank.cmp(&b.best_rank))
            .then(a.hit.tier.merge_rank().cmp(&b.hit.tier.merge_rank()))
            .then_with(|| a.hit.shard.cmp(&b.hit.shard))
            .then(a.hit.chunk_id.cmp(&b.hit.chunk_id))
    });
    accs.truncate(k);
    accs.into_iter().map(|a| a.hit).collect()
}

/// The mixed-embedder fan-out (design #9092 §6, slice A8 / #18634):
/// group the selected shards by their recorded `embedding_model`,
/// scan each group with that model's own query vector (its exact
/// top-k by distance, within its space only), and fuse the branch
/// rankings by rank. A set spanning a single model takes exactly
/// the `fanout_scan` path — same merge, same order, byte-identical
/// output — so adopting a second embedder changes nothing for
/// today's corpora.
pub fn fanout_scan_multi(set: &ShardSet, q: &MultiFanoutQuery<'_>) -> Result<FanoutResult> {
    let shards = select_for_fanout(set, q.filters, q.ceiling, q.topics)?;
    // Group by embedding model, preserving selection order both for
    // the groups and within each group.
    let mut groups: Vec<(String, Vec<&ShardInfo>)> = Vec::new();
    for s in shards {
        match groups.iter_mut().find(|(m, _)| *m == s.embedding_model) {
            Some((_, g)) => g.push(s),
            None => groups.push((s.embedding_model.clone(), vec![s])),
        }
    }
    if groups.len() <= 1 {
        let qvec: &[f32] = match groups.first() {
            Some((model, _)) => q
                .qvecs
                .iter()
                .find(|(m, _)| m == model)
                .map(|(_, v)| v.as_slice())
                .ok_or_else(|| {
                    Error::fatal(format!(
                        "shard fan-out: no query vector supplied for embedding model `{model}`"
                    ))
                })?,
            None => &[],
        };
        if groups.is_empty() {
            return Ok(FanoutResult {
                hits: Vec::new(),
                scanned: Vec::new(),
                branches: Vec::new(),
            });
        }
        let model = groups[0].0.clone();
        let scanned: Vec<String> = groups[0].1.iter().map(|s| s.name.clone()).collect();
        let mut res = fanout_scan(
            set,
            &FanoutQuery {
                qvec,
                shard_top_k: q.shard_top_k,
                global_top_k: q.global_top_k,
                filters: q.filters,
                topics: q.topics,
                ceiling: q.ceiling,
            },
        )?;
        res.branches = vec![ModelBranch {
            embedding_model: model,
            scanned,
        }];
        return Ok(res);
    }
    let mut branches: Vec<ModelBranch> = Vec::new();
    let mut ranked: Vec<(String, Vec<ShardHit>)> = Vec::new();
    let mut scanned_all: Vec<String> = Vec::new();
    for (model, group) in &groups {
        let qvec = q
            .qvecs
            .iter()
            .find(|(m, _)| m == model)
            .map(|(_, v)| v.as_slice())
            .ok_or_else(|| {
                Error::fatal(format!(
                    "shard fan-out: no query vector supplied for embedding model `{model}`; \
                     a mixed-model set needs the query embedded once per model present"
                ))
            })?;
        if qvec.is_empty() {
            return Err(Error::fatal("shard fan-out: empty query vector"));
        }
        let all = scan_shards(set, group, q.ceiling, q.filters, qvec, q.shard_top_k)?;
        let branch_hits = merge_top_k(all, q.global_top_k);
        branches.push(ModelBranch {
            embedding_model: model.clone(),
            scanned: group.iter().map(|s| s.name.clone()).collect(),
        });
        scanned_all.extend(group.iter().map(|s| s.name.clone()));
        ranked.push((model.clone(), branch_hits));
    }
    Ok(FanoutResult {
        hits: fuse_model_branches(ranked, q.global_top_k),
        scanned: scanned_all,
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
    last_check: Mutex<Instant>,
}

/// A [`SearchBackend`] that serves the **vector** branch from the
/// shard core and delegates everything else (FTS, details,
/// neighbors, messages, notes) to the wrapped backend — the libSQL
/// monolith until cutover. Chunk ids are the monolith's (the shards
/// were restored from it with ids preserved), so the monolith
/// hydrates what the shards ranked.
///
/// Keyword search deliberately stays on the monolith: TursoDB MVCC
/// shards have no `chunks_fts` (#5669 deviation, #5755 FTS gap).
/// Queries carrying session-level filters
/// (--kind/--topic/--project/--client/--since/--until) likewise stay
/// on the monolith — both branches, with a diagnostic note — since
/// scan shards carry no sessions or labels (#6665); `fanout_scan`
/// itself still refuses such filters loudly for direct callers.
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
    /// Source registry for occurrence attribution (#3125 slice 6),
    /// when attached: `lookup_by_hash` resolves each occurrence's
    /// source locator to its registered root. Absent, occurrence
    /// rows are unattributed exactly as before.
    source_registry: Mutex<Option<Connection>>,
    /// The successor switch (#6664): serve hydration from
    /// `content` instead of the wrapped monolith. The service's
    /// successor protocol field (coordination issue #5668) maps
    /// onto this flag; shipped `--expand` semantics are unchanged.
    hydrate_from_content: bool,
    /// Per-model query embedders for the mixed-embedder path
    /// (#18634), registered by embedding-model identity. A shard
    /// set spanning more than one model is served one branch per
    /// model through these; a model with no registered embedder
    /// fails the query loudly. Empty (the default) = single-model
    /// sets only, exactly as before.
    model_embedders: Vec<(String, Arc<dyn ModelQueryEmbedder>)>,
}

impl<B: SearchBackend> ShardedBackend<B> {
    pub fn new(inner: B, set: Arc<ShardSet>) -> ShardedBackend<B> {
        ShardedBackend {
            inner,
            set: RwLock::new(set),
            refresh: None,
            topics: None,
            fallback_notes: Mutex::new(Vec::new()),
            content: None,
            source_registry: Mutex::new(None),
            hydrate_from_content: false,
            model_embedders: Vec::new(),
        }
    }

    /// Register a per-model query embedder for the mixed-embedder
    /// path (#18634), keyed by the `embedding_model` identity the
    /// shard manifests record. Registering one embedder per model
    /// present in the set is what adopting a second embedder by
    /// addition (#9092 §6.3) consists of on the serving side.
    pub fn with_model_embedder(
        mut self,
        model: impl Into<String>,
        embedder: Arc<dyn ModelQueryEmbedder>,
    ) -> ShardedBackend<B> {
        self.model_embedders.push((model.into(), embedder));
        self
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

    /// Scope vector scans to these manifest topics.
    pub fn with_topics(mut self, topics: Vec<String>) -> ShardedBackend<B> {
        self.topics = Some(topics);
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
        mut self,
        spec: String,
        ceiling: TierCeiling,
        interval: Duration,
    ) -> ShardedBackend<B> {
        self.refresh = Some(ShardRefresh {
            spec,
            ceiling,
            interval,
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
        // A set that already spans models (#18634) must re-discover
        // mixed, or the refresh would refuse the very shards it is
        // serving; a single-model set keeps strict discovery.
        let current = self.shard_set();
        let mixed = current
            .shards()
            .first()
            .is_some_and(|f| current.shards().iter().any(|s| s.embedding_model != f.embedding_model));
        let open = if mixed {
            super::open_from_spec_mixed
        } else {
            super::open_from_spec
        };
        let new = match open(
            &refresh.spec,
            refresh.ceiling,
            self.set
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .vec_table(),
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

/// Whether the filters carry any session-level classification or
/// date clause — the clauses scan shards cannot evaluate, because
/// shards hold no sessions or labels (the `fanout_scan` refusal).
/// The sensitivity ceiling is NOT a session clause: it is enforced
/// on the shards themselves via the tier ceiling.
fn has_session_filters(filters: &Filters) -> bool {
    !filters.session_clauses("s2", "l2").0.is_empty()
}

fn vector_pool(
    set: &ShardSet,
    topics: Option<&[String]>,
    q: &BranchQuery,
    filters: &Filters,
    model_embedders: &[(String, Arc<dyn ModelQueryEmbedder>)],
) -> Result<(
    Vec<BranchHit>,
    std::collections::HashMap<i64, String>,
    std::collections::HashMap<i64, String>,
    Vec<String>,
)> {
    let Some(qvec) = q.query_vector.as_deref() else {
        return Ok((
            Vec::new(),
            std::collections::HashMap::new(),
            std::collections::HashMap::new(),
            Vec::new(),
        ));
    };
    if q.vector_backend != VectorBackend::Scan {
        return Err(Error::fatal(
            "--vector-backend index modes are not available on the shard fan-out \
             (exact-cosine scan only)",
        ));
    }
    let ceiling = TierCeiling::from_sensitivity(filters.max_sensitivity);
    // The models present in the selected set, in selection order.
    // One model (or none) is the shipped path; more than one is the
    // mixed-embedder path (#18634).
    let selected = select_for_fanout(set, filters, ceiling, topics)?;
    let mut models: Vec<String> = Vec::new();
    for s in &selected {
        if !models.contains(&s.embedding_model) {
            models.push(s.embedding_model.clone());
        }
    }
    let res = if models.len() <= 1 {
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
        )?
    } else {
        // Embed the query once per model present (#9092 §6.1). The
        // caller's own vector is the primary space's embedding —
        // today's primary space is the mandated model, the only one
        // a single-vector caller can have embedded with — and every
        // other model goes through its registered embedder.
        let mut qvecs: Vec<(String, Vec<f32>)> = vec![(
            super::EMBEDDING_MODEL_ID.to_string(),
            qvec.to_vec(),
        )];
        for model in &models {
            if model == super::EMBEDDING_MODEL_ID {
                continue;
            }
            let Some((_, embedder)) = model_embedders.iter().find(|(m, _)| m == model) else {
                return Err(Error::fatal(format!(
                    "shard fan-out: the scanned set spans embedding model `{model}` but no \
                     query embedder is registered for it; register one per model present \
                     (ShardedBackend::with_model_embedder) or keep the corpus single-model"
                )));
            };
            let Some(text) = q.query_text.as_deref() else {
                return Err(Error::fatal(
                    "shard fan-out: a mixed-model set needs the query text to embed \
                     once per model present, and this call supplied none",
                ));
            };
            let v = embedder.embed_query_for_model(model, text, q.trunc)?;
            qvecs.push((model.clone(), v));
        }
        fanout_scan_multi(
            set,
            &MultiFanoutQuery {
                qvecs: &qvecs,
                shard_top_k: q.shard_top_k,
                global_top_k: q.global_top_k,
                filters,
                topics,
                ceiling,
            },
        )?
    };
    let branch_models: Vec<String> = res
        .branches
        .iter()
        .map(|b| b.embedding_model.clone())
        .collect();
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
    Ok((hits, candidate_models, candidate_corpora, branch_models))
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
        // the vector fan-out. Every other route this backend can
        // take — the monolith fallback for session-filtered
        // queries, and the FTS branch, which the monolith serves —
        // cannot scope by corpus, so a scoped query that would take
        // one fails closed here rather than serving unscoped hits.
        if !filters.corpora.is_empty() {
            if has_session_filters(filters) {
                return Err(Error::fatal(
                    "corpus scoping is unavailable with session-level filters: those \
                     queries are served by the wrapped monolith, which carries no \
                     per-corpus branch filter (#16880)",
                ));
            }
            if q.match_expr.is_some() {
                return Err(Error::fatal(
                    "corpus scoping is unavailable for the FTS branch: keyword search \
                     is served by the wrapped monolith, which carries no per-corpus \
                     branch filter (#16880)",
                ));
            }
        }
        // Session-level filters (#6665): scan shards carry no
        // sessions or labels, so a filtered query routed to the
        // fan-out can only fail. Route BOTH branches to the wrapped
        // monolith instead — it evaluates the filters and the
        // sensitivity ceiling in its own branch construction — and
        // record the diagnostic the envelope surfaces. Unfiltered
        // vector queries keep the shard fan-out below; FTS already
        // stays on the monolith (shards have no chunks_fts).
        if q.query_vector.is_some() && has_session_filters(filters) {
            let pools = self.inner.branch_pools(q, filters)?;
            if let Ok(mut fallback) = self.fallback_notes.lock() {
                let note = format!(
                    "session-level filters present ({}): vector and FTS branches \
                     served by the wrapped monolith; shard fan-out skipped — \
                     scan shards carry no sessions or labels (#6665)",
                    filters.describe()
                );
                if !fallback.contains(&note) {
                    fallback.push(note);
                }
            }
            return Ok(pools);
        }
        // FTS (if asked) on the wrapped backend, vector on the
        // shards, concurrently; fusion happens upstream over both.
        let fts_query = BranchQuery {
            match_expr: q.match_expr.clone(),
            query_vector: None,
            query_text: None,
            trunc: q.trunc,
            pool: q.pool,
            shard_top_k: q.shard_top_k,
            global_top_k: q.global_top_k,
            vector_backend: q.vector_backend,
        };
        let set = self.current_set();
        let (set, topics) = (&*set, self.topics.as_deref());
        // Bind the embedder registry to a local so the scoped
        // closure captures the slice, not `&self` (which would
        // require `B: Sync` of every wrapped backend).
        let model_embedders: &[(String, Arc<dyn ModelQueryEmbedder>)] = &self.model_embedders;
        std::thread::scope(|scope| {
            let vec_handle = q
                .query_vector
                .is_some()
                .then(|| scope.spawn(|| vector_pool(set, topics, q, filters, model_embedders)));
            let mut pools = BranchPools::default();
            if q.match_expr.is_some() {
                pools.fts = self.inner.branch_pools(&fts_query, filters)?.fts;
            }
            if let Some(h) = vec_handle {
                let (hits, models, corpora, branch_models) = h
                    .join()
                    .map_err(|_| Error::backend("shard vector branch panicked"))??;
                pools.vector = hits;
                pools.candidate_models = models;
                pools.candidate_corpora = corpora;
                pools.vector_branch_models = branch_models;
            }
            Ok(pools)
        })
    }

    fn chunk_details(&self, ids: &[i64]) -> Result<Vec<ChunkDetail>> {
        if let Some(content) = self.content_if_enabled() {
            return content.chunk_details(ids);
        }
        self.inner.chunk_details(ids)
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
