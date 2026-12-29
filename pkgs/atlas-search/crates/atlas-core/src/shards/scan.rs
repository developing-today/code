//! The fan-out query path: exact cosine scan on every selected
//! shard in parallel, merged by distance.
//!
//! Exactness (#34352): the merge is not entrusted to a fixed
//! per-shard depth. Shards are pulled in rounds — the first at the
//! caller's `shard_top_k`, unsettled shards doubling — until every
//! shard is *settled*: exhausted, or its deepest pulled distance
//! strictly greater than the merged ranking's Nth distance (the
//! cutoff). Only then is the merged top-N returned, with a
//! [`MergeProof`] recording the cutoff and the per-shard evidence.
//! Every unpulled candidate sits at or beyond its shard's deepest
//! pulled distance, hence strictly beyond the cutoff, while N
//! pulled hits sit at or inside it — so no unpulled candidate can
//! enter the top-N under the merge order, whatever depth the
//! caller asked for. Distance ties at the cutoff keep a shard
//! unsettled (the tie-break could still displace a member), so
//! ties are resolved by pulling, never by assumption. Tests
//! re-prove the equality offline against a single-store oracle
//! (the monolith stand-in), including with a first pull far too
//! shallow for the requested N.
//!
//! Index modes (#32979, merged with #34352): when the caller
//! requests an index backend, the fan-out keeps the fixed-depth
//! pull it has always made in that mode — shards whose discovery
//! verified a DiskANN index are served through it (approximate
//! candidates, exact re-rank), every other shard scans exactly at
//! `shard_top_k`. Index candidate generation is approximate, so
//! the threshold proof does not apply there; the [`MergeProof`]
//! attached for an index-mode pull records the single round with
//! each shard settled only where the evidence proves it
//! (exhaustion, or the cutoff rule on an exactly scanned shard).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use rusqlite::Connection;

use super::content::ContentStores;
use super::{ShardInfo, ShardSet, Tier, TierCeiling};
use crate::backend::SearchBackend;
use crate::embed::ModelQueryEmbedder;
use crate::error::{Error, Result};
use crate::filters::{
    Filters, shard_survivor_dist_stmt, turso_vector_scan_stmt, vector_top_k_stmt,
};
use crate::turso::{index_depths, qvec_json};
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
    /// Merge-correctness proofs (#34352), one per model branch:
    /// the evidence that the returned top-N is the exact top-N of
    /// the scanned shards, not an artifact of the pull depth.
    pub proofs: Vec<MergeProof>,
}

/// Per-shard evidence in a [`MergeProof`] (#34352).
#[derive(Debug, Clone, PartialEq)]
pub struct ShardProof {
    pub shard: String,
    /// Hits pulled from this shard across all rounds.
    pub pulled: usize,
    /// Distance of the deepest hit pulled from this shard (the
    /// last of its ascending ranking); `None` when the shard
    /// returned nothing.
    pub deepest_dist: Option<f64>,
    /// The shard returned fewer hits than requested: it holds no
    /// more candidates for this query at any depth.
    pub exhausted: bool,
    /// No unpulled candidate from this shard can enter the merged
    /// top-N: the shard is exhausted, or its deepest pulled
    /// distance is strictly greater than the cutoff.
    pub settled: bool,
}

/// The merge-correctness record of one model branch's fan-out
/// (#34352). The merged top-N is provably final when every shard
/// in `shards` is settled: each unpulled candidate's distance is
/// at least its shard's `deepest_dist`, which is either
/// nonexistent (exhausted) or strictly greater than
/// `cutoff_dist`, and at least `global_top_k` pulled hits have
/// distance at most `cutoff_dist` — so an unpulled candidate
/// sorts strictly after the Nth merged hit on the primary key
/// and can never displace it. When the branch holds fewer than
/// `global_top_k` hits in total, `cutoff_dist` is `None` and
/// completeness is shown by every shard being exhausted.
#[derive(Debug, Clone, PartialEq)]
pub struct MergeProof {
    /// The embedding model of the branch this proof covers.
    pub model: String,
    /// The requested merged depth (N).
    pub global_top_k: usize,
    /// Distance of the Nth hit of the merged branch ranking.
    pub cutoff_dist: Option<f64>,
    /// Pull rounds the fan-out needed before every shard settled.
    pub rounds: usize,
    pub shards: Vec<ShardProof>,
}

/// One shard's pulled prefix, reported as it lands during a
/// streaming fan-out (#34352). A later page for the same shard
/// replaces the earlier one: `hits` is always the shard's full
/// pulled prefix after `round`, in ascending distance order.
#[derive(Debug, Clone)]
pub struct ShardPage {
    pub shard: String,
    pub tier: Tier,
    pub round: usize,
    pub hits: Vec<ShardHit>,
    /// Distance of the deepest hit in `hits`.
    pub deepest_dist: Option<f64>,
    /// The shard holds no more candidates for this query.
    pub exhausted: bool,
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
    let t = set.transport(&shard.name).ok_or_else(|| {
        Error::backend(format!(
            "shard fan-out: {} has no open transport",
            shard.name
        ))
    })?;
    scan_via(t.as_ref(), shard, ceiling, stmt)
}

/// [`scan_one`] over an already-resolved transport: the threshold
/// loop hands each worker thread its own transport handle so a
/// cancelled round never has to join a worker still blocked in a
/// statement.
fn scan_via(
    t: &dyn super::ShardTransport,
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

/// Serve one shard through its verified DiskANN index (#32979):
/// `vector_top_k` candidates at escalating depths (the monolith
/// branch's schedule), exact-re-ranked under the shard's
/// sensitivity filter, until the shard's pool fills or the depths
/// run out. Only called for shards discovery verified an index on;
/// the caller falls back to [`scan_one`] everywhere else. The
/// fan-out's cancel flag is checked between depth escalations
/// (#34352): a set flag stops the pull before its next statement.
#[allow(clippy::too_many_arguments)]
fn index_one(
    set: &ShardSet,
    shard: &ShardInfo,
    ceiling: TierCeiling,
    q: &FanoutQuery<'_>,
    backend: VectorBackend,
    cancel: Option<&std::sync::atomic::AtomicBool>,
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
    let qvec = qvec_json(q.qvec);
    let mut hits: Vec<ShardHit> = Vec::new();
    for depth in index_depths(q.shard_top_k, backend) {
        if cancelled(cancel) {
            return Err(Error::backend(FANOUT_CANCELLED));
        }
        let rows = t
            .pipeline(&[vector_top_k_stmt(set.vec_table(), &qvec, depth)])
            .map_err(|e| Error::backend(format!("shard {}: {e}", shard.name)))?
            .into_iter()
            .next()
            .unwrap_or_default();
        let ids: Vec<i64> = rows.iter().filter_map(|r| r.get_i64("id")).collect();
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let stmt = shard_survivor_dist_stmt(set.vec_table(), q.filters, &qvec, &ids, q.shard_top_k);
        let rows = t
            .pipeline(&[stmt])
            .map_err(|e| Error::backend(format!("shard {}: {e}", shard.name)))?
            .into_iter()
            .next()
            .unwrap_or_default();
        hits = rows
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
            .collect();
        if hits.len() >= q.shard_top_k {
            break;
        }
    }
    Ok(hits)
}

/// The error a cancelled fan-out returns (#34352): the streaming
/// serve path treats it as a clean stop, never a failure.
pub const FANOUT_CANCELLED: &str = "shard fan-out cancelled by caller";

fn cancelled(cancel: Option<&std::sync::atomic::AtomicBool>) -> bool {
    cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::SeqCst))
}

/// One shard's pull state inside the threshold loop.
struct PullState {
    /// The shard's pulled prefix (ascending distance) — the full
    /// answer of the deepest pull so far, not an accumulation:
    /// every pull restates the prefix at its new depth.
    hits: Vec<ShardHit>,
    /// The depth the next pull asks for.
    depth: usize,
    /// A pull returned fewer hits than asked for.
    exhausted: bool,
}

impl PullState {
    fn deepest(&self) -> Option<f64> {
        self.hits.last().map(|h| h.dist)
    }

    /// Settled = no unpulled candidate from this shard can enter
    /// the merged top-N (see [`MergeProof`]). A distance EQUAL to
    /// the cutoff does not settle: the merge tie-break could still
    /// seat the unpulled candidate, so the shard is pulled deeper.
    fn settled(&self, cutoff: Option<f64>) -> bool {
        if self.exhausted {
            return true;
        }
        match (self.deepest(), cutoff) {
            (Some(d), Some(c)) => d > c,
            _ => false,
        }
    }
}

/// The threshold-terminated pull loop (#34352) over one model
/// branch's shards. Round 1 pulls each shard at `initial_depth`;
/// each later round re-pulls only the unsettled shards at double
/// depth (capped just past the shard's recorded chunk count,
/// where a short return is certain). Workers run on detached
/// threads reporting over a channel the coordinator polls, so a
/// set cancel flag stops the fan-out between rounds and mid-round
/// without joining a worker still blocked in a statement; the
/// abandoned worker's late result is discarded with the channel.
/// A failing shard fails the query, as before: a partial answer
/// that silently omits a shard is worse than an error.
#[allow(clippy::too_many_arguments)]
fn scan_group_threshold(
    set: &ShardSet,
    shards: &[&ShardInfo],
    ceiling: TierCeiling,
    qvec: &[f32],
    filters: &Filters,
    initial_depth: usize,
    global_top_k: usize,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_page: Option<&mut (dyn FnMut(ShardPage) + '_)>,
) -> Result<(Vec<ShardHit>, MergeProof)> {
    let model = shards
        .first()
        .map(|s| s.embedding_model.clone())
        .unwrap_or_default();
    let mut states: Vec<PullState> = shards
        .iter()
        .map(|_| PullState {
            hits: Vec::new(),
            depth: initial_depth.max(1),
            exhausted: false,
        })
        .collect();
    let mut rounds = 0usize;
    let mut cutoff: Option<f64> = None;
    if global_top_k > 0 && !shards.is_empty() {
        loop {
            let targets: Vec<usize> = (0..shards.len())
                .filter(|&i| !states[i].settled(cutoff))
                .collect();
            if targets.is_empty() {
                break;
            }
            if cancelled(cancel) {
                return Err(Error::backend(FANOUT_CANCELLED));
            }
            rounds += 1;
            let (tx, rx) = std::sync::mpsc::channel::<(usize, Result<Vec<ShardHit>>)>();
            let mut sent = 0usize;
            for &i in &targets {
                let Some(t) = set.transport(&shards[i].name).cloned() else {
                    return Err(Error::backend(format!(
                        "shard fan-out: {} has no open transport",
                        shards[i].name
                    )));
                };
                let stmt = turso_vector_scan_stmt(
                    set.vec_table(),
                    filters,
                    &qvec_json(qvec),
                    states[i].depth,
                );
                let shard = shards[i].clone();
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let r = scan_via(t.as_ref(), &shard, ceiling, &stmt);
                    let _ = tx.send((i, r));
                });
                sent += 1;
            }
            drop(tx);
            let mut first_err: Option<Error> = None;
            let mut received = 0usize;
            while received < sent {
                match rx.recv_timeout(Duration::from_millis(25)) {
                    Ok((i, Ok(hits))) => {
                        received += 1;
                        let st = &mut states[i];
                        st.exhausted = hits.len() < st.depth;
                        st.hits = hits;
                        if let Some(sink) = on_page.as_deref_mut() {
                            sink(ShardPage {
                                shard: shards[i].name.clone(),
                                tier: shards[i].tier,
                                round: rounds,
                                hits: st.hits.clone(),
                                deepest_dist: st.deepest(),
                                exhausted: st.exhausted,
                            });
                        }
                    }
                    Ok((_, Err(e))) => {
                        received += 1;
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if cancelled(cancel) {
                            return Err(Error::backend(FANOUT_CANCELLED));
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            if let Some(e) = first_err {
                return Err(e);
            }
            if received < sent {
                return Err(Error::backend("shard scan worker panicked"));
            }
            let merged = merge_top_k(
                states.iter().flat_map(|s| s.hits.iter().cloned()).collect(),
                global_top_k,
            );
            cutoff = (merged.len() == global_top_k)
                .then(|| merged.last().map(|h| h.dist))
                .flatten();
            // Unsettled shards pull deeper next round; settled
            // shards are never re-pulled (settling is monotone:
            // the cutoff only ever tightens). The cap makes the
            // next return necessarily short, so the loop always
            // terminates.
            for &i in &targets {
                let st = &mut states[i];
                if !st.settled(cutoff) {
                    let cap = if shards[i].chunks > 0 {
                        (shards[i].chunks as usize).saturating_add(1)
                    } else {
                        usize::MAX
                    };
                    st.depth = st.depth.saturating_mul(2).min(cap).max(st.depth + 1);
                }
            }
        }
    }
    let merged = merge_top_k(
        states.iter().flat_map(|s| s.hits.iter().cloned()).collect(),
        global_top_k,
    );
    let proof = MergeProof {
        model,
        global_top_k,
        cutoff_dist: cutoff,
        rounds,
        shards: states
            .iter()
            .zip(shards.iter())
            .map(|(st, s)| ShardProof {
                shard: s.name.clone(),
                pulled: st.hits.len(),
                deepest_dist: st.deepest(),
                exhausted: st.exhausted,
                settled: st.settled(cutoff),
            })
            .collect(),
    };
    debug_assert!(proof.shards.iter().all(|s| s.settled));
    Ok((merged, proof))
}

/// One fixed-depth pull over one model branch's shards under a
/// requested index backend (#32979): each shard is pulled once at
/// `shard_top_k` — through its verified index where discovery
/// found one ([`index_one`]), by exact scan everywhere else
/// ([`scan_one`]). This is the pull the fan-out has always made
/// in index modes; it stays fixed-depth because index candidate
/// generation is approximate, so the threshold proof of
/// [`scan_group_threshold`] does not apply. The returned
/// [`MergeProof`] records the single round honestly: a shard is
/// settled only on exhaustion, or — for an exactly scanned shard —
/// where the cutoff rule proves no unpulled candidate can enter
/// the top-N; an index-served shard is settled only on
/// exhaustion, since its deepest pulled distance bounds nothing.
/// A failing shard fails the query, as in the scan path.
#[allow(clippy::too_many_arguments)]
fn scan_group_fixed(
    set: &ShardSet,
    shards: &[&ShardInfo],
    ceiling: TierCeiling,
    q: &FanoutQuery<'_>,
    backend: VectorBackend,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_page: Option<&mut (dyn FnMut(ShardPage) + '_)>,
) -> Result<(Vec<ShardHit>, MergeProof)> {
    let model = shards
        .first()
        .map(|s| s.embedding_model.clone())
        .unwrap_or_default();
    if cancelled(cancel) {
        return Err(Error::backend(FANOUT_CANCELLED));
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
            .map(|s| {
                scope.spawn(|| {
                    if backend != VectorBackend::Scan && s.vec_index {
                        index_one(set, s, ceiling, q, backend, cancel)
                    } else {
                        scan_one(set, s, ceiling, &stmt)
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err(Error::backend("shard scan worker panicked")))
            })
            .collect()
    });
    let mut states: Vec<PullState> = Vec::with_capacity(shards.len());
    for (s, r) in shards.iter().zip(per_shard) {
        let hits = r?;
        let st = PullState {
            exhausted: hits.len() < q.shard_top_k,
            hits,
            depth: q.shard_top_k,
        };
        if let Some(sink) = on_page.as_deref_mut() {
            sink(ShardPage {
                shard: s.name.clone(),
                tier: s.tier,
                round: 1,
                hits: st.hits.clone(),
                deepest_dist: st.deepest(),
                exhausted: st.exhausted,
            });
        }
        states.push(st);
    }
    if cancelled(cancel) {
        return Err(Error::backend(FANOUT_CANCELLED));
    }
    let merged = merge_top_k(
        states.iter().flat_map(|s| s.hits.iter().cloned()).collect(),
        q.global_top_k,
    );
    let cutoff = (merged.len() == q.global_top_k)
        .then(|| merged.last().map(|h| h.dist))
        .flatten();
    let proof = MergeProof {
        model,
        global_top_k: q.global_top_k,
        cutoff_dist: cutoff,
        rounds: 1,
        shards: states
            .iter()
            .zip(shards.iter())
            .map(|(st, s)| ShardProof {
                shard: s.name.clone(),
                pulled: st.hits.len(),
                deepest_dist: st.deepest(),
                exhausted: st.exhausted,
                settled: if backend != VectorBackend::Scan && s.vec_index {
                    // An index pull's deepest distance bounds no
                    // unpulled candidate; only exhaustion settles.
                    st.exhausted
                } else {
                    st.settled(cutoff)
                },
            })
            .collect(),
    };
    Ok((merged, proof))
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

/// Fan the exact scan out to the caller's shards and merge, with
/// threshold termination (#34352): the returned top-N is provably
/// the exact top-N of the scanned shards at any requested depth.
pub fn fanout_scan(set: &ShardSet, q: &FanoutQuery<'_>) -> Result<FanoutResult> {
    fanout_scan_inner(set, q, VectorBackend::Scan, None, None)
}

/// [`fanout_scan`] under a requested vector strategy (#32979): in
/// an index mode, shards whose discovery verified an index are
/// served through it and every other shard scans exactly, so the
/// merged result is the scan result whenever no shard in the set
/// carries a verified index.
pub fn fanout_scan_mode(
    set: &ShardSet,
    q: &FanoutQuery<'_>,
    backend: VectorBackend,
) -> Result<FanoutResult> {
    fanout_scan_inner(set, q, backend, None, None)
}

/// [`fanout_scan`] with streaming pages and cooperative
/// cancellation (#34352): `on_page` receives each shard's pulled
/// prefix as it lands; setting `cancel` stops the fan-out before
/// the next round and mid-round, returning [`FANOUT_CANCELLED`].
pub fn fanout_scan_streaming(
    set: &ShardSet,
    q: &FanoutQuery<'_>,
    cancel: &std::sync::atomic::AtomicBool,
    on_page: &mut dyn FnMut(ShardPage),
) -> Result<FanoutResult> {
    fanout_scan_inner(set, q, VectorBackend::Scan, Some(cancel), Some(on_page))
}

#[allow(clippy::too_many_arguments)]
fn fanout_scan_inner(
    set: &ShardSet,
    q: &FanoutQuery<'_>,
    backend: VectorBackend,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    on_page: Option<&mut (dyn FnMut(ShardPage) + '_)>,
) -> Result<FanoutResult> {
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
    let shard_refs: Vec<&ShardInfo> = shards.to_vec();
    let (hits, proof) = if backend == VectorBackend::Scan {
        scan_group_threshold(
            set,
            &shard_refs,
            q.ceiling,
            q.qvec,
            q.filters,
            q.shard_top_k,
            q.global_top_k,
            cancel,
            on_page,
        )?
    } else {
        scan_group_fixed(set, &shard_refs, q.ceiling, q, backend, cancel, on_page)?
    };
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
        proofs: vec![proof],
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
/// output is unchanged. Each branch's own top-N is
/// threshold-terminated (#34352), so the branch rankings the RRF
/// fusion consumes are exact, and each carries its [`MergeProof`].
pub fn fanout_scan_multi(set: &ShardSet, q: &MultiFanoutQuery<'_>) -> Result<FanoutResult> {
    fanout_scan_multi_inner(set, q, VectorBackend::Scan, None, None)
}

/// [`fanout_scan_multi`] under a requested vector strategy
/// (#32979), applied per shard exactly as in [`fanout_scan_mode`].
pub fn fanout_scan_multi_mode(
    set: &ShardSet,
    q: &MultiFanoutQuery<'_>,
    backend: VectorBackend,
) -> Result<FanoutResult> {
    fanout_scan_multi_inner(set, q, backend, None, None)
}

/// [`fanout_scan_multi`] with streaming pages and cooperative
/// cancellation (#34352); see [`fanout_scan_streaming`].
pub fn fanout_scan_multi_streaming(
    set: &ShardSet,
    q: &MultiFanoutQuery<'_>,
    cancel: &std::sync::atomic::AtomicBool,
    on_page: &mut dyn FnMut(ShardPage),
) -> Result<FanoutResult> {
    fanout_scan_multi_inner(set, q, VectorBackend::Scan, Some(cancel), Some(on_page))
}

#[allow(clippy::too_many_arguments)]
fn fanout_scan_multi_inner(
    set: &ShardSet,
    q: &MultiFanoutQuery<'_>,
    backend: VectorBackend,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_page: Option<&mut (dyn FnMut(ShardPage) + '_)>,
) -> Result<FanoutResult> {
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
                proofs: Vec::new(),
            });
        }
        return fanout_scan_inner(
            set,
            &FanoutQuery {
                qvec,
                shard_top_k: q.shard_top_k,
                global_top_k: q.global_top_k,
                filters: q.filters,
                topics: q.topics,
                ceiling: q.ceiling,
            },
            backend,
            cancel,
            on_page,
        );
    }
    let mut branch_hits: Vec<Vec<ShardHit>> = Vec::with_capacity(groups.len());
    let mut branches: Vec<FanoutBranch> = Vec::with_capacity(groups.len());
    let mut scanned: Vec<String> = Vec::new();
    let mut proofs: Vec<MergeProof> = Vec::with_capacity(groups.len());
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
        let group_q = FanoutQuery {
            qvec,
            shard_top_k: q.shard_top_k,
            global_top_k: q.global_top_k,
            filters: q.filters,
            topics: q.topics,
            ceiling: q.ceiling,
        };
        let (merged, proof) = if backend == VectorBackend::Scan {
            scan_group_threshold(
                set,
                members,
                q.ceiling,
                qvec,
                q.filters,
                q.shard_top_k,
                q.global_top_k,
                cancel,
                on_page.as_deref_mut(),
            )?
        } else {
            scan_group_fixed(
                set,
                members,
                q.ceiling,
                &group_q,
                backend,
                cancel,
                on_page.as_deref_mut(),
            )?
        };
        branches.push(FanoutBranch {
            model: model.clone(),
            shards: members.iter().map(|s| s.name.clone()).collect(),
            hits: merged.len(),
        });
        scanned.extend(members.iter().map(|s| s.name.clone()));
        branch_hits.push(merged);
        proofs.push(proof);
    }
    Ok(FanoutResult {
        hits: fuse_model_branches(&branch_hits, q.rrf_k, q.global_top_k),
        scanned,
        branches,
        proofs,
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
    let (hits, models, corpora, note, _proofs) =
        vector_pool_inner(set, topics, q, filters, model_embedder, None, None)?;
    Ok((hits, models, corpora, note))
}

/// [`vector_pool`] with streaming pages, cancellation and the
/// fan-out's merge proofs (#34352).
#[allow(clippy::type_complexity)]
fn vector_pool_streaming(
    set: &ShardSet,
    topics: Option<&[String]>,
    q: &BranchQuery,
    filters: &Filters,
    model_embedder: Option<&dyn ModelQueryEmbedder>,
    cancel: &std::sync::atomic::AtomicBool,
    on_page: &mut dyn FnMut(ShardPage),
) -> Result<(
    Vec<BranchHit>,
    std::collections::HashMap<i64, String>,
    std::collections::HashMap<i64, String>,
    Option<String>,
    Vec<MergeProof>,
)> {
    vector_pool_inner(
        set,
        topics,
        q,
        filters,
        model_embedder,
        Some(cancel),
        Some(on_page),
    )
}

#[allow(clippy::type_complexity)]
fn vector_pool_inner(
    set: &ShardSet,
    topics: Option<&[String]>,
    q: &BranchQuery,
    filters: &Filters,
    model_embedder: Option<&dyn ModelQueryEmbedder>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    mut on_page: Option<&mut (dyn FnMut(ShardPage) + '_)>,
) -> Result<(
    Vec<BranchHit>,
    std::collections::HashMap<i64, String>,
    std::collections::HashMap<i64, String>,
    Option<String>,
    Vec<MergeProof>,
)> {
    let Some(qvec) = q.query_vector.as_deref() else {
        return Ok((
            Vec::new(),
            std::collections::HashMap::new(),
            std::collections::HashMap::new(),
            None,
            Vec::new(),
        ));
    };
    // Index modes (#32979) are served per shard inside the
    // fan-out: shards whose discovery verified an index take the
    // index path, the rest scan exactly — the request is never
    // refused for asking, and never silently partial.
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
        let res = fanout_scan_multi_inner(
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
            q.vector_backend,
            cancel,
            on_page.as_deref_mut(),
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
            fanout_scan_inner(
                set,
                &FanoutQuery {
                    qvec,
                    shard_top_k: q.shard_top_k,
                    global_top_k: q.global_top_k,
                    filters,
                    topics,
                    ceiling,
                },
                q.vector_backend,
                cancel,
                on_page,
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
    let proofs = res.proofs;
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
    Ok((
        hits,
        candidate_models,
        candidate_corpora,
        branch_note,
        proofs,
    ))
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
        Ok(self.branch_pools_impl(q, filters, None)?.0)
    }

    fn branch_pools_streaming(
        &self,
        q: &BranchQuery,
        filters: &Filters,
        cancel: &std::sync::atomic::AtomicBool,
        sink: &(dyn Fn(crate::backend::BranchStreamEvent) + Sync),
    ) -> Result<(BranchPools, Vec<MergeProof>)> {
        self.branch_pools_impl(q, filters, Some((cancel, sink)))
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

impl<B: SearchBackend> ShardedBackend<B> {
    /// The shared branch construction behind `branch_pools` and
    /// `branch_pools_streaming` (#34352): identical guards,
    /// routing and pools; the streaming form additionally threads
    /// the cancel flag and the event sink into the vector fan-out
    /// and returns its merge proofs.
    fn branch_pools_impl(
        &self,
        q: &BranchQuery,
        filters: &Filters,
        stream: Option<(
            &std::sync::atomic::AtomicBool,
            &(dyn Fn(crate::backend::BranchStreamEvent) + Sync),
        )>,
    ) -> Result<(BranchPools, Vec<MergeProof>)> {
        // Corpus scope (#16880) is enforced at shard selection in
        // the vector fan-out — session-filtered vector queries
        // included, since #34290 gave the shards session metadata.
        // The FTS branch cannot scope by corpus (the keyword
        // stores carry no per-corpus branch filter), so a scoped
        // query that asks for it fails closed here rather than
        // serving unscoped hits.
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
        let (pools, proofs) = std::thread::scope(|scope| {
            let vec_handle = q.query_vector.is_some().then(|| {
                scope.spawn(move || {
                    if let Some((cancel, sink)) = stream {
                        let mut on_page = |page: ShardPage| {
                            sink(crate::backend::BranchStreamEvent::ShardPage {
                                shard: page.shard,
                                tier: page.tier,
                                round: page.round,
                                hits: page
                                    .hits
                                    .iter()
                                    .map(|h| BranchHit {
                                        chunk_id: h.chunk_id,
                                        dist: Some(h.dist),
                                    })
                                    .collect(),
                                deepest_dist: page.deepest_dist,
                                exhausted: page.exhausted,
                            });
                        };
                        let (hits, models, corpora, note, proofs) = vector_pool_streaming(
                            set,
                            topics,
                            q,
                            filters,
                            model_embedder,
                            cancel,
                            &mut on_page,
                        )?;
                        Ok::<_, Error>((hits, models, corpora, note, proofs))
                    } else {
                        let (hits, models, corpora, note) =
                            vector_pool(set, topics, q, filters, model_embedder)?;
                        Ok::<_, Error>((hits, models, corpora, note, Vec::new()))
                    }
                })
            });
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
                if let Some((_, sink)) = stream {
                    sink(crate::backend::BranchStreamEvent::BranchDone {
                        branch: "fts",
                        hits: pools.fts.len(),
                    });
                }
            }
            let mut proofs = Vec::new();
            if let Some(h) = vec_handle {
                let (hits, models, corpora, branch_note, vec_proofs) = h
                    .join()
                    .map_err(|_| Error::backend("shard vector branch panicked"))??;
                pools.vector = hits;
                pools.candidate_models = models;
                pools.candidate_corpora = corpora;
                proofs = vec_proofs;
                if let Some(note) = branch_note
                    && let Ok(mut fallback) = self.fallback_notes.lock()
                    && !fallback.contains(&note)
                {
                    fallback.push(note);
                }
                if let Some((_, sink)) = stream {
                    sink(crate::backend::BranchStreamEvent::BranchDone {
                        branch: "vector",
                        hits: pools.vector.len(),
                    });
                }
            }
            pools.corpus_watermark = self.current_watermark();
            Ok((pools, proofs))
        })?;
        Ok((pools, proofs))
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
            vec_index: false,
            session_metadata: false,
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
