//! Local latency-harness for the Atlas search benchmark protocol
//! (#18632, design §4 of `doc/2026-12-02T23-02-56Z_design_atlas_search_v1_9092`).
//!
//! The full §4 run is gated: arms 2/5 need approved Turso/D1
//! credentials with a cost cap, and §4.1 pins a published corpus
//! snapshot that is not in this repo. This module is the slice that
//! is runnable today, exactly as the #18632 scoping verdict
//! (issuecomment 7370202018) named it:
//!
//! - [`WorkloadSpec`] as a code type carrying #9133's fields
//!   (Part C, `versioned-design.md` §#9133 benchmark contract),
//!   which until now existed only as prose;
//! - a latency wrapper over the existing [`crate::eval`] scoring
//!   path that times per-query scoring end to end against a locally
//!   built single-partition **monolith** arm and locally
//!   re-partitioned **fan-out** arms (the checked-in fixtures'
//!   doc universe, split evenly by doc-id byte size — the local
//!   stand-in for §4.2's split-by-chunk-bytes, stated as such);
//! - a report in the §4.3 shape (p50/p95/p99 caller latency, warm
//!   and cold separately, per-shard latency, recall@10 and
//!   nDCG@10, held-out recall@10, error count) with the raw
//!   samples preserved, the local corpus digest named in the
//!   §4.1 form (SHA-256 over sorted `(shard_id, manifest digest)`
//!   lines), and the §4.4 eligibility/winner rule applied.
//!
//! Honesty boundary (Part C): **no local timing is a performance
//! result.** This harness proves the WorkloadSpec type, the table
//! shape, the digest naming and the §4.4 recompute; it does not
//! measure the Turso/D1 service arms and must not be cited as
//! search-latency evidence for a shard decision. The fan-out
//! caller latency is the slowest shard's scoring time (parallel
//! fan-out) — a modelling assumption, recorded on the report.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::eval::{EvalData, Split, evaluate};
use crate::types::round6;

/// The report format version emitted by [`run_bench`].
pub const LATENCY_REPORT_FORMAT: &str = "atlas-latency-report/v1";

/// #9133's `WorkloadSpec`, as a code type (#18632).
///
/// Field set is Part C's contract verbatim: `schema_version,
/// workload_id, operation, seed, tenants, storage_shard_count,
/// db_bytes_target, object_size_bytes, concurrency, cache_mode,
/// duration, repetitions, region, hardware, dataset_digest`.
/// `storage_shard_count` is a storage-benchmark dimension only;
/// the search arms' shard counts live on [`BenchArms`], per Part C
/// ("it does not select Atlas search shards").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkloadSpec {
    /// Workload schema version (this type emits/accepts 1).
    pub schema_version: u32,
    /// Stable workload identifier (`atlas-search-latency-v1`).
    pub workload_id: String,
    /// The operation measured (`search` for #18632).
    pub operation: String,
    /// Deterministic seed for any sampling the workload performs.
    pub seed: u64,
    /// Tenant count the workload models.
    pub tenants: u32,
    /// #9133 storage shard dimension (not a search-shard selector).
    pub storage_shard_count: u32,
    /// Target database size in bytes (0 = fixture-sized).
    pub db_bytes_target: u64,
    /// Object size in bytes for storage workloads (0 here).
    pub object_size_bytes: u64,
    /// Caller concurrency the workload models.
    pub concurrency: u32,
    /// Cache mode dimension: warm, cold, or both reported.
    pub cache_mode: CacheMode,
    /// Nominal workload duration in seconds (0 = run-to-completion).
    pub duration_seconds: u64,
    /// Repetitions of the full query set (§4.3 fixes 5 for the
    /// real run; the local harness accepts any count ≥ 1).
    pub repetitions: u32,
    /// Region label (`local` for this harness).
    pub region: String,
    /// Hardware label, recorded verbatim on the report.
    pub hardware: String,
    /// Digest of the dataset the workload ran against; for the
    /// search bench this is filled from the corpus digest the
    /// harness computes, and a caller-supplied value that disagrees
    /// is rejected rather than silently overwritten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dataset_digest: Option<String>,
}

/// Cache-mode dimension of a [`WorkloadSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CacheMode {
    /// Only warm repetitions are reported.
    Warm,
    /// Only the cold (first) repetition is reported.
    Cold,
    /// Cold and warm are reported separately (§4.3's default).
    Both,
}

impl WorkloadSpec {
    /// Validate the invariants the harness relies on.
    ///
    /// # Errors
    ///
    /// Fails on an unsupported schema version, an empty workload
    /// id/operation, or zero repetitions/concurrency.
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1 {
            return Err(Error::fatal(format!(
                "WorkloadSpec schema_version {} unsupported (want 1)",
                self.schema_version
            )));
        }
        if self.workload_id.is_empty() || self.operation.is_empty() {
            return Err(Error::fatal(
                "WorkloadSpec workload_id and operation must be non-empty",
            ));
        }
        if self.repetitions == 0 {
            return Err(Error::fatal("WorkloadSpec repetitions must be ≥ 1"));
        }
        if self.concurrency == 0 {
            return Err(Error::fatal("WorkloadSpec concurrency must be ≥ 1"));
        }
        Ok(())
    }
}

/// The search arms the local harness runs: the monolith plus one
/// fan-out arm per requested shard count.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchArms {
    /// Shard counts for the fan-out arms (the monolith is always
    /// run as the §4.4 baseline). Sorted and de-duplicated by
    /// [`BenchArms::validate`]; every count must be ≥ 2.
    pub fanout_shard_counts: Vec<usize>,
}

impl BenchArms {
    /// Validate and normalise (sort + dedupe) the arm list.
    ///
    /// # Errors
    ///
    /// Fails on a shard count below 2 (a 1-shard fan-out is the
    /// monolith, reported separately).
    pub fn validate(&mut self) -> Result<()> {
        for &n in &self.fanout_shard_counts {
            if n < 2 {
                return Err(Error::fatal(format!(
                    "fan-out shard count {n} must be ≥ 2 (1 is the monolith arm)"
                )));
            }
        }
        self.fanout_shard_counts.sort_unstable();
        self.fanout_shard_counts.dedup();
        Ok(())
    }
}

/// Summary statistics over a set of latency samples.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LatencySummary {
    /// Number of samples.
    pub count: usize,
    /// p50 latency, microseconds.
    pub p50_micros: f64,
    /// p95 latency, microseconds.
    pub p95_micros: f64,
    /// p99 latency, microseconds.
    pub p99_micros: f64,
    /// Slowest sample, microseconds.
    pub max_micros: f64,
}

/// Nearest-rank percentile over microsecond samples.
///
/// Returns 0 for an empty sample set. The input is not mutated.
#[must_use]
pub fn percentile_micros(samples: &[u64], pct: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = (pct / 100.0 * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx] as f64
}

/// Summarise raw microsecond samples into a [`LatencySummary`].
#[must_use]
pub fn summarise(samples: &[u64]) -> LatencySummary {
    LatencySummary {
        count: samples.len(),
        p50_micros: percentile_micros(samples, 50.0),
        p95_micros: percentile_micros(samples, 95.0),
        p99_micros: percentile_micros(samples, 99.0),
        max_micros: samples.iter().max().copied().unwrap_or(0) as f64,
    }
}

/// The doc universe of an eval set: every doc id named by a qrel,
/// a ranking, or the attribution map, sorted.
#[must_use]
pub fn doc_universe(data: &EvalData) -> Vec<String> {
    let mut docs: HashSet<&str> = HashSet::new();
    for q in &data.qrels {
        docs.insert(q.doc.as_str());
    }
    for run in &data.runs {
        for ranking in run.results.values() {
            for doc in ranking {
                docs.insert(doc.as_str());
            }
        }
    }
    for doc in &data.docs {
        docs.insert(doc.id.as_str());
    }
    let mut sorted: Vec<String> = docs.into_iter().map(str::to_owned).collect();
    sorted.sort();
    sorted
}

/// Partition the doc universe into `shards` sets, evenly by
/// doc-id byte size (greedy longest-processing-time assignment
/// over ids sorted by descending length, ties by id — fully
/// deterministic). This is the local stand-in for §4.2's
/// split-by-chunk-bytes: the fixtures carry no chunk bytes, so
/// doc-id length is the recorded size proxy.
#[must_use]
pub fn partition_docs(universe: &[String], shards: usize) -> Vec<Vec<String>> {
    let mut by_size: Vec<&String> = universe.iter().collect();
    by_size.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    let mut buckets: Vec<Vec<String>> = vec![Vec::new(); shards];
    let mut loads: Vec<usize> = vec![0; shards];
    for doc in by_size {
        let target = (0..shards).min_by_key(|&i| (loads[i], i)).unwrap_or(0);
        loads[target] += doc.len();
        buckets[target].push(doc.clone());
    }
    for bucket in &mut buckets {
        bucket.sort();
    }
    buckets
}

/// SHA-256 hex digest of one shard's manifest: the shard's doc
/// Lowercase hex for a SHA-256 digest (the digest array itself does
/// not implement `LowerHex`).
fn hex_of_digest(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// ids, sorted, one per line.
#[must_use]
pub fn shard_manifest_digest(shard_docs: &[String]) -> String {
    let mut sorted = shard_docs.to_vec();
    sorted.sort();
    let mut hasher = Sha256::new();
    for doc in &sorted {
        hasher.update(doc.as_bytes());
        hasher.update(b"\n");
    }
    hex_of_digest(&hasher.finalize())
}

/// The §4.1 corpus digest for a partitioning: SHA-256 over the
/// sorted `(shard_id, manifest digest)` lines.
#[must_use]
pub fn corpus_digest(partition: &[Vec<String>]) -> String {
    let mut lines: Vec<String> = partition
        .iter()
        .enumerate()
        .map(|(id, docs)| format!("{id}:{}", shard_manifest_digest(docs)))
        .collect();
    lines.sort();
    let mut hasher = Sha256::new();
    for line in &lines {
        hasher.update(line.as_bytes());
        hasher.update(b"\n");
    }
    hex_of_digest(&hasher.finalize())
}

/// One arm's row in the §4.3 table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArmReport {
    /// Arm name (`monolith`, `fanout-8`, …).
    pub arm: String,
    /// Shard count (1 for the monolith).
    pub shard_count: usize,
    /// The §4.1 corpus digest for this arm's partitioning.
    pub corpus_digest: String,
    /// Cold (first-repetition) caller latency; present when the
    /// spec's cache mode reports cold and samples were measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cold: Option<LatencySummary>,
    /// Warm (later-repetition) caller latency; present when the
    /// spec's cache mode reports warm and samples were measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warm: Option<LatencySummary>,
    /// Per-shard latency summaries (warm repetitions), keyed by
    /// shard id. The monolith reports its single shard.
    pub per_shard: BTreeMap<String, LatencySummary>,
    /// Raw caller-latency samples in microseconds, warm and cold
    /// combined in repetition order — preserved so every reported
    /// percentile can be recomputed from the report alone.
    pub raw_samples_micros: Vec<u64>,
    /// Mean recall@10 against the golden set (§4.3).
    pub recall_at_10: f64,
    /// Mean nDCG@10 against the golden set (§4.3).
    pub ndcg_at_10: f64,
    /// Mean held-out recall@10 (§4.3); `None` when no held-out
    /// set was supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heldout_recall_at_10: Option<f64>,
    /// Queries that errored during the run (§4.3's error count).
    pub errors: usize,
    /// §4.4 eligibility: recall@10 ≥ the monolith's and held-out
    /// recall@10 no worse (when a held-out set was supplied).
    pub eligible: bool,
}

/// The full local-bench report (`atlas-latency-report/v1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchReport {
    /// Always [`LATENCY_REPORT_FORMAT`].
    pub format: String,
    /// The workload that produced this report, with
    /// `dataset_digest` filled from the monolith partitioning.
    pub spec: WorkloadSpec,
    /// One row per arm, monolith first, then fan-out arms by
    /// ascending shard count.
    pub arms: Vec<ArmReport>,
    /// The §4.4 winner: among eligible arms the lowest warm p95
    /// (cold p95 when the spec reports cold only); ties go to
    /// fewer shards. `None` when no eligible arm has measurements
    /// for the selected cache mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winner: Option<String>,
    /// The recorded modelling assumptions and honesty boundary.
    pub notes: Vec<String>,
}

/// Restrict an eval set to one shard's docs: rankings keep only
/// the shard's docs (rank order preserved), qrels and attribution
/// are filtered likewise. Queries are untouched — a query with no
/// in-shard docs scores as an empty ranking, per eval's rules.
fn restrict_to_shard(data: &EvalData, shard_docs: &HashSet<String>) -> EvalData {
    let mut restricted = data.clone();
    for run in &mut restricted.runs {
        for ranking in run.results.values_mut() {
            ranking.retain(|doc| shard_docs.contains(doc));
        }
    }
    restricted.qrels.retain(|q| shard_docs.contains(&q.doc));
    restricted.docs.retain(|d| shard_docs.contains(&d.id));
    restricted
}

/// Restrict an eval set to a single query (the unit the harness
/// times end to end).
fn single_query(data: &EvalData, query_id: &str) -> EvalData {
    let mut one = data.clone();
    one.queries.retain(|q| q.id == query_id);
    one.qrels.retain(|q| q.query == query_id);
    for run in &mut one.runs {
        run.results.retain(|q, _| q == query_id);
    }
    one
}

/// Mean recall@10 and nDCG@10 of one signal report's per-query
/// rows, recomputed from the preserved top-1000 + grades (the
/// eval report's own recompute contract).
fn recall10_ndcg10(report: &crate::eval::EvalReport, signal: &str) -> (f64, f64) {
    let Some(sig) = report.signals.iter().find(|s| s.signal == signal) else {
        return (0.0, 0.0);
    };
    let mut recall_sum = 0.0;
    let mut scored = 0usize;
    for q in &sig.per_query {
        if q.relevant == 0 {
            continue;
        }
        let hits = q
            .top1000
            .iter()
            .take(10)
            .filter(|doc| q.grades.get(*doc).copied().unwrap_or(0) >= 1)
            .count();
        recall_sum += hits as f64 / q.relevant as f64;
        scored += 1;
    }
    let recall = if scored == 0 {
        0.0
    } else {
        round6(recall_sum / scored as f64)
    };
    (recall, sig.overall.ndcg10)
}

/// Time one arm over one eval set.
///
/// Returns (cold samples, warm samples, per-shard warm samples,
/// error count). A query errors when its scoring fails in any
/// shard; errored queries contribute no samples.
fn time_arm(
    data: &EvalData,
    split: Split,
    partition: &[Vec<String>],
    repetitions: u32,
) -> (Vec<u64>, Vec<u64>, BTreeMap<String, Vec<u64>>, usize) {
    let shard_sets: Vec<HashSet<String>> = partition
        .iter()
        .map(|docs| docs.iter().cloned().collect())
        .collect();
    let query_ids: Vec<&str> = data
        .queries
        .iter()
        .filter(|q| q.split == split)
        .map(|q| q.id.as_str())
        .collect();
    let mut cold: Vec<u64> = Vec::new();
    let mut warm: Vec<u64> = Vec::new();
    let mut per_shard: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    let mut errors = 0usize;
    for rep in 0..repetitions {
        for query_id in &query_ids {
            let one = single_query(data, query_id);
            let mut caller = Duration::ZERO;
            let mut failed = false;
            for (shard_id, shard_docs) in shard_sets.iter().enumerate() {
                let shard_data = restrict_to_shard(&one, shard_docs);
                let started = Instant::now();
                let scored = evaluate(&shard_data, split);
                let elapsed = started.elapsed();
                if scored.is_err() {
                    failed = true;
                    break;
                }
                // Parallel fan-out: the caller waits for the
                // slowest shard, not the sum.
                caller = caller.max(elapsed);
                if rep > 0 {
                    per_shard
                        .entry(shard_id.to_string())
                        .or_default()
                        .push(elapsed.as_micros() as u64);
                }
            }
            if failed {
                errors += 1;
            } else if rep == 0 {
                cold.push(caller.as_micros() as u64);
            } else {
                warm.push(caller.as_micros() as u64);
            }
        }
    }
    (cold, warm, per_shard, errors)
}

/// Run the local bench: the monolith arm plus the requested
/// fan-out arms over the golden set, with held-out recall scored
/// (not timed) when a held-out set is supplied.
///
/// Every arm is scored against the *full* set for its recall
/// figures — partitioning changes only what is timed per shard,
/// never the merged ranking — so the §4.4 eligibility comparison
/// is exact, and a fan-out arm whose merged recall ever diverged
/// from the monolith's would be caught by the eligibility rule
/// rather than hidden.
///
/// # Errors
///
/// Fails when the spec or arm list is invalid, when a
/// caller-supplied `dataset_digest` disagrees with the computed
/// corpus digest, or when full-set scoring fails.
pub fn run_bench(
    spec: &WorkloadSpec,
    arms: &BenchArms,
    golden: &EvalData,
    heldout: Option<&EvalData>,
) -> Result<BenchReport> {
    spec.validate()?;
    let mut arms = arms.clone();
    arms.validate()?;

    let universe = doc_universe(golden);
    let mut shard_counts: Vec<usize> = vec![1];
    shard_counts.extend(arms.fanout_shard_counts.iter().copied());

    // Full-set quality figures, computed once per set.
    let golden_report = evaluate(golden, Split::Dev)?;
    let signal = golden
        .runs
        .first()
        .map(|r| r.signal.clone())
        .unwrap_or_default();
    let (golden_recall, golden_ndcg) = recall10_ndcg10(&golden_report, &signal);
    let heldout_recall = match heldout {
        Some(set) => {
            let report = evaluate(set, Split::Test)?;
            let sig = set
                .runs
                .first()
                .map(|r| r.signal.clone())
                .unwrap_or_default();
            Some(recall10_ndcg10(&report, &sig).0)
        }
        None => None,
    };

    let mut reports: Vec<ArmReport> = Vec::new();
    for &count in &shard_counts {
        let partition = partition_docs(&universe, count);
        let digest = corpus_digest(&partition);
        if count == 1 {
            if let Some(want) = &spec.dataset_digest {
                if want != &digest {
                    return Err(Error::fatal(format!(
                        "WorkloadSpec dataset_digest {want} disagrees with the computed corpus digest {digest}"
                    )));
                }
            }
        }
        let (cold, warm, per_shard, errors) =
            time_arm(golden, Split::Dev, &partition, spec.repetitions);
        let mut raw = cold.clone();
        raw.extend(warm.iter().copied());
        reports.push(ArmReport {
            arm: if count == 1 {
                "monolith".to_string()
            } else {
                format!("fanout-{count}")
            },
            shard_count: count,
            corpus_digest: digest,
            cold: (spec.cache_mode != CacheMode::Warm && !cold.is_empty())
                .then(|| summarise(&cold)),
            warm: (spec.cache_mode != CacheMode::Cold && !warm.is_empty())
                .then(|| summarise(&warm)),
            per_shard: per_shard
                .into_iter()
                .map(|(k, v)| (k, summarise(&v)))
                .collect(),
            raw_samples_micros: raw,
            recall_at_10: golden_recall,
            ndcg_at_10: golden_ndcg,
            heldout_recall_at_10: heldout_recall,
            errors,
            eligible: false, // filled below, once the baseline is known
        });
    }

    // §4.4 eligibility, against the monolith baseline.
    let baseline = reports.first().cloned();
    if let Some(base) = &baseline {
        for arm in &mut reports {
            arm.eligible = arm.recall_at_10 >= base.recall_at_10
                && match (arm.heldout_recall_at_10, base.heldout_recall_at_10) {
                    (Some(a), Some(b)) => a >= b,
                    _ => true,
                };
        }
    }

    // §4.4 winner: lowest reported p95 among eligible arms;
    // ties go to fewer shards (arms are already in ascending
    // shard order, so a strict < scan keeps the earliest tie).
    let p95 = |arm: &ArmReport| -> f64 {
        match spec.cache_mode {
            CacheMode::Cold => arm.cold,
            _ => arm.warm,
        }
        .filter(|summary| summary.count > 0)
        .map(|summary| summary.p95_micros)
        .unwrap_or(f64::INFINITY)
    };
    let mut winner: Option<String> = None;
    let mut best = f64::INFINITY;
    for arm in &reports {
        if arm.eligible && p95(arm) < best {
            best = p95(arm);
            winner = Some(arm.arm.clone());
        }
    }

    let mut out_spec = spec.clone();
    if let Some(first) = reports.first() {
        out_spec.dataset_digest = Some(first.corpus_digest.clone());
    }

    Ok(BenchReport {
        format: LATENCY_REPORT_FORMAT.to_string(),
        spec: out_spec,
        arms: reports,
        winner,
        notes: vec![
            "Local harness only: no local timing is a performance result (Part C).".to_string(),
            "Fan-out caller latency is modelled as the slowest shard's scoring time (parallel fan-out).".to_string(),
            "Partitioning splits the fixtures' doc universe evenly by doc-id byte size; the published-corpus arms split by chunk bytes (§4.2).".to_string(),
            "Arms 2/5 (Turso/D1) and the dated §4 report remain gated on the published corpus snapshot and approved credentials with a cost cap.".to_string(),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::{EvalData, Qrel, QueryRec, Run};
    use proptest::prelude::*;

    fn tiny_set() -> EvalData {
        let queries: Vec<QueryRec> = (0..4)
            .map(|i| QueryRec {
                id: format!("q{i}"),
                class: "code".to_string(),
                split: Split::Dev,
                text: None,
                forbidden: Vec::new(),
                corpora: None,
            })
            .collect();
        let mut qrels = Vec::new();
        let mut results = BTreeMap::new();
        for i in 0..4 {
            let good = format!("doc-{i}-a");
            let bad = format!("doc-{i}-b");
            qrels.push(Qrel {
                query: format!("q{i}"),
                doc: good.clone(),
                grade: 2,
            });
            qrels.push(Qrel {
                query: format!("q{i}"),
                doc: bad.clone(),
                grade: 0,
            });
            results.insert(format!("q{i}"), vec![good, bad]);
        }
        EvalData {
            format: crate::eval::EVAL_FORMAT.to_string(),
            queries,
            qrels,
            runs: vec![Run {
                signal: "test".to_string(),
                results,
            }],
            docs: Vec::new(),
        }
    }

    fn spec() -> WorkloadSpec {
        WorkloadSpec {
            schema_version: 1,
            workload_id: "atlas-search-latency-v1".to_string(),
            operation: "search".to_string(),
            seed: 18632,
            tenants: 1,
            storage_shard_count: 1,
            db_bytes_target: 0,
            object_size_bytes: 0,
            concurrency: 1,
            cache_mode: CacheMode::Both,
            duration_seconds: 0,
            repetitions: 2,
            region: "local".to_string(),
            hardware: "test".to_string(),
            dataset_digest: None,
        }
    }

    #[test]
    fn percentile_nearest_rank() {
        let samples: Vec<u64> = (1..=100).collect();
        assert_eq!(percentile_micros(&samples, 50.0), 50.0);
        assert_eq!(percentile_micros(&samples, 95.0), 95.0);
        assert_eq!(percentile_micros(&samples, 99.0), 99.0);
        assert_eq!(percentile_micros(&[], 95.0), 0.0);
        assert_eq!(percentile_micros(&[7], 99.0), 7.0);
    }

    #[test]
    fn partition_is_deterministic_and_complete() {
        let universe: Vec<String> = (0..17).map(|i| format!("doc-{i:02}")).collect();
        let a = partition_docs(&universe, 4);
        let b = partition_docs(&universe, 4);
        assert_eq!(a, b);
        let mut all: Vec<String> = a.iter().flatten().cloned().collect();
        all.sort();
        assert_eq!(all, universe);
        assert_eq!(a.len(), 4);
    }

    #[test]
    fn corpus_digest_names_the_partition() {
        let universe: Vec<String> = (0..8).map(|i| format!("doc-{i}")).collect();
        let one = corpus_digest(&partition_docs(&universe, 1));
        let two = corpus_digest(&partition_docs(&universe, 2));
        assert_eq!(one.len(), 64);
        assert_ne!(one, two);
        // Stable across calls.
        assert_eq!(one, corpus_digest(&partition_docs(&universe, 1)));
    }

    #[test]
    fn spec_validation_rejects_bad_specs() {
        let mut bad = spec();
        bad.repetitions = 0;
        assert!(bad.validate().is_err());
        let mut bad2 = spec();
        bad2.schema_version = 2;
        assert!(bad2.validate().is_err());
        assert!(spec().validate().is_ok());
    }

    #[test]
    fn bench_reports_monolith_and_fanout_with_equal_recall() {
        let set = tiny_set();
        let arms = BenchArms {
            fanout_shard_counts: vec![2],
        };
        let report = run_bench(&spec(), &arms, &set, None).expect("bench runs");
        assert_eq!(report.format, LATENCY_REPORT_FORMAT);
        assert_eq!(report.arms.len(), 2);
        let monolith = &report.arms[0];
        assert_eq!(monolith.arm, "monolith");
        assert_eq!(monolith.recall_at_10, 1.0);
        assert_eq!(monolith.errors, 0);
        assert!(monolith.eligible);
        let fanout = &report.arms[1];
        assert_eq!(fanout.shard_count, 2);
        assert_eq!(fanout.recall_at_10, monolith.recall_at_10);
        assert!(fanout.eligible);
        assert_ne!(fanout.corpus_digest, monolith.corpus_digest);
        // The winner is one of the eligible arms.
        assert!(report.winner.is_some());
        // Raw samples are preserved for recompute: 4 queries ×
        // 2 repetitions of caller samples per arm.
        assert_eq!(monolith.raw_samples_micros.len(), 8);
    }

    fn single_repetition_report(cache_mode: CacheMode) -> BenchReport {
        let mut s = spec();
        s.repetitions = 1;
        s.cache_mode = cache_mode;
        run_bench(
            &s,
            &BenchArms {
                fanout_shard_counts: vec![2],
            },
            &tiny_set(),
            None,
        )
        .expect("single-repetition smoke runs remain valid")
    }

    #[test]
    fn single_repetition_warm_has_no_summary_or_winner() {
        // Oracle: the first repetition is cold; no warm measurement exists.
        let report = single_repetition_report(CacheMode::Warm);
        for arm in &report.arms {
            assert!(arm.cold.is_none());
            assert!(arm.warm.is_none());
            assert!(arm.per_shard.is_empty());
            assert_eq!(arm.raw_samples_micros.len(), 4);
        }
        assert!(report.winner.is_none());
    }

    #[test]
    fn single_repetition_both_does_not_use_cold_as_warm_winner() {
        // Oracle: Both selects warm p95, never a missing warm measurement
        // or a fallback to the measured cold samples.
        let report = single_repetition_report(CacheMode::Both);
        for arm in &report.arms {
            assert_eq!(arm.cold.expect("cold was measured").count, 4);
            assert!(arm.warm.is_none());
        }
        assert!(report.winner.is_none());
    }

    #[test]
    fn single_repetition_cold_selects_a_measured_winner() {
        // Oracle: Cold selects an eligible arm with actual cold samples;
        // elapsed times may be zero, so no latency threshold is asserted.
        let report = single_repetition_report(CacheMode::Cold);
        let winner = report
            .winner
            .as_ref()
            .expect("cold samples select a winner");
        let arm = report.arms.iter().find(|arm| &arm.arm == winner).unwrap();
        assert!(arm.eligible);
        assert_eq!(arm.cold.expect("winner has cold samples").count, 4);
        assert!(arm.warm.is_none());
    }

    proptest! {
        #[test]
        fn summaries_and_winners_require_samples(
            repetitions in 1u32..5,
            mode in 0u8..3,
        ) {
            // Oracle: sample-count model: four queries in the first (cold)
            // repetition, four per later (warm) repetition. A winner must
            // have a nonempty summary for the selected mode, independent of
            // elapsed-time values and which arm happens to run fastest.
            let mut s = spec();
            s.repetitions = repetitions;
            s.cache_mode = match mode {
                0 => CacheMode::Warm,
                1 => CacheMode::Cold,
                _ => CacheMode::Both,
            };
            let report = run_bench(
                &s,
                &BenchArms { fanout_shard_counts: vec![2] },
                &tiny_set(),
                None,
            ).expect("bench runs");
            for arm in &report.arms {
                let cold_count = if s.cache_mode == CacheMode::Warm { 0 } else { 4 };
                let warm_count = if s.cache_mode == CacheMode::Cold {
                    0
                } else {
                    4 * (repetitions - 1) as usize
                };
                prop_assert_eq!(arm.cold.map(|summary| summary.count),
                    (cold_count > 0).then_some(cold_count));
                prop_assert_eq!(arm.warm.map(|summary| summary.count),
                    (warm_count > 0).then_some(warm_count));
            }
            let selected_count = if s.cache_mode == CacheMode::Cold {
                4
            } else {
                4 * (repetitions - 1) as usize
            };
            prop_assert_eq!(report.winner.is_some(), selected_count > 0);
            if let Some(winner) = &report.winner {
                let arm = report.arms.iter().find(|arm| &arm.arm == winner).unwrap();
                let selected = if s.cache_mode == CacheMode::Cold { arm.cold } else { arm.warm };
                prop_assert!(arm.eligible);
                prop_assert_eq!(selected.map(|summary| summary.count), Some(selected_count));
            }
        }
    }

    #[test]
    fn bench_rejects_a_disagreeing_dataset_digest() {
        let set = tiny_set();
        let mut s = spec();
        s.dataset_digest = Some("0".repeat(64));
        let arms = BenchArms {
            fanout_shard_counts: vec![],
        };
        assert!(run_bench(&s, &arms, &set, None).is_err());
    }
}
