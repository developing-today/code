//! Query-trace capture — `atlas-query-trace/v1` (issue #9973,
//! follow-on 1 of the #6027 design, doc
//! `2026-11-10T20-41-01Z_design_atlas_retrieval_stats_feedback.md`
//! sections 2-3).
//!
//! Every executed search mints a UUIDv7 `query_id`, builds one
//! trace record carrying per-result stage scores for EVERY pool
//! entrant (served or not), and persists it through a
//! [`TraceSink`] BEFORE the response is released. The write is
//! fail-closed (design invariant 2): a sink failure is a search
//! failure, never a silently untraced success.
//!
//! Embedding-model provenance (#7647, M5 of the #6060 one-model
//! decision): the record head carries `query_embedding_model`
//! (the model the query was embedded with) once, and every result
//! carries `embedding_model` copied from the manifest of the
//! shard that produced that candidate (`BranchPools::
//! candidate_models`; null when the candidate's provenance is
//! unknown, per the identity note below). The distinct candidate
//! models are listed at the head as `embedding_models`; when two
//! or more distinct values appear, `embedding_model_breach` is
//! true — positive evidence of an M1 breach, surfaced as-is,
//! never silently normalised or split. Statistics stay computed
//! over the whole result set without per-model conditioning.
//!
//! Identity note: the design resolves each chunk to
//! `(source_file_id, embed_id, embed_content_hash)` via the chunk
//! detail row and the versioning design's content version. That
//! versioning layer is not in this codebase yet — the detail row
//! carries no such columns — so those fields are emitted as null
//! until it lands; `sensitivity` is the detail row's resolved
//! effective sensitivity. The schema value stays
//! `atlas-query-trace/v1`: filling a null in is not a field
//! redefinition.
//!
//! Query-as-data additions (#18607, G1 of the #9099 design,
//! `doc/2026-12-02T22-57-34Z_design_atlas_query_as_data_9099/note.md`
//! sections 2, 5, 6.3): every record now also carries
//! `disclosure_context`, `parameters_hash`, `served_set_hash`, a
//! `provenance` block (one entry per tool in section 5),
//! `query_embed` (the G2 query-embed store's outcome, #18608;
//! null when the search ran no vector branch or no store was
//! attached) and `archive` (`written: false` until G3 lands the
//! query-archive writer). All keys are additive; the schema value stays
//! `atlas-query-trace/v1`. The search response envelope gains the
//! `versions` short form (section 6.3) built from the same
//! provenance, so a caller can cite versions without fetching the
//! record.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value as Json, json};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::filters::Filters;
use crate::query_embed::QueryEmbedOutcome;
use crate::fusion::FusedEntry;
use crate::search::SearchOptions;
use crate::types::{BranchPools, ChunkDetail, round6};

pub const TRACE_SCHEMA: &str = "atlas-query-trace/v1";

/// Who/what executed the search, per the design's record shape.
/// Front-ends fill this in; `retry_of` links a retry execution to
/// the query it retries (a retry is its own execution with its
/// own query_id).
#[derive(Debug, Clone)]
pub struct TraceContext {
    /// `cli | service-api | ui:<name>`.
    pub surface: String,
    /// `drew | agent | user`.
    pub requester_kind: String,
    /// Stable requester id.
    pub requester_id: String,
    pub retry_of: Option<String>,
    /// Whether the surface's retention class permits storing the
    /// raw query text (the hash is always stored).
    pub retain_query_text: bool,
}

impl TraceContext {
    pub fn new(
        surface: impl Into<String>,
        requester_kind: impl Into<String>,
        requester_id: impl Into<String>,
    ) -> TraceContext {
        TraceContext {
            surface: surface.into(),
            requester_kind: requester_kind.into(),
            requester_id: requester_id.into(),
            retry_of: None,
            retain_query_text: false,
        }
    }
}

/// The trace persistence seam. Implementations must return Err on
/// any failure — the caller treats that as a failed search.
pub trait TraceSink {
    fn write_trace(&self, record: &Json) -> Result<()>;
}

/// The production sink: one JSONL file per day under the Atlas
/// state root (`traces/atlas-traces-YYYY-MM-DD.jsonl`), appended
/// one record per line, per design section 3.
#[derive(Debug, Clone)]
pub struct JsonlTraceSink {
    dir: PathBuf,
}

impl JsonlTraceSink {
    pub fn new(dir: PathBuf) -> JsonlTraceSink {
        JsonlTraceSink { dir }
    }

    /// `~/.local/state/atlas-search/traces` - the same state root
    /// as the service config and model store. Resolved through
    /// the crate's home-resolution contract (issues #5640 /
    /// #5762): a missing or empty HOME fails loudly naming HOME,
    /// never a CWD-relative substitute (issue #13279).
    pub fn default_dir() -> PathBuf {
        crate::require_home().join(".local/state/atlas-search/traces")
    }
}

impl TraceSink for JsonlTraceSink {
    fn write_trace(&self, record: &Json) -> Result<()> {
        std::fs::create_dir_all(&self.dir).map_err(|e| {
            Error::backend(format!(
                "trace sink: cannot create {}: {e}",
                self.dir.display()
            ))
        })?;
        // File per day, from the record's own ts (its date part).
        let day = record
            .get("ts")
            .and_then(Json::as_str)
            .map(|ts| ts.get(..10).unwrap_or("unknown"))
            .unwrap_or("unknown");
        let path = self.dir.join(format!("atlas-traces-{day}.jsonl"));
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|e| {
                Error::backend(format!("trace sink: cannot open {}: {e}", path.display()))
            })?;
        let line = serde_json::to_string(record)
            .map_err(|e| Error::backend(format!("trace sink: cannot serialise record: {e}")))?;
        f.write_all(line.as_bytes())
            .and_then(|()| f.write_all(b"\n"))
            .map_err(|e| {
                Error::backend(format!("trace sink: cannot write {}: {e}", path.display()))
            })?;
        Ok(())
    }
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Mint a UUIDv7 (RFC 9562): 48-bit unix-ms timestamp, version 7,
/// variant 10, remaining bits from /dev/urandom (falling back to a
/// time/pid/counter mix where urandom is unreadable).
pub fn new_query_id() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let mut rand = [0u8; 10];
    let filled = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| {
            use std::io::Read;
            f.read_exact(&mut rand)
        })
        .is_ok();
    if !filled {
        let c = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
        let seed = ms ^ (std::process::id() as u64) << 17 ^ c.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut x = seed;
        for b in rand.iter_mut() {
            // xorshift64* — fallback entropy only.
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            *b = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 56) as u8;
        }
    }
    let mut b = [0u8; 16];
    b[0..6].copy_from_slice(&ms.to_be_bytes()[2..8]);
    b[6] = 0x70 | (rand[0] & 0x0f);
    b[7] = rand[1];
    b[8] = 0x80 | (rand[2] & 0x3f);
    b[9..16].copy_from_slice(&rand[3..10]);
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

/// sha256 hex of the normalised query text (trimmed, whitespace
/// collapsed) — the grouping key statistics use.
pub fn query_text_hash(query: &str) -> String {
    let normalised = query.split_whitespace().collect::<Vec<_>>().join(" ");
    let digest = Sha256::digest(normalised.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 hex of a byte string.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Canonical JSON: object keys sorted recursively, no whitespace.
/// Two values that differ only in key order canonicalise to the
/// same string (design section 2: `parameters_hash` is the hash of
/// the canonical JSON of `parameters`).
pub fn canonical_json(value: &Json) -> String {
    match value {
        Json::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).expect("string key serialises"),
                        canonical_json(&map[*k])
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Json::Array(items) => {
            let inner: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", inner.join(","))
        }
        scalar => serde_json::to_string(scalar).expect("scalar serialises"),
    }
}

/// `parameters_hash` (design section 2): SHA-256 of the canonical
/// JSON of the record's `parameters` object. With
/// `query_text_hash` it is the series key.
pub fn parameters_hash(parameters: &Json) -> String {
    sha256_hex(canonical_json(parameters).as_bytes())
}

/// `served_set_hash` (design section 2): SHA-256 over the ordered
/// served list `(rank, chunk_id, embed_content_hash or chunk_id
/// when null)`, canonicalised as a JSON array of triples.
fn served_set_hash(results: &[Json], served: &[i64]) -> String {
    let triples: Vec<Json> = served
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let hash = results
                .iter()
                .find(|r| r.get("chunk_id").and_then(Json::as_i64) == Some(*id))
                .and_then(|r| r.get("embed_content_hash"))
                .and_then(Json::as_str)
                .map_or_else(|| Json::from(*id), |h| Json::String(h.to_string()));
            json!([i + 1, id, hash])
        })
        .collect();
    sha256_hex(canonical_json(&Json::Array(triples)).as_bytes())
}

/// One tool's provenance entry (design section 5):
/// `{version, hash, source}`. A value that cannot be read is null
/// and `source` says where it would have been read from, so the
/// null is explainable rather than silent; a missing value never
/// fails the search.
#[derive(Debug, Clone)]
pub struct ToolProvenance {
    pub version: Option<String>,
    pub hash: Option<String>,
    pub source: String,
}

impl ToolProvenance {
    fn readable(version: Option<String>, hash: Option<String>, source: &str) -> ToolProvenance {
        ToolProvenance {
            version,
            hash,
            source: source.to_string(),
        }
    }

    fn to_json(&self) -> Json {
        json!({
            "version": self.version,
            "hash": self.hash,
            "source": self.source,
        })
    }
}

/// SHA-256 of the running executable, computed once per process
/// (design section 5: hashes are computed once, never per query).
/// Null where the executable cannot be read (non-Linux hosts, a
/// deleted binary); the caller records the null with its source.
///
/// Never blocks the caller (#18718): reading and hashing the whole
/// executable — a large debug binary in tests — inside a
/// `OnceLock::get_or_init` made every concurrent first search wait
/// behind it, blowing the server tests' job-completion window. The
/// hash is computed on a background thread spawned by the first
/// call; until it lands, this returns null (recorded with its
/// source, as the design allows for unreadable values), and later
/// searches pick the finished hash up.
fn executable_hash_state() -> &'static std::sync::Mutex<Option<Option<String>>> {
    static CACHE: OnceLock<std::sync::Mutex<Option<Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

fn executable_hash() -> Option<String> {
    static SPAWNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let cache = executable_hash_state();
    if let Ok(guard) = cache.lock()
        && let Some(value) = &*guard
    {
        return value.clone();
    }
    if !SPAWNED.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| {
            let value = std::fs::read("/proc/self/exe")
                .ok()
                .map(|bytes| sha256_hex(&bytes));
            if let Ok(mut guard) = executable_hash_state().lock() {
                *guard = Some(value);
            }
        });
    }
    None
}

/// The `provenance` block (design section 5): one entry per tool
/// involved in producing an answer. Gathered once per search from
/// what the search itself knows; tools whose values live outside
/// atlas-core record null with the source they will be read from
/// when their owning slice lands.
#[derive(Debug, Clone)]
pub struct Provenance {
    pub search_build: ToolProvenance,
    pub worker: ToolProvenance,
    pub embedder: ToolProvenance,
    pub corpus: ToolProvenance,
    pub query_parameters: ToolProvenance,
    pub metadata_schema: ToolProvenance,
    pub store_schemas: ToolProvenance,
    /// The corpus watermark (#18630, design #9092 section 5.1):
    /// the monotonic promotion count the fan-out read from the
    /// stage registry, reported in the `versions` short form as
    /// the integer `corpus_watermark`. Kept beside — not inside —
    /// the corpus tool record: that record's `version` is a string
    /// slot, while the watermark contract with the Worker is a
    /// JSON number. `None` when the fan-out had no stage registry
    /// attached; the short form then reports null (absence is not
    /// an observation).
    pub corpus_watermark: Option<i64>,
}

impl Provenance {
    pub fn gather(opts: &SearchOptions, pools: &BranchPools) -> Provenance {
        // search_build: crate version plus the build-time commit
        // stamp where the build provides one (ATLAS_BUILD_COMMIT);
        // the executable hash is computed once per process.
        let build_version = match option_env!("ATLAS_BUILD_COMMIT") {
            Some(commit) => format!("{}+{commit}", env!("CARGO_PKG_VERSION")),
            None => env!("CARGO_PKG_VERSION").to_string(),
        };
        // corpus: the distinct candidate corpora recorded at
        // fan-out (#16880), hashed over the sorted list. The
        // monotonic watermark itself is section A's (#9092),
        // landed by #18630: it rides on the pools from the stage
        // registry and is reported beside this record (see
        // `corpus_watermark` below), so `version` stays null.
        let mut corpora: Vec<&String> = pools.candidate_corpora.values().collect();
        corpora.sort();
        corpora.dedup();
        let corpus_hash = if corpora.is_empty() {
            None
        } else {
            Some(sha256_hex(
                canonical_json(&json!(corpora)).as_bytes(),
            ))
        };
        // query_parameters: the versioned contract as compiled in;
        // its serialised form is the contract's canonical content.
        let params_json = serde_json::to_value(&opts.parameters)
            .expect("SearchParametersV1 serializes to a JSON value");
        let params_version = params_json
            .get("parameters_version")
            .map(|v| v.to_string());
        let params_hash = sha256_hex(canonical_json(&params_json).as_bytes());
        Provenance {
            search_build: ToolProvenance::readable(
                Some(build_version),
                executable_hash(),
                "build stamp; /proc/self/exe",
            ),
            worker: ToolProvenance::readable(
                None,
                None,
                "Worker bindings (CF_VERSION_METADATA) — atlas-core executes outside the Worker; G4 (#18610) wires the binding",
            ),
            embedder: ToolProvenance::readable(
                Some(opts.model.clone()),
                None,
                "model directory — file hashes are computed at model load, not exposed to the trace builder",
            ),
            corpus: ToolProvenance::readable(
                None,
                corpus_hash,
                "atlas_manifest rows — candidate corpora recorded at fan-out (#16880); the section A watermark rides on the pools from the stage registry (#18630)",
            ),
            query_parameters: ToolProvenance::readable(
                params_version,
                Some(params_hash),
                "build — query-parameters contract as compiled in (SearchParametersV1)",
            ),
            metadata_schema: ToolProvenance::readable(
                None,
                None,
                "row metadata — the section C schema version is not carried on chunk detail rows",
            ),
            store_schemas: ToolProvenance::readable(
                None,
                None,
                "registry — the atlas_versions digest (G5, #18611) has not landed",
            ),
            corpus_watermark: pools.corpus_watermark,
        }
    }

    pub fn to_json(&self) -> Json {
        json!({
            "search_build": self.search_build.to_json(),
            "worker": self.worker.to_json(),
            "embedder": self.embedder.to_json(),
            "corpus": self.corpus.to_json(),
            "query_parameters": self.query_parameters.to_json(),
            "metadata_schema": self.metadata_schema.to_json(),
            "store_schemas": self.store_schemas.to_json(),
        })
    }

    /// The `versions` short form (design section 6.3) carried by
    /// every search response envelope next to `query_id`:
    /// `{search_build, worker?, embedder, corpus_watermark,
    /// registry_digest}`. `worker` appears only when a Worker
    /// version is known.
    pub fn versions_short_form(&self) -> Json {
        let mut out = Map::new();
        out.insert(
            "search_build".into(),
            self.search_build
                .version
                .clone()
                .map_or(Json::Null, Json::String),
        );
        if let Some(w) = &self.worker.version {
            out.insert("worker".into(), Json::String(w.clone()));
        }
        out.insert(
            "embedder".into(),
            self.embedder.version.clone().map_or(Json::Null, Json::String),
        );
        out.insert(
            "corpus_watermark".into(),
            // The §5.1 contract is a JSON number (the Worker's
            // keeper validates a safe integer, #18630) — never the
            // corpus record's string version slot.
            self.corpus_watermark.map_or(Json::Null, Json::from),
        );
        out.insert(
            "registry_digest".into(),
            self.store_schemas
                .hash
                .clone()
                .map_or(Json::Null, Json::String),
        );
        Json::Object(out)
    }
}

/// RFC3339 UTC for a unix-ms instant (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn rfc3339_utc(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        tod / 3600,
        (tod / 60) % 60,
        tod % 60
    )
}

/// Howard Hinnant's civil-from-days algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// What the Jaccard rescore did to the fused pool, for the trace.
///
/// `fused` is the pool in fusion order with fusion scores, taken
/// before the rescore reordered it; `depth` is how many of its
/// leading entries were rescored.
#[derive(Debug, Clone)]
pub struct RescoreTrace {
    /// The fused pool before the rescore, in fusion order.
    pub fused: Vec<FusedEntry>,
    /// The number of leading fused entries the rescore touched.
    pub depth: usize,
}

/// Assemble one `atlas-query-trace/v1` record. `ranked` is the
/// full pool in its final order (every entrant); `rescore` carries
/// the pre-rescore fusion order when a rescore ran; `served`
/// lists the chunk ids actually rendered, in rendered order —
/// entrants not in `served` are recorded with `served: false`
/// and no final rank. `shard_id` names the single logical shard
/// the backends present to fusion today (the backend name).
#[allow(clippy::too_many_arguments)]
pub fn build_trace_record(
    query_id: &str,
    ctx: &TraceContext,
    started_ms: u64,
    duration_ms: u64,
    opts: &SearchOptions,
    filters: &Filters,
    shard_id: &str,
    pools: &BranchPools,
    ranked: &[FusedEntry],
    rescore: Option<&RescoreTrace>,
    vec_dist: &HashMap<i64, Option<f64>>,
    details: &HashMap<i64, ChunkDetail>,
    served: &[i64],
    provenance: &Provenance,
    query_embed: Option<&QueryEmbedOutcome>,
) -> Json {
    // Fusion rank and score per entrant. Without a rescore the
    // final order is the fusion order; with one, the snapshot
    // taken before the rescore is the fusion record.
    let fusion: HashMap<i64, (usize, f64)> = rescore
        .map_or(ranked, |r| r.fused.as_slice())
        .iter()
        .enumerate()
        .map(|(i, e)| (e.chunk_id, (i + 1, e.score)))
        .collect();
    let rescore_depth = rescore.map_or(0, |r| r.depth);
    let fts_rank: HashMap<i64, usize> = pools
        .fts
        .iter()
        .enumerate()
        .map(|(i, h)| (h.chunk_id, i + 1))
        .collect();
    let vec_rank: HashMap<i64, usize> = pools
        .vector
        .iter()
        .enumerate()
        .map(|(i, h)| (h.chunk_id, i + 1))
        .collect();
    let served_rank: HashMap<i64, usize> = served
        .iter()
        .enumerate()
        .map(|(i, id)| (*id, i + 1))
        .collect();

    let mut distinct_models: Vec<String> = Vec::new();
    let mut results = Vec::new();
    for (i, e) in ranked.iter().enumerate() {
        let d = details.get(&e.chunk_id);
        // Shard stage: the branch where the entrant ranked best
        // (rank_sources in the merge stage preserves both). The
        // branch score is the vector distance for the vector
        // branch; the FTS branch carries no per-hit score in
        // BranchHit, so it is null there.
        let (branch, rank_in_shard, shard_score) =
            match (fts_rank.get(&e.chunk_id), vec_rank.get(&e.chunk_id)) {
                (Some(f), Some(v)) if v <= f => (
                    "vector",
                    *v,
                    vec_dist.get(&e.chunk_id).copied().flatten().map(round6),
                ),
                (Some(f), _) => ("fts", *f, None),
                (None, Some(v)) => (
                    "vector",
                    *v,
                    vec_dist.get(&e.chunk_id).copied().flatten().map(round6),
                ),
                (None, None) => ("fts", 0, None),
            };
        let mut stages = Map::new();
        stages.insert(
            "shard".into(),
            json!({
                "shard_id": shard_id,
                "branch": branch,
                "rank_in_shard": rank_in_shard,
                "score": shard_score.map(Json::from).unwrap_or(Json::Null),
            }),
        );
        let (fusion_rank, fusion_score) =
            fusion.get(&e.chunk_id).copied().unwrap_or((i + 1, e.score));
        stages.insert(
            "merge".into(),
            json!({
                "rank_after_fusion": fusion_rank,
                "fusion_score": round6(fusion_score),
                "rank_sources": e.rank_sources_json(),
            }),
        );
        // The Jaccard rescore (#5733) touches only the first
        // `depth` fused entrants; its final score is >= 1.0 exactly
        // when the entrant landed in the near-exact tier.
        let rescore_stage = if fusion_rank <= rescore_depth {
            json!({
                "applied": true,
                "kind": "jaccard",
                "score": round6(e.score),
                "near_exact": e.score >= 1.0,
            })
        } else {
            json!({"applied": false, "kind": "none", "score": Json::Null})
        };
        stages.insert("rescore".into(), rescore_stage);
        let final_rank = served_rank.get(&e.chunk_id);
        stages.insert(
            "final".into(),
            json!({
                "rank": final_rank.map(|r| Json::from(*r)).unwrap_or(Json::Null),
                "served": final_rank.is_some(),
            }),
        );
        let mut r = Map::new();
        r.insert("chunk_id".into(), json!(e.chunk_id));
        // Embedding-model provenance (#7647): the model recorded
        // in the producing shard's atlas_manifest, or null when
        // the candidate carries no manifest provenance.
        let candidate_model = pools.candidate_models.get(&e.chunk_id);
        if let Some(m) = candidate_model
            && !distinct_models.contains(m)
        {
            distinct_models.push(m.clone());
        }
        r.insert(
            "embedding_model".into(),
            candidate_model.map_or(Json::Null, |m| Json::String(m.clone())),
        );
        // Resolved embed identity: null until the versioning
        // design's detail columns land (see module note).
        r.insert("source_file_id".into(), Json::Null);
        r.insert("embed_id".into(), Json::Null);
        r.insert("embed_content_hash".into(), Json::Null);
        r.insert(
            "embed_state".into(),
            json!({"version": Json::Null, "tier": Json::Null}),
        );
        r.insert("provenance_mark".into(), Json::Null);
        r.insert(
            "sensitivity".into(),
            d.and_then(|d| d.eff_sensitivity.as_ref())
                .map_or(Json::Null, |s| Json::String(s.clone())),
        );
        r.insert("stages".into(), Json::Object(stages));
        results.push(Json::Object(r));
    }

    let mut parameters = Map::new();
    parameters.insert("pool".into(), json!(opts.pool));
    parameters.insert("top_k".into(), json!(opts.k));
    // The full effective parameter vector (#5774): a benchmark
    // number is reproducible only if every knob that produced it
    // is on the record. The request-level controls above stay in
    // their established places; everything from the versioned
    // query-parameter contract is recorded verbatim under
    // `query_parameters`, serialized from the same struct the
    // CLI flags and the raw query format both populate, so the
    // names on the record are the names on both surfaces.
    parameters.insert("mode".into(), json!(opts.mode.as_str()));
    parameters.insert("expand".into(), json!(opts.expand));
    parameters.insert("group_by_session".into(), json!(opts.group_by_session));
    parameters.insert(
        "query_parameters".into(),
        serde_json::to_value(&opts.parameters)
            .expect("SearchParametersV1 serializes to a JSON value"),
    );
    parameters.insert(
        "vector_backend".into(),
        Json::String(opts.vector_backend.as_str().to_string()),
    );
    parameters.insert(
        "weights".into(),
        json!({
            "fts": opts.parameters.fts_weight,
            "vector": opts.parameters.vector_weight,
            "rescore": if opts.parameters.jaccard_depth > 0 { "jaccard" } else { "none" },
        }),
    );
    parameters.insert(
        "multipliers".into(),
        json!({
            "fts": opts.parameters.fts_multiplier,
            "vector": opts.parameters.vector_multiplier,
        }),
    );
    parameters.insert("filters".into(), filters.describe());

    let mut per_shard = Map::new();
    per_shard.insert(
        shard_id.to_string(),
        json!({"fts": pools.fts.len(), "vector": pools.vector.len()}),
    );

    let mut rec = Map::new();
    rec.insert("schema".into(), Json::String(TRACE_SCHEMA.to_string()));
    rec.insert("query_id".into(), Json::String(query_id.to_string()));
    rec.insert(
        "retry_of".into(),
        ctx.retry_of
            .as_ref()
            .map_or(Json::Null, |r| Json::String(r.clone())),
    );
    rec.insert("ts".into(), Json::String(rfc3339_utc(started_ms)));
    rec.insert("duration_ms".into(), json!(duration_ms));
    rec.insert("surface".into(), Json::String(ctx.surface.clone()));
    rec.insert(
        "requester".into(),
        json!({"kind": ctx.requester_kind, "id": ctx.requester_id}),
    );
    rec.insert(
        "query_text_hash".into(),
        Json::String(query_text_hash(&opts.query)),
    );
    rec.insert(
        "query_text".into(),
        if ctx.retain_query_text {
            Json::String(opts.query.clone())
        } else {
            Json::Null
        },
    );
    let parameters = Json::Object(parameters);
    // Query-as-data additions (#18607, design sections 2 and 5):
    // additive keys, schema value unchanged. `parameters_hash` is
    // taken over the parameters object exactly as recorded;
    // `served_set_hash` over the served list in rendered order.
    rec.insert(
        "disclosure_context".into(),
        Json::String(opts.context.name().to_string()),
    );
    rec.insert(
        "parameters_hash".into(),
        Json::String(parameters_hash(&parameters)),
    );
    rec.insert("parameters".into(), parameters);
    rec.insert("provenance".into(), provenance.to_json());
    // The G2 query-embed store's outcome (#18608, design
    // section 2): {embed_id, model, dims, stored} when the
    // vector branch ran with a store attached — including the
    // retention gate's `stored: false` — and null when it did
    // not (FTS-only searches are filled later by the section
    // 3.2 async path as a separate record, never an edit).
    rec.insert(
        "query_embed".into(),
        query_embed.map_or(Json::Null, QueryEmbedOutcome::trace_ref),
    );
    rec.insert(
        "served_set_hash".into(),
        Json::String(served_set_hash(&results, served)),
    );
    // The query-archive class is G3 (#18609); until its writer
    // lands, no answer is archived and the record says so.
    rec.insert(
        "archive".into(),
        json!({"class": "query-archive", "written": false}),
    );
    // M5 head provenance (#7647): the query's embedding model
    // once, the distinct candidate models, and the M1-breach flag
    // (two or more distinct candidate models in one trace).
    rec.insert(
        "query_embedding_model".into(),
        Json::String(opts.model.clone()),
    );
    distinct_models.sort();
    rec.insert(
        "embedding_model_breach".into(),
        json!(distinct_models.len() > 1),
    );
    rec.insert("embedding_models".into(), json!(distinct_models));
    rec.insert("results".into(), Json::Array(results));
    rec.insert(
        "pool_counts".into(),
        json!({
            "per_shard": Json::Object(per_shard),
            "merged": ranked.len(),
            "rescored": rescore_depth,
            "served": served.len(),
        }),
    );
    Json::Object(rec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_id_is_uuidv7_shaped() {
        let id = new_query_id();
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'7', "version nibble: {id}");
        assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(new_query_id(), new_query_id());
    }

    #[test]
    fn rfc3339_known_instants() {
        assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_utc(1_731_328_000_000), "2024-11-11T12:26:40Z");
        assert_eq!(rfc3339_utc(1_763_000_000_000), "2025-11-13T02:13:20Z");
    }

    fn trace_fixture(candidate_models: std::collections::HashMap<i64, String>) -> Json {
        let mut opts = SearchOptions::new("provenance query");
        opts.model = "model-query-v1".to_string();
        let pools = BranchPools {
            fts: Vec::new(),
            vector: vec![
                crate::types::BranchHit {
                    chunk_id: 1,
                    dist: Some(0.1),
                },
                crate::types::BranchHit {
                    chunk_id: 2,
                    dist: Some(0.2),
                },
            ],
            candidate_models,
            candidate_corpora: Default::default(),
            corpus_watermark: None,
        };
        let ranked = vec![
            crate::fusion::FusedEntry {
                chunk_id: 1,
                score: 0.5,
                fts_rank: None,
                vector_rank: Some(1),
            },
            crate::fusion::FusedEntry {
                chunk_id: 2,
                score: 0.4,
                fts_rank: None,
                vector_rank: Some(2),
            },
        ];
        let ctx = TraceContext::new("cli", "agent", "test");
        let provenance = Provenance::gather(&opts, &pools);
        build_trace_record(
            "qid-test",
            &ctx,
            0,
            1,
            &opts,
            &Filters::default(),
            "turso",
            &pools,
            &ranked,
            None,
            &HashMap::new(),
            &HashMap::new(),
            &[1, 2],
            &provenance,
            None,
        )
    }

    #[test]
    fn trace_records_uniform_embedding_model_provenance() {
        // Oracle (#7647 acceptance 1): a uniform-model trace shows
        // query_embedding_model at the head and the matching
        // embedding_model on every candidate, with no breach.
        let mut models = std::collections::HashMap::new();
        models.insert(1, "model-a".to_string());
        models.insert(2, "model-a".to_string());
        let rec = trace_fixture(models);
        assert_eq!(rec["query_embedding_model"], json!("model-query-v1"));
        assert_eq!(rec["embedding_model_breach"], json!(false));
        assert_eq!(rec["embedding_models"], json!(["model-a"]));
        let results = rec["results"].as_array().expect("results array");
        assert_eq!(results.len(), 2);
        for r in results {
            assert_eq!(r["embedding_model"], json!("model-a"));
        }
    }

    #[test]
    fn trace_flags_mixed_embedding_models_as_m1_breach() {
        // Oracle (#7647 acceptance 2): a mixed-model fixture
        // exposes both model ids and flags the breach; the values
        // are never normalised or split.
        let mut models = std::collections::HashMap::new();
        models.insert(1, "model-a".to_string());
        models.insert(2, "model-b".to_string());
        let rec = trace_fixture(models);
        assert_eq!(rec["embedding_model_breach"], json!(true));
        assert_eq!(rec["embedding_models"], json!(["model-a", "model-b"]));
        let results = rec["results"].as_array().expect("results array");
        assert_eq!(results[0]["embedding_model"], json!("model-a"));
        assert_eq!(results[1]["embedding_model"], json!("model-b"));
    }

    #[test]
    fn trace_without_manifest_provenance_records_null_models() {
        // Oracle (#7647): candidates with no shard-manifest
        // provenance record null, and a single distinct (absent)
        // model set is not a breach.
        let rec = trace_fixture(std::collections::HashMap::new());
        assert_eq!(rec["embedding_model_breach"], json!(false));
        assert_eq!(rec["embedding_models"], json!([]));
        let results = rec["results"].as_array().expect("results array");
        for r in results {
            assert_eq!(r["embedding_model"], Json::Null);
        }
    }

    #[test]
    fn trace_carries_query_as_data_keys() {
        // Oracle (#18607 acceptance 1): every section 2 key is
        // present on a new record, with the shapes the design
        // fixes, and the schema value is unchanged.
        let rec = trace_fixture(std::collections::HashMap::new());
        assert_eq!(rec["schema"], json!(TRACE_SCHEMA));
        assert_eq!(rec["disclosure_context"], json!("public-surface"));
        let ph = rec["parameters_hash"].as_str().expect("parameters_hash");
        assert_eq!(ph.len(), 64);
        assert_eq!(ph, parameters_hash(&rec["parameters"]));
        let sh = rec["served_set_hash"].as_str().expect("served_set_hash");
        assert_eq!(sh.len(), 64);
        assert_eq!(rec["query_embed"], Json::Null);
        assert_eq!(
            rec["archive"],
            json!({"class": "query-archive", "written": false})
        );
        let prov = &rec["provenance"];
        for tool in [
            "search_build",
            "worker",
            "embedder",
            "corpus",
            "query_parameters",
            "metadata_schema",
            "store_schemas",
        ] {
            let entry = &prov[tool];
            assert!(entry.is_object(), "provenance.{tool} present");
            assert!(entry["source"].as_str().is_some_and(|s| !s.is_empty()));
        }
        assert_eq!(prov["embedder"]["version"], json!("model-query-v1"));
        // Oracle (#18607 acceptance 3): an unreadable tool value
        // records null with its source, and the record is still
        // written — the Worker entry is exactly that case here.
        assert_eq!(prov["worker"]["version"], Json::Null);
        assert_eq!(prov["worker"]["hash"], Json::Null);
    }

    #[test]
    fn parameters_hash_is_stable_across_key_order() {
        // Oracle (#18607 acceptance 2): canonical JSON sorts keys
        // recursively, so insertion order cannot change the hash.
        let a = json!({"b": 1, "a": {"y": [1, 2], "x": true}});
        let b = json!({"a": {"x": true, "y": [1, 2]}, "b": 1});
        assert_eq!(canonical_json(&a), canonical_json(&b));
        assert_eq!(parameters_hash(&a), parameters_hash(&b));
        let c = json!({"a": {"x": false, "y": [1, 2]}, "b": 1});
        assert_ne!(parameters_hash(&a), parameters_hash(&c));
    }

    #[test]
    fn versions_short_form_cites_provenance() {
        // Oracle (#18607, design section 6.3): the envelope's
        // versions short form is derived from the record's
        // provenance block; worker is omitted while unknown.
        let rec = trace_fixture(std::collections::HashMap::new());
        let opts = SearchOptions::new("provenance query");
        let pools = BranchPools {
            fts: Vec::new(),
            vector: Vec::new(),
            candidate_models: Default::default(),
            candidate_corpora: Default::default(),
            corpus_watermark: None,
        };
        let v = Provenance::gather(&opts, &pools).versions_short_form();
        assert_eq!(rec["schema"], json!(TRACE_SCHEMA));
        assert_eq!(v["embedder"], json!(opts.model));
        assert!(v.get("worker").is_none());
        assert_eq!(v["corpus_watermark"], Json::Null);
        assert_eq!(v["registry_digest"], Json::Null);
        assert!(v["search_build"].as_str().is_some_and(|s| !s.is_empty()));
    }

    #[test]
    fn versions_short_form_reports_the_watermark_as_a_number() {
        // Oracle (#18630, design #9092 section 5.1): when the
        // fan-out read a watermark from the stage registry, the
        // short form carries it as a JSON number — the Worker's
        // keeper validates a safe integer and would reject a
        // string. Without a registry (the test above) it is null.
        let opts = SearchOptions::new("watermark query");
        let pools = BranchPools {
            fts: Vec::new(),
            vector: Vec::new(),
            candidate_models: Default::default(),
            candidate_corpora: Default::default(),
            corpus_watermark: Some(7),
        };
        let v = Provenance::gather(&opts, &pools).versions_short_form();
        assert_eq!(v["corpus_watermark"], json!(7));
        assert!(v["corpus_watermark"].is_number());
    }

    #[test]
    fn executable_hash_never_blocks_and_eventually_lands() {
        // Oracle (#18718): gather-path callers must not wait on the
        // /proc/self/exe read+hash. The call returns immediately
        // (null until the background thread lands, or the finished
        // hash if another caller already spawned it), and on Linux
        // the hash eventually becomes available as 64 hex chars.
        let first = executable_hash();
        assert!(first.as_ref().is_none_or(|h| h.len() == 64));
        // The background computation must finish without any caller
        // waiting on it. Its result is a 64-hex hash where the
        // executable is readable, or a finished null where it is not
        // (some runner sandboxes hide /proc/self/exe) — either is a
        // landed state; never landing is the failure.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let landed = executable_hash_state()
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or(None);
            if let Some(value) = landed {
                if let Some(hash) = value {
                    assert_eq!(hash.len(), 64);
                    assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
                }
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "background executable hash never landed"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn hash_normalises_whitespace() {
        assert_eq!(
            query_text_hash("  how  do we\nback up "),
            query_text_hash("how do we back up")
        );
        assert_eq!(query_text_hash("x").len(), 64);
    }
}
