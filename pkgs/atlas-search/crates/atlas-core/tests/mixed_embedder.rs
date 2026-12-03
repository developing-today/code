//! Mixed-embedder query path tests (design #9092 §6, slice A8,
//! developing-today/code#18634) — no live Turso, no secrets: shards
//! are local SQLite files, exactly as in `tests/shards.rs`.
//!
//! Oracles:
//! * hand-computed branch rankings from planted vectors: each
//!   branch's exact top-k by cosine distance within its own space;
//! * reciprocal rank fusion computed by hand from those rankings
//!   (scores from different spaces are never compared — the fused
//!   order must be derivable from the two rankings alone);
//! * the single-model golden path: `fanout_scan_multi` over a
//!   one-model set must equal `fanout_scan` hit for hit.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use atlas_core::backend::SearchBackend;
use atlas_core::embed::ModelQueryEmbedder;
use atlas_core::filters::Filters;
use atlas_core::shards::{
    DirLister, DiscoveryOptions, FanoutQuery, LocalShardTransport, MultiFanoutQuery, ShardConnector,
    ShardEndpoint, ShardLocation, ShardTransport, ShardedBackend, Tier, TierCeiling, discover,
    fanout_scan, fanout_scan_multi,
};
use atlas_core::types::{
    BranchPools, BranchQuery, ChunkDetail, DEFAULT_VEC_TABLE, MessageRow, NeighborRow,
    VectorBackend,
};
use atlas_core::{Error, Result};

const MODEL_A: &str = "test-model-a";
const MODEL_B: &str = "test-model-b";

// ------------------------------------------------------------ fixtures --

struct Chunk {
    id: i64,
    vec: Vec<f32>,
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("atlas-mixed-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn write_shard(dir: &Path, name: &str, model: &str, chunks: &[Chunk]) {
    let (tier, topic, part) = atlas_core::shards::parse_shard_name(name).expect("shard name");
    let path = dir.join(format!("{name}.db"));
    let _ = std::fs::remove_file(&path);
    let con = rusqlite::Connection::open(&path).expect("create store");
    con.execute_batch(&format!(
        "CREATE TABLE chunks (id INTEGER PRIMARY KEY, message_id TEXT NOT NULL, \
           chunk_idx INTEGER, text TEXT NOT NULL, content_hash TEXT UNIQUE NOT NULL, \
           sensitivity TEXT);
         CREATE TABLE {DEFAULT_VEC_TABLE} (chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL);
         CREATE TABLE atlas_manifest (\"key\" TEXT PRIMARY KEY, value TEXT);"
    ))
    .expect("schema");
    for c in chunks {
        con.execute(
            "INSERT INTO chunks VALUES (?, ?, 0, 't', ?, 'personal')",
            rusqlite::params![c.id, format!("m{}", c.id), format!("h{}", c.id)],
        )
        .expect("chunk");
        con.execute(
            &format!("INSERT INTO {DEFAULT_VEC_TABLE} VALUES (?, ?)"),
            rusqlite::params![c.id, blob(&c.vec)],
        )
        .expect("vec");
    }
    for (k, v) in [
        ("shard", name),
        ("tier", tier.name()),
        ("topic", &topic),
        ("part", &part.to_string()),
        ("expected_chunks", &chunks.len().to_string()),
        ("metric", "cosine"),
        ("embedding_model", model),
        ("engine", "tursodb"),
    ] {
        con.execute(
            "INSERT OR REPLACE INTO atlas_manifest VALUES (?, ?)",
            rusqlite::params![k, v],
        )
        .expect("manifest");
    }
}

/// The two-space corpus: shard `work` in MODEL_A's space, shard
/// `media` in MODEL_B's. Planted so each branch's ranking against
/// its own query vector is [rank1, rank2, rank3] by construction:
/// distance 0, ~0.006, then 1 (orthogonal).
fn two_space_dir(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    write_shard(
        &dir,
        "atlas-core-internal-work-01",
        MODEL_A,
        &[
            Chunk { id: 1, vec: vec![1.0, 0.0, 0.0, 0.0] },
            Chunk { id: 2, vec: vec![0.9, 0.1, 0.0, 0.0] },
            Chunk { id: 3, vec: vec![0.0, 1.0, 0.0, 0.0] },
        ],
    );
    write_shard(
        &dir,
        "atlas-core-internal-media-01",
        MODEL_B,
        &[
            Chunk { id: 11, vec: vec![0.0, 0.0, 1.0, 0.0] },
            Chunk { id: 12, vec: vec![0.0, 0.0, 0.9, 0.1] },
            Chunk { id: 13, vec: vec![0.0, 1.0, 0.0, 0.0] },
        ],
    );
    dir
}

fn qvec_a() -> Vec<f32> {
    vec![1.0, 0.0, 0.0, 0.0]
}
fn qvec_b() -> Vec<f32> {
    vec![0.0, 0.0, 1.0, 0.0]
}

struct FileConnector;
impl ShardConnector for FileConnector {
    fn can_open(&self, _tier: Tier) -> bool {
        true
    }
    fn connect(&self, ep: &ShardEndpoint, _tier: Tier) -> Result<Arc<dyn ShardTransport>> {
        let ShardLocation::File(p) = &ep.location else {
            panic!("tests use files");
        };
        Ok(Arc::new(LocalShardTransport::open(p)?))
    }
}

fn discover_mixed(dir: &Path) -> atlas_core::shards::ShardSet {
    let mut opts = DiscoveryOptions::new(TierCeiling(Tier::Internal));
    opts.embedding_model = MODEL_A.to_string();
    opts.allow_mixed_models = true;
    discover(&DirLister { dir: dir.into() }, &FileConnector, &opts).expect("mixed discovery")
}

fn filters() -> Filters {
    Filters::new(vec![], vec![], vec![], vec![], "personal", None, None).expect("filters")
}

// ------------------------------------------------------------- tests ----

#[test]
fn strict_discovery_still_refuses_the_other_model() {
    let dir = two_space_dir("strict");
    let mut opts = DiscoveryOptions::new(TierCeiling(Tier::Internal));
    opts.embedding_model = MODEL_A.to_string();
    let err = discover(&DirLister { dir: dir.into() }, &FileConnector, &opts)
        .err()
        .expect("strict discovery must refuse");
    assert!(err.to_string().contains(MODEL_B), "{err}");
}

#[test]
fn mixed_discovery_admits_both_spaces_and_records_each_model() {
    let dir = two_space_dir("discover");
    let set = discover_mixed(&dir);
    assert_eq!(set.shards().len(), 2);
    let models: Vec<&str> = set.shards().iter().map(|s| s.embedding_model.as_str()).collect();
    assert!(models.contains(&MODEL_A) && models.contains(&MODEL_B), "{models:?}");
}

#[test]
fn two_space_corpus_returns_both_spaces_fused_by_rank() {
    let dir = two_space_dir("fused");
    let set = discover_mixed(&dir);
    let f = filters();
    let res = fanout_scan_multi(
        &set,
        &MultiFanoutQuery {
            qvecs: &[
                (MODEL_A.to_string(), qvec_a()),
                (MODEL_B.to_string(), qvec_b()),
            ],
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .expect("mixed fan-out");
    // Hand-computed RRF: branch A ranks [1, 2, 3], branch B ranks
    // [11, 12, 13]; equal ranks tie on score and best rank, and the
    // deterministic tie-break (tier, shard name, chunk id) puts
    // media before work at every rank.
    let ids: Vec<i64> = res.hits.iter().map(|h| h.chunk_id).collect();
    assert_eq!(ids, vec![11, 1, 12, 2, 13, 3]);
    // Both branches are on the record, in selection order (media
    // sorts before work), each with its own shard.
    let branches: Vec<(&str, Vec<&str>)> = res
        .branches
        .iter()
        .map(|b| (b.embedding_model.as_str(), b.scanned.iter().map(|s| s.as_str()).collect()))
        .collect();
    assert_eq!(
        branches,
        vec![
            (MODEL_B, vec!["atlas-core-internal-media-01"]),
            (MODEL_A, vec!["atlas-core-internal-work-01"]),
        ]
    );
    assert_eq!(res.scanned.len(), 2);
}

#[test]
fn single_vector_path_still_refuses_a_mixed_set() {
    let dir = two_space_dir("refuse");
    let set = discover_mixed(&dir);
    let f = filters();
    let err = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &qvec_a(),
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .err()
    .expect("single-vector fan-out must refuse mixed sets");
    assert!(err.to_string().contains("mixes embedding models"), "{err}");
}

#[test]
fn missing_query_vector_for_a_present_model_fails_loudly() {
    let dir = two_space_dir("missing");
    let set = discover_mixed(&dir);
    let f = filters();
    let err = fanout_scan_multi(
        &set,
        &MultiFanoutQuery {
            qvecs: &[(MODEL_A.to_string(), qvec_a())],
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .err()
    .expect("a missing branch vector must fail");
    assert!(err.to_string().contains(MODEL_B), "{err}");
}

#[test]
fn single_model_output_is_byte_identical_to_fanout_scan() {
    // Golden test: a one-model set through the multi path must
    // produce exactly the single-vector path's hits (ids, order,
    // distances, provenance).
    let dir = temp_dir("golden");
    write_shard(
        &dir,
        "atlas-core-internal-work-01",
        MODEL_A,
        &[
            Chunk { id: 1, vec: vec![1.0, 0.0, 0.0, 0.0] },
            Chunk { id: 2, vec: vec![0.9, 0.1, 0.0, 0.0] },
            Chunk { id: 3, vec: vec![0.0, 1.0, 0.0, 0.0] },
        ],
    );
    write_shard(
        &dir,
        "atlas-core-internal-media-01",
        MODEL_A,
        &[
            Chunk { id: 11, vec: vec![0.8, 0.2, 0.0, 0.0] },
            Chunk { id: 12, vec: vec![0.0, 0.0, 1.0, 0.0] },
        ],
    );
    let set = discover_mixed(&dir);
    let f = filters();
    let plain = fanout_scan(
        &set,
        &FanoutQuery {
            qvec: &qvec_a(),
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .expect("plain fan-out");
    let multi = fanout_scan_multi(
        &set,
        &MultiFanoutQuery {
            qvecs: &[(MODEL_A.to_string(), qvec_a())],
            shard_top_k: 10,
            global_top_k: 10,
            filters: &f,
            topics: None,
            ceiling: TierCeiling(Tier::Internal),
        },
    )
    .expect("multi fan-out");
    assert_eq!(multi.hits, plain.hits);
    assert_eq!(multi.scanned, plain.scanned);
    assert_eq!(multi.branches.len(), 1);
    assert_eq!(multi.branches[0].embedding_model, MODEL_A);
}

// ------------------------------------------------- ShardedBackend -----

struct StubMonolith;
impl SearchBackend for StubMonolith {
    fn name(&self) -> &'static str {
        "local"
    }
    fn vec_table(&self) -> &str {
        DEFAULT_VEC_TABLE
    }
    fn notes(&self) -> Vec<String> {
        Vec::new()
    }
    fn branch_pools(&self, _q: &BranchQuery, _f: &Filters) -> Result<BranchPools> {
        Ok(BranchPools::default())
    }
    fn chunk_details(&self, _ids: &[i64]) -> Result<Vec<ChunkDetail>> {
        Ok(Vec::new())
    }
    fn neighbors(&self, _m: &str, _i: i64, _n: i64) -> Result<Vec<NeighborRow>> {
        Ok(Vec::new())
    }
    fn message(&self, _m: &str) -> Result<Option<MessageRow>> {
        Ok(None)
    }
}

/// Serves MODEL_B's space: any text maps to the planted B vector.
struct ModelBEmbedder;
impl ModelQueryEmbedder for ModelBEmbedder {
    fn embed_query_for_model(
        &self,
        model: &str,
        _text: &str,
        _trunc: usize,
    ) -> Result<Vec<f32>> {
        if model != MODEL_B {
            return Err(Error::fatal(format!("stub serves only {MODEL_B}")));
        }
        Ok(qvec_b())
    }
}

/// Serves MODEL_A's space likewise (the primary caller vector in
/// this test is deliberately *not* model A's, to prove each branch
/// is embedded by its own model's embedder).
struct ModelAEmbedder;
impl ModelQueryEmbedder for ModelAEmbedder {
    fn embed_query_for_model(
        &self,
        model: &str,
        _text: &str,
        _trunc: usize,
    ) -> Result<Vec<f32>> {
        if model != MODEL_A {
            return Err(Error::fatal(format!("stub serves only {MODEL_A}")));
        }
        Ok(qvec_a())
    }
}

fn branch_query() -> BranchQuery {
    BranchQuery {
        match_expr: None,
        // A vector in neither space: if a branch were scanned with
        // the caller's vector instead of its own model's, the fused
        // order below would not hold.
        query_vector: Some(vec![0.0, 0.0, 0.0, 1.0]),
        query_text: Some("planted query".to_string()),
        trunc: 0,
        pool: 10,
        shard_top_k: 10,
        global_top_k: 10,
        vector_backend: VectorBackend::Scan,
    }
}

#[test]
fn sharded_backend_serves_a_mixed_set_with_registered_embedders() {
    let dir = two_space_dir("backend");
    let set = Arc::new(discover_mixed(&dir));
    let be = ShardedBackend::new(StubMonolith, set)
        .with_model_embedder(MODEL_A, Arc::new(ModelAEmbedder))
        .with_model_embedder(MODEL_B, Arc::new(ModelBEmbedder));
    let pools = be.branch_pools(&branch_query(), &filters()).expect("mixed branch pools");
    let ids: Vec<i64> = pools.vector.iter().map(|h| h.chunk_id).collect();
    assert_eq!(ids, vec![11, 1, 12, 2, 13, 3]);
    assert_eq!(pools.vector_branch_models, vec![MODEL_B, MODEL_A]);
    assert_eq!(pools.candidate_models.get(&11).map(|s| s.as_str()), Some(MODEL_B));
    assert_eq!(pools.candidate_models.get(&1).map(|s| s.as_str()), Some(MODEL_A));
}

#[test]
fn sharded_backend_without_a_registered_embedder_fails_loudly() {
    let dir = two_space_dir("backend-missing");
    let set = Arc::new(discover_mixed(&dir));
    let be = ShardedBackend::new(StubMonolith, set)
        .with_model_embedder(MODEL_A, Arc::new(ModelAEmbedder));
    let err = be
        .branch_pools(&branch_query(), &filters())
        .err()
        .expect("an unregistered model must fail the query");
    assert!(err.to_string().contains(MODEL_B), "{err}");
}
